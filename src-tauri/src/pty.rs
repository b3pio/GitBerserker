//! In-app terminal: one pseudo-console per session (ConPTY on Windows), output streamed to the window as
//! `pty-data` events and the end as `pty-exit`.

use crate::state::{ApiError, ApiResult, AppState};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

struct Session {
    master: Box<dyn MasterPty + Send>,
    input: Sender<Vec<u8>>,
    child: Box<dyn Child + Send + Sync>,
}

/// Input goes to the shell on its own thread: a write blocks while the program in the terminal reads no
/// input, and that must not hold up the window or the other terminals. The thread ends with the session.
fn spawn_writer(mut writer: Box<dyn Write + Send>) -> Sender<Vec<u8>> {
    let (tx, rx) = channel::<Vec<u8>>();
    std::thread::spawn(move || {
        for data in rx {
            if writer.write_all(&data).and_then(|_| writer.flush()).is_err() {
                break;
            }
        }
    });
    tx
}

#[derive(Default)]
pub struct PtyState {
    next: AtomicU64,
    sessions: Mutex<HashMap<u64, Session>>,
}

#[derive(Clone, Serialize)]
struct Chunk {
    id: u64,
    data: String,
}

fn err(e: impl std::fmt::Display) -> ApiError {
    ApiError::msg(e.to_string())
}

/// Splits `buf` at the last complete UTF-8 character; the rest waits for the next read.
pub fn take_utf8(buf: &mut Vec<u8>) -> String {
    let cut = match std::str::from_utf8(buf) {
        Ok(_) => buf.len(),
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        Err(_) => buf.len(),
    };
    let rest = buf.split_off(cut);
    let text = String::from_utf8_lossy(buf).into_owned();
    *buf = rest;
    text
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
}

/// The shell for a choice in the In-App Terminal preferences, with its arguments.
#[cfg(not(windows))]
fn shell(choice: &str, _git_exe: Option<&Path>, _cwd: &str) -> ApiResult<(PathBuf, Vec<String>)> {
    let named = |n: &str| on_path(n).or_else(|| Some(PathBuf::from("/bin").join(n)).filter(|p| p.is_file()));
    let chosen = matches!(choice, "bash" | "zsh" | "fish").then(|| named(choice)).flatten();
    let login = std::env::var_os("SHELL").map(PathBuf::from).filter(|p| p.is_file());
    let path = chosen.or(login).or_else(|| named("bash")).or_else(|| named("sh")).ok_or_else(|| ApiError::msg("no shell was found to run"))?;
    Ok((path, Vec::new()))
}

/// The shell for a choice in the In-App Terminal preferences, with its arguments.
#[cfg(windows)]
fn shell(choice: &str, git_exe: Option<&Path>, cwd: &str) -> ApiResult<(PathBuf, Vec<String>)> {
    let system = |rel: &str| std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join(rel)).filter(|p| p.is_file());
    let windows_ps = || system(r"System32\WindowsPowerShell\v1.0\powershell.exe").or_else(|| on_path("powershell.exe"));
    let found = match choice {
        "pwsh" => on_path("pwsh.exe").or_else(|| std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join(r"PowerShell\7\pwsh.exe")).filter(|p| p.is_file())),
        "cmd" => system(r"System32\cmd.exe"),
        "git-bash" => {
            let root = git_exe.and_then(|g| g.parent()?.parent().map(Path::to_path_buf));
            let bash = root.map(|r| r.join("bin").join("bash.exe")).filter(|p| p.is_file());
            return bash.map(|b| (b, vec!["--login".into(), "-i".into()])).ok_or_else(|| ApiError::msg("bash.exe was not found next to git; choose another shell in Preferences"));
        }
        _ => windows_ps(),
    };
    let path = found.or_else(windows_ps).ok_or_else(|| ApiError::msg("no shell was found to run"))?;
    if path.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("cmd")) {
        return Ok((path, vec![]));
    }
    // PowerShell reads a starting folder with [brackets] as a wildcard and falls back to its own folder.
    let set = format!("Set-Location -LiteralPath '{}'", cwd.replace('\'', "''"));
    Ok((path, vec!["-NoLogo".into(), "-NoExit".into(), "-Command".into(), set]))
}

