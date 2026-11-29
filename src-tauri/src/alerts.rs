//! Desktop notifications for things that finish while the window is not in front. Off unless the user
//! turned them on in Preferences.

use crate::state::{ApiError, AppState};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

fn window_in_front(app: &AppHandle) -> bool {
    app.get_webview_window("main").and_then(|w| w.is_focused().ok()).unwrap_or(false)
}

/// `force` skips the "window is in the background" test; the Preferences test button uses it.
pub fn desktop(app: &AppHandle, title: &str, body: &str, force: bool) {
    let enabled = app.state::<AppState>().settings.read().unwrap().notify.desktop;
    if !enabled || (!force && window_in_front(app)) {
        return;
    }
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        eprintln!("desktop notification failed: {e}");
    }
}

fn folder_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

/// What a failed command says, in one short line: git's last stderr line, else the error message.
fn reason(e: &ApiError) -> String {
    let line = e.stderr.as_deref().and_then(|s| s.lines().rev().find(|l| !l.trim().is_empty())).unwrap_or(&e.message);
    line.trim().chars().take(160).collect()
}

/// A network operation the user started has ended.
pub fn finished(app: &AppHandle, what: &str, repo: &str, error: Option<&ApiError>) {
    let name = if repo.is_empty() { String::new() } else { folder_name(repo) };
    match error {
        None => desktop(app, &format!("{what} finished"), &name, false),
        Some(e) if e.kind == "cancelled" => {}
        Some(e) => desktop(app, &format!("{what} failed"), &format!("{name}: {}", reason(e)).trim_start_matches(": ").to_string(), false),
    }
}

/// The background fetch brought in new commits.
pub fn fetched(app: &AppHandle, repo: &str, branches: usize) {
    let body = format!("{}: {} updated", folder_name(repo), if branches == 1 { "1 remote branch".to_string() } else { format!("{branches} remote branches") });
    desktop(app, "New commits fetched", &body, false);
}

pub fn fetch_failed(app: &AppHandle, repo: &str, error: &ApiError) {
    desktop(app, "Automatic fetch failed", &format!("{}: {}", folder_name(repo), reason(error)), false);
}
