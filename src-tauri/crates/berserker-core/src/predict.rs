//! Conflict prediction, entirely local.
//!
//! Your side is HEAD, or HEAD plus uncommitted tracked changes as a throwaway commit. Each target
//! (upstream, default branch, and remote branches with recent activity) is test-merged with
//! `git merge-tree --write-tree`, which touches neither the index nor the working tree. Files changed
//! on both sides without a textual conflict are reported as overlaps.

use crate::error::Result;
use crate::refs::{self, RefKind};
use crate::repo::Repo;
use crate::undo::{self, WipScope};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PredictOptions {
    #[serde(default = "yes")]
    pub include_wip: bool,
    /// Explicit targets; empty = automatic.
    #[serde(default)]
    pub targets: Vec<String>,
    /// Remote branches with commits newer than this many days are checked.
    #[serde(default = "default_days")]
    pub recent_days: u32,
    #[serde(default = "default_max")]
    pub max_targets: usize,
}

fn yes() -> bool {
    true
}
fn default_days() -> u32 {
    21
}
fn default_max() -> usize {
    25
}

impl Default for PredictOptions {
    fn default() -> Self {
        PredictOptions { include_wip: true, targets: Vec::new(), recent_days: default_days(), max_targets: default_max() }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prediction {
    pub target: String,
    pub reason: String,
    pub author: String,
    pub last_commit_time: i64,
    pub conflicts: Vec<String>,
    pub overlaps: Vec<String>,
    /// Target already contained in your side: nothing to merge.
    pub up_to_date: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PredictReport {
    pub ours: String,
    pub includes_wip: bool,
    pub predictions: Vec<Prediction>,
}

fn names(out: &[u8]) -> Vec<String> {
    out.split(|c| *c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect()
}

fn our_side(repo: &Repo, include_wip: bool) -> Result<(String, bool)> {
    let head = repo.head()?.sha.ok_or_else(|| crate::error::Error::msg("no commits yet"))?;
    if !include_wip {
        return Ok((head, false));
    }
    let tree = undo::worktree_tree(repo, &WipScope::Tracked)?;
    let head_tree = repo.cmd().args(["rev-parse", &format!("{head}^{{tree}}")]).read_only().quiet().run()?.line();
    if tree == head_tree {
        return Ok((head, false));
    }
    let c = undo::snapshot_commit(repo, &tree, Some(&head), "gitberserker conflict prediction")?;
    Ok((c, true))
}

pub fn auto_targets(repo: &Repo, opts: &PredictOptions) -> Result<Vec<(String, String)>> {
    let all = refs::list_refs(repo)?;
    let head = all.iter().find(|r| r.is_head);
    let mut out: Vec<(String, String)> = Vec::new();
    let push = |name: String, reason: &str, out: &mut Vec<(String, String)>| {
        if !out.iter().any(|(n, _)| *n == name) {
            out.push((name, reason.to_string()));
        }
    };
    if let Some(up) = head.and_then(|h| h.upstream.clone()) {
        push(up, "upstream", &mut out);
    }
    for r in all.iter().filter(|r| r.kind == RefKind::Remote && r.short.ends_with("/HEAD")) {
        if let Some(t) = &r.symbolic_target {
            push(t.trim_start_matches("refs/remotes/").to_string(), "default branch", &mut out);
        }
    }
    let cutoff = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) - opts.recent_days as i64 * 86_400;
    let mut recent: Vec<&refs::RefInfo> = all.iter().filter(|r| r.kind == RefKind::Remote && !r.short.ends_with("/HEAD") && r.date >= cutoff).collect();
    recent.sort_by_key(|r| -r.date);
    for r in recent {
        push(r.short.clone(), "recent remote activity", &mut out);
    }
    if let Some(h) = head {
        out.retain(|(n, _)| *n != h.short);
    }
    out.truncate(opts.max_targets);
    Ok(out)
}

pub fn predict(repo: &Repo, opts: &PredictOptions) -> Result<PredictReport> {
    let (ours, includes_wip) = our_side(repo, opts.include_wip)?;
    let targets: Vec<(String, String)> =
        if opts.targets.is_empty() { auto_targets(repo, opts)? } else { opts.targets.iter().map(|t| (t.clone(), "selected".to_string())).collect() };
    let mut predictions = Vec::new();
    for (target, reason) in targets {
        let mut p = Prediction { target: target.clone(), reason, author: String::new(), last_commit_time: 0, conflicts: Vec::new(), overlaps: Vec::new(), up_to_date: false, error: None };
        let info = repo.cmd().args(["log", "-1", "--format=%an%x00%ct", "--end-of-options", &target, "--"]).ok_codes(&[0, 128]).read_only().quiet().run()?;
        if info.code != 0 {
            p.error = Some("unknown revision".into());
            predictions.push(p);
            continue;
        }
        let text = info.line();
        let mut f = text.split('\0');
        p.author = f.next().unwrap_or("").to_string();
        p.last_commit_time = f.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let contained = repo.cmd().args(["merge-base", "--is-ancestor", &target, &ours]).ok_codes(&[0, 1]).read_only().quiet().run()?;
        if contained.code == 0 {
            p.up_to_date = true;
            predictions.push(p);
            continue;
        }
        let mt = repo.cmd().args(["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", &ours, &target]).ok_codes(&[0, 1]).read_only().quiet().run();
        match mt {
            Ok(o) => {
                let mut n = names(&o.stdout);
                if !n.is_empty() {
                    n.remove(0);
                }
                let set: BTreeSet<String> = n.into_iter().collect();
                p.conflicts = set.into_iter().collect();
            }
            Err(e) => {
                p.error = Some(e.to_string());
                predictions.push(p);
                continue;
            }
        }
        if let Ok(mb) = repo.cmd().args(["merge-base", &ours, &target]).read_only().quiet().run() {
            let mb = mb.line();
            let mine: BTreeSet<String> = names(&repo.cmd().args(["diff", "--name-only", "-z", "--no-renames", &mb, &ours]).read_only().quiet().run()?.stdout).into_iter().collect();
            let theirs: BTreeSet<String> = names(&repo.cmd().args(["diff", "--name-only", "-z", "--no-renames", &mb, &target]).read_only().quiet().run()?.stdout).into_iter().collect();
            p.overlaps = mine.intersection(&theirs).filter(|f| !p.conflicts.contains(f)).cloned().collect();
        }
        predictions.push(p);
    }
    Ok(PredictReport { ours, includes_wip, predictions })
}
