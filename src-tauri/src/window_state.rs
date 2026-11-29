//! The main window's position and size: remembered when it closes, restored at launch.

use crate::settings::{self, WindowState};
use crate::state::AppState;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, Window};

/// x, y, inner width and height while the window is neither maximized, minimized nor full screen:
/// what it returns to when the maximized or full-screen state is left.
static NORMAL: Mutex<Option<(i32, i32, u32, u32)>> = Mutex::new(None);

fn geometry(window: &Window) -> Option<(i32, i32, u32, u32)> {
    if window.is_maximized().ok()? || window.is_minimized().ok()? || window.is_fullscreen().ok()? {
        return None;
    }
    let p = window.outer_position().ok()?;
    let s = window.inner_size().ok()?;
    Some((p.x, p.y, s.width, s.height))
}

/// Call on every move and resize.
pub fn track(window: &Window) {
    if let Some(g) = geometry(window) {
        *NORMAL.lock().unwrap() = Some(g);
    }
}

pub fn save(window: &Window) {
    let Some((x, y, width, height)) = geometry(window).or_else(|| *NORMAL.lock().unwrap()) else { return };
    let state = WindowState { x, y, width, height, maximized: window.is_maximized().unwrap_or(false), fullscreen: window.is_fullscreen().unwrap_or(false) };
    let app = window.app_handle();
    let s = app.state::<AppState>();
    let mut settings = s.settings.write().unwrap();
    settings.window.state = Some(state);
    let _ = settings::save(&s.config_dir, &settings);
}

/// A saved position on a screen that is gone (unplugged monitor) would leave the window out of reach.
fn reachable(window: &WebviewWindow, x: i32, y: i32) -> bool {
    let (px, py) = (x + 60, y + 20);
    window
        .available_monitors()
        .map(|monitors| {
            monitors.iter().any(|m| {
                let (pos, size) = (m.position(), m.size());
                px >= pos.x && px < pos.x + size.width as i32 && py >= pos.y && py < pos.y + size.height as i32
            })
        })
        .unwrap_or(false)
}

pub fn restore(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else { return };
    let Some(saved) = app.state::<AppState>().settings.read().unwrap().window.state.clone() else { return };
    if reachable(&window, saved.x, saved.y) {
        let _ = window.set_position(PhysicalPosition::new(saved.x, saved.y));
    }
    let _ = window.set_size(PhysicalSize::new(saved.width, saved.height));
    *NORMAL.lock().unwrap() = Some((saved.x, saved.y, saved.width, saved.height));
    if saved.maximized {
        let _ = window.maximize();
    }
    if saved.fullscreen {
        let _ = window.set_fullscreen(true);
    }
}
