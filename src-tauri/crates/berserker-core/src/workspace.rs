//! Local workspaces: named groups of repositories with a status dashboard and bulk fetch/pull.

use crate::error::Result;
use crate::git::{CancelToken, Git};
use crate::repo::Repo;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub repos: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceStore {
    pub workspaces: Vec<Workspace>,
}

impl WorkspaceStore {
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read(path) {
            Ok(b) => Ok(serde_json::from_slice(&b)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RepoSummary {
    pub path: String,
    pub name: String,
    pub error: Option<String>,
    pub branch: Option<String>,
    pub detached: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub changes: usize,
    pub conflicts: usize,
    pub stashes: usize,
    pub state: String,
    pub last_commit_time: i64,
    pub last_commit_subject: String,
}

pub fn summarize(git: &Arc<Git>, path: &str) -> RepoSummary {
    let mut s = RepoSummary { path: path.to_string(), ..Default::default() };
    let repo = match Repo::open(git.clone(), Path::new(path)) {
        Ok(r) => r,
        Err(e) => {
            s.error = Some(e.to_string());
            s.name = Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            return s;
        }
    };
    s.name = repo.name();
    match crate::status::status(&repo) {
        Ok(st) => {
            s.branch = st.branch.clone();
            s.detached = st.branch.is_none() && st.oid.is_some();
            s.upstream = st.upstream.clone();
            s.ahead = st.ahead;
            s.behind = st.behind;
            s.changes = st.change_count();
            s.conflicts = st.conflicted.len();
        }
        Err(e) => s.error = Some(e.to_string()),
    }
    s.stashes = crate::refs::list_stashes(&repo).map(|l| l.len()).unwrap_or(0);
    s.state = format!("{:?}", repo.state()).split([' ', '{']).next().unwrap_or("").to_string();
    if let Ok(o) = repo.cmd().args(["log", "-1", "--format=%ct%x00%s"]).ok_codes(&[0, 128]).read_only().quiet().run() {
        let l = o.line();
        let mut f = l.split('\0');
        s.last_commit_time = f.next().and_then(|t| t.parse().ok()).unwrap_or(0);
        s.last_commit_subject = f.next().unwrap_or("").to_string();
    }
    s
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum BulkAction {
    Fetch,
    PullFfOnly,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkResult {
    pub path: String,
    pub ok: bool,
    pub message: String,
}

/// Runs `action` on every repository, `parallel` at a time.
pub fn bulk(git: &Arc<Git>, paths: &[String], action: BulkAction, parallel: usize, cancel: &CancelToken) -> Vec<BulkResult> {
    let queue = std::sync::Mutex::new(paths.to_vec());
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..parallel.max(1).min(paths.len().max(1)) {
            scope.spawn(|| loop {
                let next = queue.lock().unwrap().pop();
                let Some(path) = next else { break };
                let r = (|| -> Result<String> {
                    let repo = Repo::open(git.clone(), Path::new(&path))?;
                    match action {
                        BulkAction::Fetch => {
                            crate::ops::fetch(&repo, &crate::ops::FetchOptions { all: true, prune: true, ..Default::default() }, cancel, &mut |_| {})?;
                            Ok("fetched".into())
                        }
                        BulkAction::PullFfOnly => {
                            let o = crate::ops::pull(&repo, crate::ops::PullMode::FfOnly, false, cancel, &mut |_| {})?;
                            Ok(o.message)
                        }
                    }
                })();
                let item = match r {
                    Ok(m) => BulkResult { path, ok: true, message: m },
                    Err(e) => BulkResult { path, ok: false, message: e.to_string() },
                };
                results.lock().unwrap().push(item);
            });
        }
    });
    let mut out = results.into_inner().unwrap();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}
