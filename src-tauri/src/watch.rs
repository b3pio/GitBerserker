use berserker_core::Repo;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoChanged {
    pub repo: String,
    pub worktree: bool,
    pub index: bool,
    pub refs: bool,
}

pub struct RepoWatcher {
    _watcher: RecommendedWatcher,
    stop: Arc<AtomicBool>,
}

impl Drop for RepoWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct Pending {
    worktree: BTreeSet<String>,
    index: bool,
    refs: bool,
}

/// Git-dir files whose change alters what the app shows: HEADs, refs, an operation in progress, config.
/// Everything else there is written while git only reads (LFS temp files from the clean filter that
/// `git status` runs, submodules' own git dirs, objects, logs), and reacting to it made refreshes feed
/// themselves.
fn moves_refs(rel: &str) -> bool {
    rel == "HEAD"
        || rel.starts_with("refs/")
        || rel == "packed-refs"
        || rel.ends_with("_HEAD")
        || rel.starts_with("rebase-merge")
        || rel.starts_with("rebase-apply")
        || rel.starts_with("sequencer")
        || rel == "config"
        || rel == "shallow"
        || (rel.starts_with("worktrees/") && rel.ends_with("/HEAD"))
}

/// Classifies one path: Some(relative path) for working-tree files, otherwise flags git-dir changes.
fn classify(p: &Path, workdir: &Path, gitdirs: &[PathBuf], pending: &mut Pending) {
    for g in gitdirs {
        if let Ok(rel) = p.strip_prefix(g) {
            let rel = rel.to_string_lossy().replace('\\', "/");
            if rel.ends_with(".lock") {
                return;
            }
            if rel == "index" {
                pending.index = true;
            } else if moves_refs(&rel) {
                pending.refs = true;
            }
            return;
        }
    }
    if let Ok(rel) = p.strip_prefix(workdir) {
        let rel = rel.to_string_lossy().replace('\\', "/");
        // A nested repository's own git dir changes while it is only read, like ours.
        if !rel.is_empty() && !rel.split('/').any(|s| s == ".git") {
            pending.worktree.insert(rel);
        }
    }
}

/// Drops paths git ignores, so build output and server caches inside the repository do not
/// trigger status refreshes.
fn any_relevant(repo: &Repo, paths: &BTreeSet<String>) -> bool {
    if paths.len() > 2000 {
        return true;
    }
    let mut input = Vec::new();
    for p in paths {
        input.extend_from_slice(p.as_bytes());
        input.push(0);
    }
    match repo.cmd().args(["check-ignore", "-z", "--stdin", "--no-index"]).stdin(input).ok_codes(&[0, 1]).read_only().quiet().run() {
        Ok(out) => {
            let ignored = out.stdout.split(|c| *c == 0).filter(|s| !s.is_empty()).count();
            ignored < paths.len()
        }
        Err(_) => true,
    }
}

pub fn start(app: AppHandle, repo_key: String, repo: Repo) -> notify::Result<RepoWatcher> {
    let (tx, rx) = mpsc::channel::<Event>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if let Ok(e) = res {
            let _ = tx.send(e);
        }
    })?;
    let workdir = repo.workdir.clone();
    watcher.watch(&workdir, RecursiveMode::Recursive)?;
    let mut gitdirs = vec![repo.gitdir.clone()];
    if !repo.gitdir.starts_with(&workdir) {
        watcher.watch(&repo.gitdir, RecursiveMode::Recursive)?;
    }
    if repo.common_dir != repo.gitdir {
        gitdirs.push(repo.common_dir.clone());
        if !repo.common_dir.starts_with(&workdir) {
            let _ = watcher.watch(&repo.common_dir, RecursiveMode::Recursive);
        }
    }
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    std::thread::spawn(move || {
        let quiet = Duration::from_millis(350);
        let max_wait = Duration::from_millis(1500);
        let mut window: Option<(Instant, Instant)> = None;
        let mut pending = Pending::default();
        loop {
            if stop2.load(Ordering::SeqCst) {
                break;
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(ev) => {
                    let before = (pending.worktree.len(), pending.index, pending.refs);
                    for p in &ev.paths {
                        classify(p, &workdir, &gitdirs, &mut pending);
                    }
                    if (pending.worktree.len(), pending.index, pending.refs) != before {
                        let now = Instant::now();
                        let w = window.get_or_insert((now, now));
                        w.1 = now;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if let Some((first, last)) = window {
                let now = Instant::now();
                if now.duration_since(last) >= quiet || now.duration_since(first) >= max_wait {
                    window = None;
                    let p = std::mem::take(&mut pending);
                    // Nested repositories (submodules) report their own .git churn; treat as working-tree changes.
                    let worktree = !p.worktree.is_empty() && any_relevant(&repo, &p.worktree);
                    if worktree || p.index || p.refs {
                        let _ = app.emit("repo-changed", RepoChanged { repo: repo_key.clone(), worktree, index: p.index, refs: p.refs });
                    }
                }
            }
        }
    });
    Ok(RepoWatcher { _watcher: watcher, stop })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_that_show_count() {
        let work = PathBuf::from("C:/r");
        let git = work.join(".git");
        let gitdirs = [git.clone()];
        let mut p = Pending::default();
        for f in ["lfs/tmp/1713804902", "modules/[vehicles]/index", "modules/[vehicles]/HEAD", "objects/ab/cd", "logs/HEAD", "gitberserker/journal.json", "refs/heads/main.lock", "worktrees/w/index", "COMMIT_EDITMSG"] {
            classify(&git.join(f), &work, &gitdirs, &mut p);
        }
        classify(&work.join("nested/.git/lfs/tmp/x"), &work, &gitdirs, &mut p);
        assert!(!p.refs && !p.index && p.worktree.is_empty(), "nothing that only reading writes counts: {:?}", p.worktree);
        classify(&git.join("index"), &work, &gitdirs, &mut p);
        assert!(p.index && !p.refs);
        for f in ["HEAD", "refs/heads/main", "packed-refs", "MERGE_HEAD", "rebase-merge/done", "config", "worktrees/w/HEAD"] {
            let mut q = Pending::default();
            classify(&git.join(f), &work, &gitdirs, &mut q);
            assert!(q.refs, "{f}");
        }
        classify(&work.join("server-data/a.lua"), &work, &gitdirs, &mut p);
        assert_eq!(p.worktree.iter().collect::<Vec<_>>(), ["server-data/a.lua"]);
    }
}