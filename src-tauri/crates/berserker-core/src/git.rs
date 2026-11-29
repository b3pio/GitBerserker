use crate::error::{Error, GitFailure, Result};
use serde::Serialize;
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Minimum version: `merge-tree --write-tree` (2.38) and `rev-parse --path-format` (2.31).
pub const MIN_VERSION: (u32, u32, u32) = (2, 38, 0);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitInfo {
    pub path: String,
    pub version: String,
    pub version_tuple: (u32, u32, u32),
    /// Where the executable came from: "settings", "PATH" or "PATH (scoop shim)".
    pub source: String,
    pub meets_minimum: bool,
}

/// Settings-driven additions to every command a `Git` builds, for options that must reach git without
/// touching a config file (signing, ssh, credential helper).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overrides {
    /// Sent as `-c key=value`, in order, so later entries win. The fixed output-shape keys in `Cmd::build`
    /// come after these and cannot be overridden.
    pub config: Vec<(String, String)>,
    pub env: Vec<(String, String)>,
}

#[derive(Debug)]
pub struct Git {
    exe: PathBuf,
    pub info: GitInfo,
    overrides: RwLock<Overrides>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandRecord {
    pub time: u64,
    pub cwd: String,
    pub args: String,
    pub ms: u64,
    pub code: i32,
    pub read_only: bool,
    pub error: Option<String>,
}

type OpSink = Box<dyn Fn(CommandRecord) + Send + Sync>;
static OP_SINK: RwLock<Option<OpSink>> = RwLock::new(None);

/// Every git invocation is reported here (the app shows it as the operation log). Local only.
pub fn set_op_sink(sink: impl Fn(CommandRecord) + Send + Sync + 'static) {
    if let Ok(mut s) = OP_SINK.write() {
        *s = Some(Box::new(sink));
    }
}

fn report(rec: CommandRecord) {
    if let Ok(s) = OP_SINK.read() {
        if let Some(f) = s.as_ref() {
            f(rec);
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

impl Git {
    /// Resolve the git executable: an explicit path wins, then PATH. Scoop shims are followed to the
    /// real binary because every shim launch costs an extra process.
    pub fn locate(explicit: Option<&Path>) -> Result<Git> {
        let (exe, source) = match explicit.filter(|p| !p.as_os_str().is_empty()) {
            Some(p) => {
                if !p.is_file() {
                    return Err(Error::msg(format!("git executable not found at {}", p.display())));
                }
                (p.to_path_buf(), "settings".to_string())
            }
            None => {
                let found = find_in_path(if cfg!(windows) { "git.exe" } else { "git" })
                    .ok_or_else(|| Error::msg("git was not found on PATH; install Git for Windows or set its path in Settings"))?;
                match resolve_scoop_shim(&found) {
                    Some(real) => (real, "PATH (scoop shim)".to_string()),
                    None => (found, "PATH".to_string()),
                }
            }
        };
        let mut git = Git {
            exe: exe.clone(),
            info: GitInfo {
                path: exe.display().to_string(),
                version: String::new(),
                version_tuple: (0, 0, 0),
                source,
                meets_minimum: false,
            },
            overrides: RwLock::new(Overrides::default()),
        };
        let cwd = std::env::temp_dir();
        let out = git.command(&cwd).arg("--version").read_only().run()?;
        let text = out.text();
        let version = text.trim().trim_start_matches("git version ").to_string();
        let tuple = parse_version(&version);
        git.info.version = version;
        git.info.version_tuple = tuple;
        git.info.meets_minimum = tuple >= MIN_VERSION;
        Ok(git)
    }

    pub fn exe(&self) -> &Path {
        &self.exe
    }

    /// Replaces what the settings add to every command built from now on.
    pub fn set_overrides(&self, o: Overrides) {
        if let Ok(mut cur) = self.overrides.write() {
            *cur = o;
        }
    }

    pub fn overrides(&self) -> Overrides {
        self.overrides.read().map(|o| o.clone()).unwrap_or_default()
    }

    pub fn command(&self, cwd: &Path) -> Cmd {
        let o = self.overrides();
        let mut cmd = Cmd::new(self.exe.clone(), cwd.to_path_buf());
        cmd.settings_config = o.config;
        cmd.env = o.env.into_iter().map(|(k, v)| (OsString::from(k), OsString::from(v))).collect();
        cmd
    }
}

pub fn parse_version(v: &str) -> (u32, u32, u32) {
    let mut it = v.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse::<u32>().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

fn resolve_scoop_shim(exe: &Path) -> Option<PathBuf> {
    let shim = exe.with_extension("shim");
    let text = std::fs::read_to_string(shim).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("path") {
            let value = rest.trim_start().strip_prefix('=')?.trim().trim_matches('"');
            let p = PathBuf::from(value);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

#[derive(Debug)]
pub struct Output {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
    /// First line of stdout without the trailing newline.
    pub fn line(&self) -> String {
        self.text().lines().next().unwrap_or("").trim_end().to_string()
    }
}

pub struct Cmd {
    exe: PathBuf,
    cwd: PathBuf,
    args: Vec<OsString>,
    /// From the settings (`Git::set_overrides`); not shown in the command log.
    settings_config: Vec<(String, String)>,
    /// Set with `config()` for this command only; shown in the command log.
    config: Vec<(String, String)>,
    env: Vec<(OsString, OsString)>,
    stdin: Option<Vec<u8>>,
    ok_codes: Vec<i32>,
    read_only: bool,
    log: bool,
    plain: bool,
}

impl Cmd {
    fn new(exe: PathBuf, cwd: PathBuf) -> Self {
        Cmd {
            exe,
            cwd,
            args: Vec::new(),
            settings_config: Vec::new(),
            config: Vec::new(),
            env: Vec::new(),
            stdin: None,
            ok_codes: vec![0],
            read_only: false,
            log: true,
            plain: false,
        }
    }

    pub fn arg(mut self, a: impl AsRef<OsStr>) -> Self {
        self.args.push(a.as_ref().to_os_string());
        self
    }

    pub fn args<I, S>(mut self, it: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.args.extend(it.into_iter().map(|s| s.as_ref().to_os_string()));
        self
    }

    pub fn env(mut self, k: impl AsRef<OsStr>, v: impl AsRef<OsStr>) -> Self {
        self.env.push((k.as_ref().to_os_string(), v.as_ref().to_os_string()));
        self
    }

    /// `-c key=value` for this command only; it follows, and so beats, anything the settings supplied.
    pub fn config(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.config.push((key.into(), value.into()));
        self
    }

    /// `-c key=value` pairs for this command that stay out of the command log, like the settings' own.
    pub fn unlogged_config(mut self, pairs: &[(String, String)]) -> Self {
        self.settings_config.extend_from_slice(pairs);
        self
    }

    /// Leaves out the fixed output-shape `-c` keys, for commands that report the configuration itself:
    /// with them in place every one of those keys would show up as a command-line override.
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }

    pub fn stdin(mut self, data: impl Into<Vec<u8>>) -> Self {
        self.stdin = Some(data.into());
        self
    }

    pub fn ok_codes(mut self, codes: &[i32]) -> Self {
        self.ok_codes = codes.to_vec();
        self
    }

    /// Read-only commands skip optional index locks so they never block the user's own git.
    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    pub fn quiet(mut self) -> Self {
        self.log = false;
        self
    }

    fn display_args(&self) -> Vec<String> {
        self.args.iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    /// What the command log shows: the per-command `-c` pairs, then the arguments.
    fn logged_args(&self) -> String {
        let mut parts: Vec<String> = self.config.iter().flat_map(|(k, v)| ["-c".to_string(), format!("{k}={v}")]).collect();
        parts.extend(self.display_args());
        parts.join(" ")
    }

    fn build(&self) -> Command {
        let mut c = Command::new(&self.exe);
        c.current_dir(&self.cwd);
        c.arg("--no-pager");
        for (k, v) in self.settings_config.iter().chain(&self.config) {
            c.arg("-c").arg(format!("{k}={v}"));
        }
        if !self.plain {
            // Machine-readable, non-interactive and independent of user config that changes output shape.
            // After the overrides above, so nothing can change them.
            c.args([
                "-c",
                "core.quotepath=false",
                "-c",
                "color.ui=false",
                "-c",
                "diff.noprefix=false",
                "-c",
                "diff.mnemonicPrefix=false",
                "-c",
                "diff.relative=false",
                "-c",
                "log.showSignature=false",
                "-c",
                "core.pager=cat",
            ]);
        }
        c.args(&self.args);
        c.env("GIT_TERMINAL_PROMPT", "0");
        // Repo paths here are full of [brackets]; glob pathspecs would silently match nothing.
        c.env("GIT_LITERAL_PATHSPECS", "1");
        c.env("GIT_EDITOR", "true");
        c.env("GIT_MERGE_AUTOEDIT", "no");
        c.env("GIT_PAGER", "cat");
        c.env("LC_ALL", "C");
        if self.read_only {
            c.env("GIT_OPTIONAL_LOCKS", "0");
        }
        crate::host_env::apply(&mut c);
        for (k, v) in &self.env {
            c.env(k, v);
        }
        c.stdin(if self.stdin.is_some() { Stdio::piped() } else { Stdio::null() });
        c.stdout(Stdio::piped());
        c.stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            c.creation_flags(CREATE_NO_WINDOW);
        }
        c
    }

    fn finish(&self, started: Instant, code: i32, stdout: Vec<u8>, stderr: Vec<u8>) -> Result<Output> {
        let ok = self.ok_codes.contains(&code);
        if self.log {
            report(CommandRecord {
                time: now_ms(),
                cwd: self.cwd.display().to_string(),
                args: self.logged_args(),
                ms: started.elapsed().as_millis() as u64,
                code,
                read_only: self.read_only,
                error: if ok { None } else { Some(String::from_utf8_lossy(&stderr).trim().to_string()) },
            });
        }
        if !ok {
            return Err(Error::Git(GitFailure {
                args: self.display_args(),
                code,
                stderr: String::from_utf8_lossy(&stderr).into_owned(),
                stdout: String::from_utf8_lossy(&stdout[..stdout.len().min(4096)]).into_owned(),
            }));
        }
        Ok(Output { code, stdout, stderr })
    }

    pub fn run(self) -> Result<Output> {
        let started = Instant::now();
        let mut child = self.build().spawn().map_err(|e| Error::msg(format!("could not start git ({}): {e}", self.exe.display())))?;
        let writer = spawn_stdin_writer(&mut child, self.stdin.clone());
        let out = child.wait_with_output()?;
        if let Some(w) = writer {
            let _ = w.join();
        }
        let code = out.status.code().unwrap_or(-1);
        self.finish(started, code, out.stdout, out.stderr)
    }

    /// Runs with stderr delivered line by line (progress output uses `\r`, so both separators split).
    pub fn run_streaming(self, cancel: &CancelToken, mut on_line: impl FnMut(&str)) -> Result<Output> {
        let started = Instant::now();
        let mut child = self.build().spawn().map_err(|e| Error::msg(format!("could not start git ({}): {e}", self.exe.display())))?;
        let writer = spawn_stdin_writer(&mut child, self.stdin.clone());
        let mut stdout_pipe = child.stdout.take().expect("stdout piped");
        let mut stderr_pipe = child.stderr.take().expect("stderr piped");
        let out_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout_pipe.read_to_end(&mut buf);
            buf
        });
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let err_thread = std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            loop {
                match stderr_pipe.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx.send(chunk[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        let mut stderr_all = Vec::new();
        let mut pending = Vec::new();
        let mut cancelled = false;
        let status = loop {
            while let Ok(bytes) = rx.recv_timeout(Duration::from_millis(40)) {
                stderr_all.extend_from_slice(&bytes);
                pending.extend_from_slice(&bytes);
                while let Some(pos) = pending.iter().position(|b| *b == b'\n' || *b == b'\r') {
                    let line: Vec<u8> = pending.drain(..=pos).collect();
                    let s = String::from_utf8_lossy(&line[..line.len() - 1]).trim().to_string();
                    if !s.is_empty() {
                        on_line(&s);
                    }
                }
            }
            if cancel.is_cancelled() && !cancelled {
                cancelled = true;
                let _ = child.kill();
            }
            if let Some(st) = child.try_wait()? {
                break st;
            }
        };
        let _ = err_thread.join();
        while let Ok(bytes) = rx.try_recv() {
            stderr_all.extend_from_slice(&bytes);
            pending.extend_from_slice(&bytes);
        }
        let rest = String::from_utf8_lossy(&pending).trim().to_string();
        if !rest.is_empty() {
            on_line(&rest);
        }
        let stdout = out_thread.join().unwrap_or_default();
        if let Some(w) = writer {
            let _ = w.join();
        }
        if cancelled {
            return Err(Error::Cancelled);
        }
        self.finish(started, status.code().unwrap_or(-1), stdout, stderr_all)
    }
}

fn spawn_stdin_writer(child: &mut Child, data: Option<Vec<u8>>) -> Option<std::thread::JoinHandle<()>> {
    let data = data?;
    let mut stdin = child.stdin.take()?;
    Some(std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_parse() {
        assert_eq!(parse_version("2.48.1.windows.1"), (2, 48, 1));
        assert_eq!(parse_version("2.54.0"), (2, 54, 0));
        assert!(parse_version("2.38.0") >= MIN_VERSION);
        assert!(parse_version("2.37.9") < MIN_VERSION);
    }
}
