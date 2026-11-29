//! Local patches: export work as a `.patch` and apply one with a preview. Replaces cloud-hosted
//! patch sharing; the file is yours to send however you like.

use crate::diff::ChangedFile;
use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::undo::{self, WipScope};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum PatchSource {
    /// Everything uncommitted (tracked and untracked) against HEAD.
    Wip,
    Staged,
    /// One commit as a mail-style patch (keeps author and message).
    Commit { sha: String },
    /// `from..to` as a series of mail-style patches.
    Range { from: String, to: String },
}

pub fn create(repo: &Repo, source: &PatchSource) -> Result<Vec<u8>> {
    let out = match source {
        PatchSource::Wip => {
            let head = repo.head()?.sha.ok_or_else(|| Error::msg("no commits yet"))?;
            let tree = undo::worktree_tree(repo, &WipScope::All)?;
            repo.cmd().args(["diff", "--binary", "--no-color", "--no-ext-diff", "--full-index", &head, &tree]).read_only().quiet().run()?
        }
        PatchSource::Staged => repo.cmd().args(["diff", "--cached", "--binary", "--no-color", "--no-ext-diff", "--full-index"]).read_only().quiet().run()?,
        PatchSource::Commit { sha } => repo.cmd().args(["format-patch", "-1", "--stdout", "--binary", "--no-color", "--end-of-options", sha]).read_only().quiet().run()?,
        PatchSource::Range { from, to } => {
            repo.cmd().args(["format-patch", "--stdout", "--binary", "--no-color", &format!("{from}..{to}")]).read_only().quiet().run()?
        }
    };
    if out.stdout.is_empty() {
        return Err(Error::msg("nothing to export"));
    }
    Ok(out.stdout)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchCheck {
    pub files: Vec<ChangedFile>,
    pub is_mailbox: bool,
    pub applies_cleanly: bool,
    pub applies_with_3way: bool,
    pub message: String,
}

pub fn is_mailbox(patch: &[u8]) -> bool {
    patch.starts_with(b"From ") && patch.windows(9).take(200).any(|w| w == b"Subject: ")
}

pub fn check(repo: &Repo, patch: &[u8]) -> Result<PatchCheck> {
    let num = repo.cmd().args(["apply", "--numstat", "-z", "-"]).stdin(patch.to_vec()).ok_codes(&[0, 1, 128]).read_only().quiet().run()?;
    let summary = repo.cmd().args(["apply", "--summary", "--numstat", "-"]).stdin(patch.to_vec()).ok_codes(&[0, 1, 128]).read_only().quiet().run()?;
    let mut files: Vec<ChangedFile> = Vec::new();
    for rec in num.stdout.split(|c| *c == 0).filter(|s| !s.is_empty()) {
        let rec = String::from_utf8_lossy(rec);
        let mut parts = rec.splitn(3, '\t');
        let (a, d, p) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        if !p.is_empty() {
            files.push(ChangedFile { path: p.to_string(), old_path: None, status: 'M', additions: a.parse().ok(), deletions: d.parse().ok(), binary: a == "-" });
        }
    }
    let summary_text = summary.text();
    for line in summary_text.lines() {
        let l = line.trim();
        let (status, rest) = if let Some(r) = l.strip_prefix("create mode ") {
            ('A', r)
        } else if let Some(r) = l.strip_prefix("delete mode ") {
            ('D', r)
        } else {
            continue;
        };
        let path = rest.split_once(' ').map(|(_, p)| p).unwrap_or(rest);
        if let Some(f) = files.iter_mut().find(|f| f.path == path) {
            f.status = status;
        }
    }
    let clean = repo.cmd().args(["apply", "--check", "-"]).stdin(patch.to_vec()).ok_codes(&[0, 1, 128]).read_only().quiet().run()?;
    let three = if clean.code == 0 {
        true
    } else {
        repo.cmd().args(["apply", "--check", "--3way", "-"]).stdin(patch.to_vec()).ok_codes(&[0, 1, 128]).read_only().quiet().run()?.code == 0
    };
    Ok(PatchCheck {
        files,
        is_mailbox: is_mailbox(patch),
        applies_cleanly: clean.code == 0,
        applies_with_3way: three,
        message: if clean.code == 0 { String::new() } else { clean.stderr_text().trim().to_string() },
    })
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum ApplyMode {
    /// Working tree only.
    Worktree,
    /// Working tree and index.
    Index,
    /// Mail-style patches become commits (`git am`).
    Commits,
}

pub fn apply(repo: &Repo, patch: &[u8], mode: ApplyMode, three_way: bool) -> Result<crate::ops::OpOutcome> {
    let check = check(repo, patch)?;
    let paths: Vec<String> = check.files.iter().map(|f| f.path.clone()).collect();
    let label = format!("Apply patch ({} file{})", paths.len(), if paths.len() == 1 { "" } else { "s" });
    let scope = if mode == ApplyMode::Commits { WipScope::None } else { WipScope::Paths(paths) };
    undo::journaled(repo, "apply-patch", &label, scope, || {
        let mut cmd = match mode {
            ApplyMode::Commits => repo.cmd().args(["am", "--keep-cr"]),
            ApplyMode::Index => repo.cmd().args(["apply", "--index"]),
            ApplyMode::Worktree => repo.cmd().arg("apply"),
        };
        if three_way {
            cmd = cmd.arg("--3way");
        }
        let r = cmd.arg("-").stdin(patch.to_vec()).run();
        match r {
            Ok(_) => Ok(crate::ops::OpOutcome { conflicts: false, message: label.clone() }),
            Err(e) => {
                let st = crate::status::status(repo)?;
                if !st.conflicted.is_empty() || repo.state() == crate::repo::RepoState::ApplyingMailbox {
                    Ok(crate::ops::OpOutcome { conflicts: true, message: "Patch applied with conflicts".into() })
                } else {
                    Err(e)
                }
            }
        }
    })
}