#[tauri::command]
pub fn pty_open(app: AppHandle, state: State<'_, PtyState>, cwd: String, shell_choice: Option<String>, cols: u16, rows: u16) -> ApiResult<u64> {
    let git = app.state::<AppState>().git().ok();
    let choice = shell_choice.unwrap_or_else(|| app.state::<AppState>().settings.read().unwrap().profile().cli.shell.clone());
    let (program, args) = shell(&choice, git.as_ref().map(|g| g.exe()), &cwd)?;
    let pair = native_pty_system().openpty(PtySize { rows: rows.max(2), cols: cols.max(10), pixel_width: 0, pixel_height: 0 }).map_err(err)?;
    let mut cmd = CommandBuilder::new(&program);
    cmd.args(&args);
    cmd.cwd(&cwd);
    for (k, v) in berserker_core::host_env::fixes() {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        }
    }
    cmd.env("TERM", "xterm-256color");
    cmd.env("CHERE_INVOKING", "1");
    let child = pair.slave.spawn_command(cmd).map_err(err)?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().map_err(err)?;
    let writer = pair.master.take_writer().map_err(err)?;
    let id = state.next.fetch_add(1, Ordering::SeqCst) + 1;
    state.sessions.lock().unwrap().insert(id, Session { master: pair.master, input: spawn_writer(writer), child });

    std::thread::spawn(move || {
        let mut buf = [0u8; 16 * 1024];
        let mut carry: Vec<u8> = Vec::new();
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    carry.extend_from_slice(&buf[..n]);
                    let data = take_utf8(&mut carry);
                    if !data.is_empty() {
                        let _ = app.emit("pty-data", Chunk { id, data });
                    }
                }
            }
        }
        let ended = app.state::<PtyState>().sessions.lock().unwrap().remove(&id);
        if let Some(mut s) = ended {
            let _ = s.child.wait();
        }
        let _ = app.emit("pty-exit", serde_json::json!({ "id": id }));
    });
    Ok(id)
}

#[tauri::command]
pub fn pty_write(state: State<'_, PtyState>, id: u64, data: String) -> ApiResult<()> {
    let input = state.sessions.lock().unwrap().get(&id).map(|s| s.input.clone());
    let closed = || ApiError::msg("the terminal has closed");
    input.ok_or_else(closed)?.send(data.into_bytes()).map_err(|_| closed())
}

#[tauri::command]
pub fn pty_resize(state: State<'_, PtyState>, id: u64, cols: u16, rows: u16) -> ApiResult<()> {
    let sessions = state.sessions.lock().unwrap();
    if let Some(s) = sessions.get(&id) {
        s.master.resize(PtySize { rows: rows.max(2), cols: cols.max(10), pixel_width: 0, pixel_height: 0 }).map_err(err)?;
    }
    Ok(())
}

#[tauri::command]
pub fn pty_close(state: State<'_, PtyState>, id: u64) -> ApiResult<()> {
    let closing = state.sessions.lock().unwrap().remove(&id);
    if let Some(mut s) = closing {
        let _ = s.child.kill();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_split_across_reads_waits_for_the_rest() {
        let mut buf = "a€".as_bytes().to_vec();
        buf.truncate(2);
        assert_eq!(take_utf8(&mut buf), "a");
        assert_eq!(buf, vec![0xe2]);
        buf.extend_from_slice(&"€".as_bytes()[1..]);
        assert_eq!(take_utf8(&mut buf), "€");
        assert!(buf.is_empty());
        let mut bad = vec![b'x', 0xff, b'y'];
        assert_eq!(take_utf8(&mut bad), "x\u{fffd}y", "invalid bytes do not stall the stream");
    }

    /// Stands for a shell that reads no input: each write waits until the test lets it through.
    struct Stuck {
        gate: std::sync::mpsc::Receiver<()>,
        got: std::sync::Arc<Mutex<Vec<u8>>>,
    }

    impl Write for Stuck {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.gate.recv().map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
            self.got.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn input_to_a_shell_that_reads_nothing_does_not_block_the_sender() {
        let (open, gate) = channel();
        let got = std::sync::Arc::new(Mutex::new(Vec::new()));
        let input = spawn_writer(Box::new(Stuck { gate, got: got.clone() }));
        let started = std::time::Instant::now();
        for _ in 0..100 {
            input.send(vec![b'x'; 1024]).unwrap();
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "sending waits for no write");
        assert!(got.lock().unwrap().is_empty());
        for _ in 0..100 {
            open.send(()).unwrap();
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while got.lock().unwrap().len() < 100 * 1024 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(got.lock().unwrap().len(), 100 * 1024, "everything arrives, in order");
    }
}
