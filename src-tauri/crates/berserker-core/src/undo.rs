//! Undo journal.
//!
//! Every mutating operation records the refs before and after it. Operations that touch the index or
//! working tree also record both as commits (`index` and `work` snapshots) pinned under
//! `refs/gitberserker/undo/<id>/…`, so `git gc` can never take them. Undo restores refs, then only the
//! paths the operation changed, and refuses when those paths changed again afterwards. Undo is itself
//! journaled, so redo is "undo the undo".

use crate::error::{Error, Result};
use crate::repo::Repo;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_ENTRIES: usize = 50;
const PIN_PREFIX: &str = "refs/gitberserker/undo/";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RefSnapshot {
    /// `refs/heads/x` when HEAD is attached.
    pub head_ref: Option<String>,
    pub head_sha: Option<String>,
    pub refs: BTreeMap<String, String>,
    /// Stash commits, newest first, with their messages.
    pub stashes: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WipSnapshot {
    pub index_commit: String,
    pub work_commit: String,
}

/// How much of the working tree an operation can touch, and therefore what to snapshot.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", tag = "kind", content = "paths")]
pub enum WipScope {
    None,
    /// Tracked files only (reset --mixed, checkout -f): untracked files are never hashed.
    Tracked,
    /// Tracked files plus these paths, ignored or not (reset --hard over untracked files in its way).
    TrackedAnd(Vec<String>),
    /// Just these paths (discard of files, hunks or lines).
    Paths(Vec<String>),
    /// Tracked and untracked (stash -u, clean).
    All,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    pub id: String,
    pub time: i64,
    pub op: String,
    pub label: String,
    pub before: RefSnapshot,
    pub after: RefSnapshot,
    pub scope: WipScope,
    pub wip_before: Option<WipSnapshot>,
    pub wip_after: Option<WipSnapshot>,
    pub undone: bool,
    /// Set on entries created by an undo; points at the entry that was undone.
    pub undo_of: Option<String>,
    pub undoable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Journal {
    pub entries: Vec<JournalEntry>,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn new_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{:x}{:04x}", nanos, SEQ.fetch_add(1, Ordering::Relaxed) & 0xffff)
}

fn journal_path(repo: &Repo) -> Result<std::path::PathBuf> {
    Ok(repo.data_dir()?.join("journal.json"))
}

pub fn load(repo: &Repo) -> Result<Journal> {
    let p = journal_path(repo)?;
    match std::fs::read(&p) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Journal::default()),
        Err(e) => Err(e.into()),
    }
}

fn save(repo: &Repo, j: &Journal) -> Result<()> {
    let p = journal_path(repo)?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(j)?)?;
    std::fs::rename(&tmp, &p)?;
    Ok(())
}

pub fn snapshot_refs(repo: &Repo) -> Result<RefSnapshot> {
    let head = repo.head()?;
    let out = repo
        .cmd()
        .args(["for-each-ref", "--format=%(refname)%00%(objectname)", "refs/heads", "refs/tags"])
        .read_only()
        .quiet()
        .run()?;
    let mut refs = BTreeMap::new();
    for line in out.text().lines() {
        if let Some((n, o)) = line.split_once('\0') {
            refs.insert(n.to_string(), o.to_string());
        }
    }
    let stashes = crate::refs::list_stashes(repo)?.into_iter().map(|s| (s.sha, s.message)).collect();
    Ok(RefSnapshot { head_ref: head.full_ref, head_sha: head.sha, refs, stashes })
}

pub(crate) fn snapshot_commit(repo: &Repo, tree: &str, parent: Option<&str>, msg: &str) -> Result<String> {
    let mut cmd = repo
        .cmd()
        .env("GIT_AUTHOR_NAME", "GitBerserker")
        .env("GIT_AUTHOR_EMAIL", "gitberserker@localhost")
        .env("GIT_COMMITTER_NAME", "GitBerserker")
        .env("GIT_COMMITTER_EMAIL", "gitberserker@localhost")
        .args(["commit-tree", "--no-gpg-sign", "-m", msg])
        .quiet();
    if let Some(p) = parent {
        cmd = cmd.args(["-p", p]);
    }
    Ok(cmd.arg(tree).run()?.line())
}

fn nul(paths: &[String]) -> Vec<u8> {
    let mut v = Vec::new();
    for p in paths {
        v.extend_from_slice(p.as_bytes());
        v.push(0);
    }
    v
}

