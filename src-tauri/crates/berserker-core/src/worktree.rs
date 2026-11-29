use crate::error::{Error, Result};
use crate::repo::{normalize, Repo};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    pub path: String,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub detached: bool,
    pub bare: bool,
    pub locked: Option<String>,
    pub prunable: Option<String>,
    pub is_main: bool,
    pub is_current: bool,
}

pub fn parse_porcelain(raw: &[u8]) -> Vec<Worktree> {
    let mut out = Vec::new();
    let mut cur: Option<Worktree> = None;
    for field in raw.split(|c| *c == 0) {
        let f = String::from_utf8_lossy(field).into_owned();
        if f.is_empty() {
            if let Some(w) = cur.take() {
                out.push(w);
            }
            continue;
        }
        let (key, value) = match f.split_once(' ') {
            Some((k, v)) => (k.to_string(), Some(v.to_string())),
            None => (f.clone(), None),
        };
        if key == "worktree" {
            if let Some(w) = cur.take() {
                out.push(w);
            }
            cur = Some(Worktree { path: normalize(&value.unwrap_or_default()).display().to_string(), ..Default::default() });
            continue;
        }
        let Some(w) = cur.as_mut() else { continue };
        match key.as_str() {
            "HEAD" => w.head = value,
            "branch" => w.branch = value.map(|b| b.trim_start_matches("refs/heads/").to_string()),
            "detached" => w.detached = true,
            "bare" => w.bare = true,
            "locked" => w.locked = Some(value.unwrap_or_default()),
            "prunable" => w.prunable = Some(value.unwrap_or_default()),
            _ => {}
        }
    }
    if let Some(w) = cur.take() {
        out.push(w);
    }
    if let Some(first) = out.first_mut() {
        first.is_main = true;
    }
    out
}

pub fn list(repo: &Repo) -> Result<Vec<Worktree>> {
    let out = repo.cmd().args(["worktree", "list", "--porcelain", "-z"]).read_only().quiet().run()?;
    let mut list = parse_porcelain(&out.stdout);
    let here = repo.workdir.display().to_string().to_lowercase();
    for w in &mut list {
        w.is_current = w.path.to_lowercase() == here;
    }
    Ok(list)
}

/// `new_branch`: create this branch at `start`; otherwise check out `start` (a branch name or a commit, detached).
pub fn add(repo: &Repo, path: &str, start: &str, new_branch: Option<&str>, detach: bool) -> Result<()> {
    let mut cmd = repo.cmd().args(["worktree", "add"]);
    if let Some(b) = new_branch {
        crate::ops::validate_branch_name(repo, b)?;
        cmd = cmd.args(["-b", b]);
    } else if detach {
        cmd = cmd.arg("--detach");
    }
    cmd.args(["--", path, start]).run()?;
    Ok(())
}

/// Symbolic links and junctions below `root`, not followed.
pub fn links_inside(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let Ok(meta) = std::fs::symlink_metadata(e.path()) else { continue };
            if meta.file_type().is_symlink() {
                found.push(e.path());
            } else if meta.is_dir() {
                stack.push(e.path());
            }
        }
    }
    found
}

/// Removes the link itself. A junction or directory link goes with `remove_dir`, which never enters it.
fn unlink(link: &Path) -> std::io::Result<()> {
    std::fs::remove_file(link).or_else(|_| std::fs::remove_dir(link))
}

/// git's own non-force check: submodule repositories under the worktree's git dir, or a populated submodule.
/// Removing the worktree deletes those repositories with it.
fn has_submodules(repo: &Repo, wt: &Repo, root: &Path) -> Result<bool> {
    if wt.gitdir.join("modules").is_dir() {
        return Ok(true);
    }
    let out = repo.git.command(root).args(["ls-files", "--stage", "-z"]).read_only().quiet().run()?;
    Ok(out.stdout.split(|c| *c == 0).any(|rec| {
        let rec = String::from_utf8_lossy(rec);
        rec.split_once('\t').is_some_and(|(meta, name)| meta.starts_with("160000 ") && root.join(name).join(".git").exists())
    }))
}

/// Git for Windows deletes through junctions and directory links inside a worktree, emptying their targets, so
/// links are unlinked first. Doing that dirties the worktree, so a plain remove checks for changes itself.
pub fn remove(repo: &Repo, path: &str, force: bool) -> Result<()> {
    let root = repo.workdir.join(path);
    let links = if root.is_dir() { links_inside(&root) } else { Vec::new() };
    if !links.is_empty() {
        let wt = Repo::open(repo.git.clone(), &root)?;
        let same = |a: &Path, b: &Path| std::fs::canonicalize(a).ok().is_some_and(|a| std::fs::canonicalize(b).ok() == Some(a));
        if !same(&wt.workdir, &root) || !same(&wt.common_dir, &repo.common_dir) || same(&wt.gitdir, &wt.common_dir) {
            return Err(Error::msg(format!("{path} is not a linked worktree of this repository")));
        }
        if wt.gitdir.join("locked").exists() {
            return Err(Error::msg(format!("{path} is locked; unlock it first")));
        }
        if !force {
            if has_submodules(repo, &wt, &root)? {
                return Err(Error::msg(format!("{path} contains submodules; git refuses to remove such a worktree without force")));
            }
            let st = repo.git.command(&root).args(["status", "--porcelain", "--ignore-submodules=none"]).read_only().quiet().run()?;
            if !st.stdout.is_empty() {
                return Err(Error::msg(format!("{path} contains modified or untracked files; remove it with force to delete them")));
            }
        }
        for l in &links {
            unlink(l).map_err(|e| Error::msg(format!("could not unlink {}: {e}", l.display())))?;
        }
    }
    let mut cmd = repo.cmd().args(["worktree", "remove"]);
    if force || !links.is_empty() {
        cmd = cmd.arg("--force");
    }
    cmd.args(["--", path]).run()?;
    Ok(())
}

pub fn lock(repo: &Repo, path: &str, reason: Option<&str>) -> Result<()> {
    let mut cmd = repo.cmd().args(["worktree", "lock"]);
    if let Some(r) = reason.filter(|r| !r.is_empty()) {
        cmd = cmd.args(["--reason", r]);
    }
    cmd.args(["--", path]).run()?;
    Ok(())
}

pub fn unlock(repo: &Repo, path: &str) -> Result<()> {
    repo.cmd().args(["worktree", "unlock", "--", path]).run()?;
    Ok(())
}

pub fn prune(repo: &Repo) -> Result<String> {
    Ok(repo.cmd().args(["worktree", "prune", "-v"]).run()?.stderr_text())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain() {
        let raw = b"worktree C:/r/main\0HEAD aaa\0branch refs/heads/main\0\0worktree C:/r/wt [x]\0HEAD bbb\0detached\0locked reason here\0\0";
        let l = parse_porcelain(raw);
        assert_eq!(l.len(), 2);
        assert!(l[0].is_main);
        assert_eq!(l[0].branch.as_deref(), Some("main"));
        assert!(l[1].detached);
        assert_eq!(l[1].locked.as_deref(), Some("reason here"));
        assert!(l[1].path.ends_with("wt [x]"));
    }
}
