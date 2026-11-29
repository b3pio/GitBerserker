use crate::settings::Settings;
use crate::watch::RepoWatcher;
use berserker_core::git::CommandRecord;
use berserker_core::{CancelToken, Git, Repo};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, RwLock};

pub const OPLOG_MAX: usize = 2000;

/// What the settings add to every git command, plus git's login to the connected GitHub.
fn with_service_auth(s: &Settings) -> berserker_core::git::Overrides {
    let mut o = s.git_overrides();
    o.config.extend(crate::integrations::git_auth(s));
    o
}

pub struct AppState {
    pub git: RwLock<Option<Arc<Git>>>,
    pub git_error: RwLock<Option<String>>,
    pub repos: Mutex<HashMap<String, Repo>>,
    pub watchers: Mutex<HashMap<String, RepoWatcher>>,
    pub ops: Mutex<HashMap<u64, CancelToken>>,
    pub next_op: AtomicU64,
    pub settings: RwLock<Settings>,
    pub config_dir: PathBuf,
    pub oplog: Arc<Mutex<VecDeque<CommandRecord>>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub message: String,
    pub kind: String,
    pub stderr: Option<String>,
}

impl ApiError {
    pub fn msg(m: impl Into<String>) -> Self {
        ApiError { message: m.into(), kind: "message".into(), stderr: None }
    }
}

impl From<berserker_core::Error> for ApiError {
    fn from(e: berserker_core::Error) -> Self {
        ApiError { message: e.to_string(), kind: e.kind().into(), stderr: e.stderr().map(str::to_string) }
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        ApiError::msg(e.to_string())
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

impl AppState {
    pub fn git(&self) -> ApiResult<Arc<Git>> {
        if let Some(g) = self.git.read().unwrap().clone() {
            return Ok(g);
        }
        let (path, overrides) = {
            let s = self.settings.read().unwrap();
            (s.git_path.clone(), with_service_auth(&s))
        };
        match Git::locate(Some(std::path::Path::new(&path)).filter(|_| !path.is_empty())) {
            Ok(g) => {
                g.set_overrides(overrides);
                let g = Arc::new(g);
                *self.git.write().unwrap() = Some(g.clone());
                *self.git_error.write().unwrap() = None;
                Ok(g)
            }
            Err(e) => {
                *self.git_error.write().unwrap() = Some(e.to_string());
                Err(e.into())
            }
        }
    }

    pub fn reset_git(&self) {
        *self.git.write().unwrap() = None;
        self.repos.lock().unwrap().clear();
    }

    /// Pushes what the settings add to every git command into the running `Git`.
    pub fn apply_git_overrides(&self) {
        let overrides = with_service_auth(&self.settings.read().unwrap());
        if let Some(g) = self.git.read().unwrap().as_ref() {
            g.set_overrides(overrides);
        }
    }

    /// The current settings, for the `settings-changed` event.
    pub fn settings_snapshot(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }

    /// Repositories are keyed by the path the UI uses for the tab.
    pub fn repo(&self, key: &str) -> ApiResult<Repo> {
        if let Some(r) = self.repos.lock().unwrap().get(key) {
            return Ok(r.clone());
        }
        let r = Repo::open(self.git()?, std::path::Path::new(key))?;
        self.repos.lock().unwrap().insert(key.to_string(), r.clone());
        Ok(r)
    }
}