/// Tree of the working state for `scope`, built in a throwaway copy of the index.
pub fn worktree_tree(repo: &Repo, scope: &WipScope) -> Result<String> {
    let dir = repo.data_dir()?;
    let tmp = dir.join(format!("tmp-index-{}", new_id()));
    let real = repo.gitdir.join("index");
    if real.exists() {
        std::fs::copy(&real, &tmp)?;
    }
    let tmp_s = tmp.display().to_string();
    let result = (|| {
        let base = || repo.cmd().env("GIT_INDEX_FILE", &tmp_s).quiet();
        // `add` aborts on a pathspec that matches nothing (a deleted untracked file); such a path is
        // simply absent from the snapshot.
        let add_paths = |paths: &[String], force: bool| -> Result<()> {
            if paths.is_empty() {
                return Ok(());
            }
            let out = repo.cmd().env("GIT_INDEX_FILE", &tmp_s).args(["ls-files", "-z", "--"]).args(paths).read_only().quiet().run()?;
            let indexed: Vec<String> = out.stdout.split(|c| *c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
            let known = |p: &String| indexed.iter().any(|i| i == p || i.strip_prefix(p.as_str()).map_or(false, |rest| rest.starts_with('/')));
            let live: Vec<String> = paths.iter().filter(|p| repo.workdir.join(p.as_str()).symlink_metadata().is_ok() || known(p)).cloned().collect();
            if !live.is_empty() {
                let mut cmd = base().args(["add", "-A", "--ignore-errors"]);
                if force {
                    cmd = cmd.arg("--force");
                }
                cmd.args(["--pathspec-from-file=-", "--pathspec-file-nul"]).stdin(nul(&live)).run()?;
            }
            Ok(())
        };
        match scope {
            WipScope::None => {}
            WipScope::Tracked => {
                base().args(["add", "-u", "--ignore-errors"]).run()?;
            }
            WipScope::TrackedAnd(paths) => {
                base().args(["add", "-u", "--ignore-errors"]).run()?;
                add_paths(paths, true)?;
            }
            WipScope::All => {
                base().args(["add", "-A", "--ignore-errors"]).run()?;
            }
            WipScope::Paths(paths) => add_paths(paths, false)?,
        }
        Ok(repo.cmd().arg("write-tree").env("GIT_INDEX_FILE", &tmp_s).quiet().run()?.line())
    })();
    let _ = std::fs::remove_file(&tmp);
    result
}

pub fn snapshot_wip(repo: &Repo, id: &str, tag: &str, scope: &WipScope) -> Result<Option<WipSnapshot>> {
    if *scope == WipScope::None {
        return Ok(None);
    }
    // Unmerged entries cannot be written as a tree; such states are not snapshotted.
    let index_tree = match repo.cmd().arg("write-tree").ok_codes(&[0, 128]).quiet().run()? {
        o if o.code == 0 => o.line(),
        _ => return Ok(None),
    };
    let work_tree = worktree_tree(repo, scope)?;
    let head = repo.head()?.sha;
    let index_commit = snapshot_commit(repo, &index_tree, head.as_deref(), &format!("gitberserker {tag} index {id}"))?;
    let work_commit = snapshot_commit(repo, &work_tree, head.as_deref(), &format!("gitberserker {tag} work {id}"))?;
    for (name, sha) in [(format!("{PIN_PREFIX}{id}/{tag}-index"), &index_commit), (format!("{PIN_PREFIX}{id}/{tag}-work"), &work_commit)] {
        repo.cmd().args(["update-ref", &name, sha]).quiet().run()?;
    }
    Ok(Some(WipSnapshot { index_commit, work_commit }))
}

/// An operation in progress; call `finish` after the operation succeeded, `abandon` if it failed.
pub struct Pending {
    id: String,
    op: String,
    label: String,
    before: RefSnapshot,
    scope: WipScope,
    wip_before: Option<WipSnapshot>,
    undoable: bool,
    undo_of: Option<String>,
}

pub fn begin(repo: &Repo, op: &str, label: &str, scope: WipScope) -> Result<Pending> {
    let id = new_id();
    let before = snapshot_refs(repo)?;
    let wip_before = snapshot_wip(repo, &id, "before", &scope)?;
    Ok(Pending { id, op: op.to_string(), label: label.to_string(), before, scope, wip_before, undoable: true, undo_of: None })
}

pub fn begin_not_undoable(repo: &Repo, op: &str, label: &str) -> Result<Pending> {
    let mut p = begin(repo, op, label, WipScope::None)?;
    p.undoable = false;
    Ok(p)
}

impl Pending {
    pub fn finish(self, repo: &Repo) -> Result<JournalEntry> {
        let after = snapshot_refs(repo)?;
        let wip_after = match &self.wip_before {
            Some(wb) => snapshot_wip(repo, &self.id, "after", &after_scope(repo, &self.scope, wb)?)?,
            None => None,
        };
        let wip_changed = match (&self.wip_before, &wip_after) {
            (Some(b), Some(a)) => tree_of(repo, &b.work_commit)? != tree_of(repo, &a.work_commit)? || tree_of(repo, &b.index_commit)? != tree_of(repo, &a.index_commit)?,
            _ => false,
        };
        let entry = JournalEntry {
            id: self.id,
            time: now(),
            op: self.op,
            label: self.label,
            undoable: self.undoable && (after != self.before || wip_changed),
            before: self.before,
            after,
            scope: self.scope,
            wip_before: self.wip_before,
            wip_after,
            undone: false,
            undo_of: self.undo_of,
        };
        if !entry.undoable && entry.wip_before.is_some() {
            unpin(repo, &entry.id)?;
        }
        let mut j = load(repo)?;
        j.entries.push(entry.clone());
        prune(repo, &mut j)?;
        save(repo, &j)?;
        Ok(entry)
    }

    pub fn abandon(self, repo: &Repo) {
        let _ = unpin(repo, &self.id);
    }
}

/// A tracked-only after snapshot would miss files the operation left on disk but untracked (reset --mixed past
/// the commit that added them). Those paths are added, so both snapshots describe them the same way.
fn after_scope(repo: &Repo, scope: &WipScope, before: &WipSnapshot) -> Result<WipScope> {
    let mut extra = match scope {
        WipScope::Tracked => Vec::new(),
        WipScope::TrackedAnd(p) => p.clone(),
        other => return Ok(other.clone()),
    };
    let out = repo
        .cmd()
        .args(["diff-index", "--cached", "--name-only", "-z", "--no-renames", "--diff-filter=D", &before.work_commit, "--"])
        .read_only()
        .quiet()
        .run()?;
    for p in out.stdout.split(|c| *c == 0).filter(|s| !s.is_empty()) {
        let p = String::from_utf8_lossy(p).into_owned();
        if repo.workdir.join(&p).symlink_metadata().is_ok() && !extra.contains(&p) {
            extra.push(p);
        }
    }
    Ok(WipScope::TrackedAnd(extra))
}

fn tree_of(repo: &Repo, commit: &str) -> Result<String> {
    Ok(repo.cmd().args(["rev-parse", &format!("{commit}^{{tree}}")]).read_only().quiet().run()?.line())
}

fn unpin(repo: &Repo, id: &str) -> Result<()> {
    for tag in ["before-index", "before-work", "after-index", "after-work"] {
        let _ = repo.cmd().args(["update-ref", "-d", &format!("{PIN_PREFIX}{id}/{tag}")]).ok_codes(&[0, 1]).quiet().run();
    }
    Ok(())
}

fn prune(repo: &Repo, j: &mut Journal) -> Result<()> {
    while j.entries.len() > MAX_ENTRIES {
        let e = j.entries.remove(0);
        unpin(repo, &e.id)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoState {
    pub undo: Option<String>,
    pub undo_id: Option<String>,
    pub redo: Option<String>,
    pub redo_id: Option<String>,
    pub entries: Vec<JournalSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalSummary {
    pub id: String,
    pub time: i64,
    pub op: String,
    pub label: String,
    pub undone: bool,
    pub undoable: bool,
}

pub fn state(repo: &Repo) -> Result<UndoState> {
    let j = load(repo)?;
    let by_id = |id: &str| j.entries.iter().find(|e| e.id == id);
    let undo = j.entries.iter().rev().find(|e| e.undoable && !e.undone && e.undo_of.is_none());
    // Redo only while the newest action is an undo of an ordinary action.
    let redo = j.entries.iter().rev().find(|e| e.undoable).filter(|e| {
        !e.undone && e.undo_of.as_deref().and_then(by_id).map_or(false, |orig| orig.undo_of.is_none())
    });
    Ok(UndoState {
        undo: undo.map(|e| e.label.clone()),
        undo_id: undo.map(|e| e.id.clone()),
        redo: redo.map(|e| e.label.trim_start_matches("Undo: ").to_string()),
        redo_id: redo.map(|e| e.id.clone()),
        entries: j
            .entries
            .iter()
            .rev()
            .map(|e| JournalSummary { id: e.id.clone(), time: e.time, op: e.op.clone(), label: e.label.clone(), undone: e.undone, undoable: e.undoable })
            .collect(),
    })
}

fn changed_paths(repo: &Repo, a: &str, b: &str) -> Result<Vec<String>> {
    let out = repo.cmd().args(["diff", "--name-only", "-z", "--no-renames", a, b]).read_only().quiet().run()?;
    Ok(out.stdout.split(|c| *c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect())
}

fn restore_paths(repo: &Repo, source_commit: &str, paths: &[String], staged: bool) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let side = if staged { "--staged" } else { "--worktree" };
    repo.cmd()
        .args(["restore", &format!("--source={source_commit}"), side, "--pathspec-from-file=-", "--pathspec-file-nul"])
        .stdin(nul(paths))
        .run()?;
    Ok(())
}

fn paths_in_tree(repo: &Repo, commit: &str, paths: &[String]) -> Result<Vec<String>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let out = repo.cmd().args(["ls-tree", "-r", "--name-only", "-z", commit, "--"]).args(paths).read_only().quiet().run()?;
    Ok(out.stdout.split(|c| *c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect())
}

fn in_index(repo: &Repo, paths: &[String]) -> Result<Vec<String>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let out = repo.cmd().args(["ls-files", "-z", "--"]).args(paths).read_only().quiet().run()?;
    Ok(out.stdout.split(|c| *c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect())
}

pub fn undo(repo: &Repo, id: &str) -> Result<JournalEntry> {
    let j = load(repo)?;
    let entry = j.entries.iter().find(|e| e.id == id).cloned().ok_or_else(|| Error::msg("that action is no longer in the undo history"))?;
    if entry.undone {
        return Err(Error::msg("already undone"));
    }
    if !entry.undoable {
        return Err(Error::msg(format!("\"{}\" cannot be undone", entry.label)));
    }
    let now_refs = snapshot_refs(repo)?;
    if now_refs.head_ref != entry.after.head_ref || now_refs.head_sha != entry.after.head_sha {
        return Err(Error::msg("HEAD moved since this action; undoing it is no longer safe"));
    }
    let mut names: Vec<&String> = entry.before.refs.keys().chain(entry.after.refs.keys()).collect();
    names.sort();
    names.dedup();
    for name in &names {
        let (b, a) = (entry.before.refs.get(*name), entry.after.refs.get(*name));
        if b != a && now_refs.refs.get(*name) != a {
            return Err(Error::msg(format!("{name} changed since this action; undoing it is no longer safe")));
        }
    }
    let mut work_paths = Vec::new();
    let mut index_paths = Vec::new();
    if let (Some(wb), Some(wa)) = (&entry.wip_before, &entry.wip_after) {
        work_paths = changed_paths(repo, &wb.work_commit, &wa.work_commit)?;
        index_paths = changed_paths(repo, &wb.index_commit, &wa.index_commit)?;
        if !work_paths.is_empty() {
            let current = worktree_tree(repo, &WipScope::Paths(work_paths.clone()))?;
            let drift = repo.cmd().args(["diff", "--name-only", "-z", "--no-renames", &wa.work_commit, &current, "--"]).args(&work_paths).read_only().quiet().run()?;
            if !drift.stdout.is_empty() {
                let list: Vec<String> = drift.stdout.split(|c| *c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).take(5).collect();
                return Err(Error::msg(format!("these files changed after the action, undo would overwrite them: {}", list.join(", "))));
            }
        }
    }
    let scope = if work_paths.is_empty() && index_paths.is_empty() {
        WipScope::None
    } else {
        let mut all = work_paths.clone();
        all.extend(index_paths.iter().cloned());
        all.sort();
        all.dedup();
        WipScope::Paths(all)
    };
    let mut pending = begin(repo, "undo", &format!("Undo: {}", entry.label), scope)?;
    pending.undo_of = Some(entry.id.clone());
    let result = (|| -> Result<()> {
        let head_moved = entry.before.head_sha != entry.after.head_sha;
        let head_switched = entry.before.head_ref != entry.after.head_ref;
        if head_switched {
            match (&entry.before.head_ref, &entry.before.head_sha) {
                (Some(r), _) => {
                    if let Some(sha) = entry.before.refs.get(r) {
                        if repo.rev_parse(r)?.is_none() {
                            repo.cmd().args(["update-ref", r, sha]).run()?;
                        }
                    }
                    repo.cmd().args(["checkout", "--quiet", r.trim_start_matches("refs/heads/"), "--"]).run()?;
                }
                (None, Some(sha)) => {
                    repo.cmd().args(["checkout", "--quiet", "--detach", sha, "--"]).run()?;
                }
                (None, None) => {}
            }
        } else if head_moved {
            match &entry.before.head_sha {
                Some(sha) => {
                    let soft = matches!(entry.op.as_str(), "commit" | "amend" | "compose") || entry.wip_before.is_some();
                    repo.cmd().args(["reset", "--quiet", if soft { "--soft" } else { "--keep" }, sha, "--"]).run()?;
                }
                None => {
                    if let Some(r) = &entry.before.head_ref {
                        repo.cmd().args(["update-ref", "-d", r]).run()?;
                    }
                }
            }
        }
        let head_ref = entry.before.head_ref.as_ref();
        for name in &names {
            if Some(*name) == head_ref && (head_moved || head_switched) {
                continue;
            }
            let (b, a) = (entry.before.refs.get(*name), entry.after.refs.get(*name));
            if b == a {
                continue;
            }
            match b {
                Some(sha) => repo.cmd().args(["update-ref", "-m", "gitberserker undo", name.as_str(), sha]).run()?,
                None => repo.cmd().args(["update-ref", "-d", name.as_str()]).run()?,
            };
        }
        let current_stashes: Vec<String> = crate::refs::list_stashes(repo)?.into_iter().map(|s| s.sha).collect();
        for (sha, msg) in entry.before.stashes.iter().rev() {
            if !entry.after.stashes.iter().any(|(s, _)| s == sha) && !current_stashes.contains(sha) {
                repo.cmd().args(["stash", "store", "-m", msg, sha]).run()?;
            }
        }
        for (sha, _) in entry.after.stashes.iter().filter(|(s, _)| !entry.before.stashes.iter().any(|(b, _)| b == s)) {
            if let Some(st) = crate::refs::list_stashes(repo)?.into_iter().find(|s| &s.sha == sha) {
                repo.cmd().args(["stash", "drop", "--quiet", &st.name]).run()?;
            }
        }
        if let Some(wb) = &entry.wip_before {
            let idx_src = paths_in_tree(repo, &wb.index_commit, &index_paths)?;
            let idx_now = in_index(repo, &index_paths)?;
            let mut idx_targets: Vec<String> = idx_src.iter().chain(idx_now.iter()).cloned().collect();
            idx_targets.sort();
            idx_targets.dedup();
            restore_paths(repo, &wb.index_commit, &idx_targets, true)?;
            let present = paths_in_tree(repo, &wb.work_commit, &work_paths)?;
            // Removed first: a file the action created can sit where the restored folder goes.
            for p in work_paths.iter().filter(|p| !present.contains(p)) {
                let full = repo.workdir.join(p);
                if full.is_file() {
                    std::fs::remove_file(full)?;
                }
            }
            restore_paths(repo, &wb.work_commit, &present, false)?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            let new_entry = pending.finish(repo)?;
            let mut j = load(repo)?;
            if let Some(e) = j.entries.iter_mut().find(|e| e.id == entry.id) {
                e.undone = true;
            }
            if let Some(orig) = &entry.undo_of {
                if let Some(e) = j.entries.iter_mut().find(|e| &e.id == orig) {
                    e.undone = false;
                }
            }
            save(repo, &j)?;
            Ok(new_entry)
        }
        Err(e) => {
            pending.abandon(repo);
            Err(e)
        }
    }
}

/// Runs `f` as a journaled operation.
pub fn journaled<T>(repo: &Repo, op: &str, label: &str, scope: WipScope, f: impl FnOnce() -> Result<T>) -> Result<T> {
    let pending = begin(repo, op, label, scope)?;
    match f() {
        Ok(v) => {
            pending.finish(repo)?;
            Ok(v)
        }
        Err(e) => {
            // A failed op may still have moved things (e.g. a merge that stopped on conflicts).
            let _ = pending.finish(repo);
            Err(e)
        }
    }
}
