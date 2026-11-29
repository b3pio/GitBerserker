//! Requests from outside the window: Explorer, `berserk open` and `berserk propose-commit` start
//! GitBerserker with arguments, and a second start hands them to the running window (a local pipe kept
//! by the single-instance plugin; nothing listens on the network).

use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

/// `berserk propose-commit` refuses a longer message with the same limit.
const MAX_MESSAGE: u64 = berserker_core::PROPOSAL_MAX_BYTES;
/// Folder in the temp directory where `berserk propose-commit` leaves messages; read once, then removed.
const PROPOSALS: &str = "gitberserker-proposals";

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OpenRequest {
    pub repo: String,
    /// A full or abbreviated commit id to show.
    pub commit: Option<String>,
    /// A working-tree file whose changes to show, relative to the repository.
    pub diff: Option<String>,
    /// A commit message offered for the user to use (they still commit).
    pub message: Option<String>,
}

fn read_message(path: &Path) -> Option<String> {
    let text = read_limited(path);
    // A proposal is removed even when it is refused, so none is left behind in the temp folder.
    if path.parent().is_some_and(|d| d.ends_with(PROPOSALS)) && std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        let _ = std::fs::remove_file(path);
    }
    let text = text?.trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn read_limited(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_MESSAGE {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// `GitBerserker [PATH] [--repo PATH] [--commit ID] [--diff FILE] [--propose-message-file FILE]`;
/// `args[0]` is the program. Nothing to open gives `None`.
pub fn parse_args(args: &[String], cwd: &Path) -> Option<OpenRequest> {
    let mut req = OpenRequest::default();
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--repo" => req.repo = it.next()?.clone(),
            "--commit" => req.commit = it.next().cloned(),
            "--diff" => req.diff = it.next().cloned(),
            "--propose-message-file" => req.message = it.next().and_then(|f| read_message(&cwd.join(f))),
            other if !other.starts_with('-') && req.repo.is_empty() => req.repo = other.to_string(),
            _ => {}
        }
    }
    if req.repo.trim().is_empty() {
        return None;
    }
    let repo = Path::new(&req.repo);
    req.repo = if repo.is_absolute() { req.repo.clone() } else { cwd.join(repo).to_string_lossy().into_owned() };
    req.commit = req.commit.filter(|c| (4..=64).contains(&c.len()) && c.chars().all(|ch| ch.is_ascii_hexdigit()));
    req.diff = req.diff.map(|d| d.replace('\\', "/")).filter(|d| !d.is_empty() && !d.starts_with('/') && !d.split('/').any(|s| s == ".."));
    Some(req)
}

/// The request GitBerserker was started with, until the window takes it.
#[derive(Default)]
pub struct Pending(pub Mutex<Option<OpenRequest>>);

#[tauri::command]
pub fn take_open_request(pending: State<'_, Pending>) -> Option<OpenRequest> {
    pending.0.lock().unwrap().take()
}

/// A second start: show the window and pass its request on.
pub fn second_instance(app: &AppHandle, args: Vec<String>, cwd: String) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    if let Some(req) = parse_args(&args, Path::new(&cwd)) {
        let _ = app.emit("open-request", req);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        std::iter::once("GitBerserker.exe").chain(list.iter().copied()).map(String::from).collect()
    }

    #[test]
    fn arguments_become_a_request() {
        let cwd = std::env::temp_dir();
        let saga = if cfg!(windows) { "C:\\code\\saga" } else { "/code/saga" };
        assert_eq!(parse_args(&args(&[]), &cwd), None);
        let r = parse_args(&args(&[saga, "--commit", "abc1234", "--diff", "src\\a b.rs"]), &cwd).unwrap();
        assert_eq!((r.repo.as_str(), r.commit.as_deref(), r.diff.as_deref()), (saga, Some("abc1234"), Some("src/a b.rs")));
        let r = parse_args(&args(&["--repo", "saga", "--commit", "not-a-sha;rm", "--diff", "../outside"]), &cwd).unwrap();
        assert!(r.repo.ends_with("saga") && Path::new(&r.repo).is_absolute());
        assert_eq!((r.commit, r.diff), (None, None), "odd ids and paths outside the repository are dropped");

        let dir = std::env::temp_dir().join(PROPOSALS);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("test-proposal.txt");
        std::fs::write(&file, "  Tune the oars\n\nLonger strokes.\n").unwrap();
        let r = parse_args(&args(&["--repo", saga, "--propose-message-file", &file.to_string_lossy()]), &cwd).unwrap();
        assert_eq!(r.message.as_deref(), Some("Tune the oars\n\nLonger strokes."));
        assert!(!file.exists(), "a proposal is read once");

        let big = dir.join("test-proposal-too-long.txt");
        std::fs::write(&big, "x".repeat(MAX_MESSAGE as usize + 1)).unwrap();
        let r = parse_args(&args(&["--repo", saga, "--propose-message-file", &big.to_string_lossy()]), &cwd).unwrap();
        assert_eq!(r.message, None);
        assert!(!big.exists(), "a refused proposal is not left behind");
    }
}
