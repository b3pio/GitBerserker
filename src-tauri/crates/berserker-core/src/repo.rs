use crate::error::{Error, Result};
use crate::git::{Cmd, Git};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Repo {
    pub git: Arc<Git>,
    pub workdir: PathBuf,
    pub gitdir: PathBuf,
    pub common_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeadInfo {
    /// Short branch name when HEAD is attached.
    pub branch: Option<String>,
    pub full_ref: Option<String>,
    pub sha: Option<String>,
    pub detached: bool,
    /// Attached to a branch that has no commits yet.
    pub unborn: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "kind")]
pub enum RepoState {
    Clean,
    Merging { head: Option<String> },
    Rebasing { interactive: bool, step: Option<u32>, total: Option<u32>, head_name: Option<String>, onto: Option<String> },
    ApplyingMailbox,
    CherryPicking { head: Option<String> },
    Reverting { head: Option<String> },
    Bisecting,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoInfo {
    pub workdir: String,
    pub gitdir: String,
    pub common_dir: String,
    pub name: String,
    pub is_linked_worktree: bool,
    pub head: HeadInfo,
    pub state: RepoState,
}

pub fn normalize(p: &str) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(p.replace('/', "\\"))
    } else {
        PathBuf::from(p)
    }
}

impl Repo {
    pub fn open(git: Arc<Git>, path: &Path) -> Result<Repo> {
        if !path.exists() {
            return Err(Error::msg(format!("folder does not exist: {}", path.display())));
        }
        let out = git
            .command(path)
            .args(["rev-parse", "--path-format=absolute", "--show-toplevel", "--absolute-git-dir", "--git-common-dir"])
            .read_only()
            .run()
            .map_err(|e| match e {
                Error::Git(f) if f.stderr.contains("not a git repository") => {
                    Error::msg(format!("{} is not inside a git repository", path.display()))
                }
                Error::Git(f) if f.stderr.contains("must be run in a work tree") => {
                    Error::msg("bare repositories are not supported")
                }
                other => other,
            })?;
        let text = out.text();
        let mut lines = text.lines().map(|l| l.trim_end());
        let workdir = normalize(lines.next().unwrap_or_default());
        let gitdir = normalize(lines.next().unwrap_or_default());
        let common_dir = normalize(lines.next().unwrap_or_default());
        if workdir.as_os_str().is_empty() || gitdir.as_os_str().is_empty() {
            return Err(Error::msg(format!("could not resolve the repository at {}", path.display())));
        }
        Ok(Repo { git, workdir, gitdir, common_dir })
    }

    pub fn cmd(&self) -> Cmd {
        self.git.command(&self.workdir)
    }

    pub fn name(&self) -> String {
        self.workdir.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| self.workdir.display().to_string())
    }

    pub fn head(&self) -> Result<HeadInfo> {
        let sym = self.cmd().args(["symbolic-ref", "-q", "HEAD"]).ok_codes(&[0, 1]).read_only().quiet().run()?;
        let full_ref = if sym.code == 0 { Some(sym.line()) } else { None };
        let sha_out = self.cmd().args(["rev-parse", "-q", "--verify", "HEAD^{commit}"]).ok_codes(&[0, 1]).read_only().quiet().run()?;
        let sha = if sha_out.code == 0 { Some(sha_out.line()) } else { None };
        let branch = full_ref.as_deref().map(|r| r.strip_prefix("refs/heads/").unwrap_or(r).to_string());
        Ok(HeadInfo { unborn: full_ref.is_some() && sha.is_none(), detached: full_ref.is_none(), branch, full_ref, sha })
    }

    fn read_trimmed(&self, rel: &str) -> Option<String> {
        std::fs::read_to_string(self.gitdir.join(rel)).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }

    pub fn state(&self) -> RepoState {
        let g = &self.gitdir;
        if g.join("rebase-merge").is_dir() {
            return RepoState::Rebasing {
                interactive: g.join("rebase-merge").join("interactive").exists(),
                step: self.read_trimmed("rebase-merge/msgnum").and_then(|s| s.parse().ok()),
                total: self.read_trimmed("rebase-merge/end").and_then(|s| s.parse().ok()),
                head_name: self.read_trimmed("rebase-merge/head-name").map(|s| s.trim_start_matches("refs/heads/").to_string()),
                onto: self.read_trimmed("rebase-merge/onto"),
            };
        }
        if g.join("rebase-apply").is_dir() {
            if g.join("rebase-apply").join("applying").exists() {
                return RepoState::ApplyingMailbox;
            }
            return RepoState::Rebasing {
                interactive: false,
                step: self.read_trimmed("rebase-apply/next").and_then(|s| s.parse().ok()),
                total: self.read_trimmed("rebase-apply/last").and_then(|s| s.parse().ok()),
                head_name: self.read_trimmed("rebase-apply/head-name").map(|s| s.trim_start_matches("refs/heads/").to_string()),
                onto: self.read_trimmed("rebase-apply/onto"),
            };
        }
        if g.join("MERGE_HEAD").exists() {
            return RepoState::Merging { head: self.read_trimmed("MERGE_HEAD") };
        }
        if g.join("CHERRY_PICK_HEAD").exists() {
            return RepoState::CherryPicking { head: self.read_trimmed("CHERRY_PICK_HEAD") };
        }
        if g.join("REVERT_HEAD").exists() {
            return RepoState::Reverting { head: self.read_trimmed("REVERT_HEAD") };
        }
        if g.join("BISECT_LOG").exists() {
            return RepoState::Bisecting;
        }
        RepoState::Clean
    }

    pub fn info(&self) -> Result<RepoInfo> {
        Ok(RepoInfo {
            workdir: self.workdir.display().to_string(),
            gitdir: self.gitdir.display().to_string(),
            common_dir: self.common_dir.display().to_string(),
            name: self.name(),
            is_linked_worktree: self.gitdir != self.common_dir,
            head: self.head()?,
            state: self.state(),
        })
    }

    /// Folder for GitBerserker's own per-repository data (undo journal, temp indexes).
    pub fn data_dir(&self) -> Result<PathBuf> {
        let d = self.gitdir.join("gitberserker");
        std::fs::create_dir_all(&d)?;
        Ok(d)
    }

    pub fn config_get(&self, key: &str) -> Result<Option<String>> {
        let out = self.cmd().args(["config", "--get", key]).ok_codes(&[0, 1]).read_only().quiet().run()?;
        Ok(if out.code == 0 { Some(out.line()) } else { None })
    }

    pub fn config_bool(&self, key: &str) -> Result<bool> {
        let out = self.cmd().args(["config", "--type=bool", "--get", key]).ok_codes(&[0, 1]).read_only().quiet().run()?;
        Ok(out.code == 0 && out.line() == "true")
    }

    pub fn rev_parse(&self, rev: &str) -> Result<Option<String>> {
        let out = self.cmd().args(["rev-parse", "-q", "--verify", "--end-of-options", rev]).ok_codes(&[0, 1]).read_only().quiet().run()?;
        Ok(if out.code == 0 { Some(out.line()) } else { None })
    }

    pub fn empty_tree(&self) -> Result<String> {
        let out = self.cmd().args(["hash-object", "-t", "tree", "--stdin"]).stdin(Vec::new()).read_only().quiet().run()?;
        Ok(out.line())
    }
}
