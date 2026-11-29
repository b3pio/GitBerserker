//! The agent buttons, answered by a coding agent the user already has. GitBerserker has no AI service of
//! its own. A CLI agent (Claude Code, Codex CLI, OpenCode, Copilot CLI) runs once per press with the user's
//! own login, in an empty folder, with its tools switched off as far as the CLI allows and, unless the user
//! chose otherwise, without their instruction files, hooks, MCP servers or config, so nothing in a
//! repository can make it do more than answer. Ollama is asked over HTTP at the address in the settings:
//! this computer, unless the user typed another address.

use crate::commands::{blocking, st, OpStarted};
use crate::settings::{AgentCli, AgentSettings};
use crate::state::{ApiError, ApiResult};
use berserker_core::{CancelToken, Repo};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const MAX_DIFF: usize = 80_000;
const TIMEOUT: Duration = Duration::from_secs(300);
const TEST_TIMEOUT: Duration = Duration::from_secs(120);
const VERSION_TIMEOUT: Duration = Duration::from_secs(20);
/// Ollama's own default address; any other comes from the settings.
pub const OLLAMA_DEFAULT: &str = "http://127.0.0.1:11434";
/// Windows refuses longer command lines; a longer prompt goes through stdin instead.
const MAX_ARGV_PROMPT: usize = 30_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Claude,
    Codex,
    OpenCode,
    Copilot,
    Ollama,
}

impl Provider {
    pub fn from_id(id: &str) -> Provider {
        match id {
            "codex" => Provider::Codex,
            "opencode" => Provider::OpenCode,
            "copilot" => Provider::Copilot,
            "ollama" => Provider::Ollama,
            _ => Provider::Claude,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude Code",
            Provider::Codex => "Codex CLI",
            Provider::OpenCode => "OpenCode",
            Provider::Copilot => "Copilot CLI",
            Provider::Ollama => "Ollama",
        }
    }

    /// The executable's name; Ollama has none, it is asked over HTTP.
    fn program(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Codex => "codex",
            Provider::OpenCode => "opencode",
            Provider::Copilot => "copilot",
            Provider::Ollama => "",
        }
    }

    fn cli(self, s: &AgentSettings) -> &AgentCli {
        match self {
            Provider::Codex => &s.codex,
            Provider::OpenCode => &s.opencode,
            Provider::Copilot => &s.copilot,
            Provider::Claude | Provider::Ollama => &s.claude,
        }
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)
}

/// The CLI the settings name, else the one on PATH, else the usual install places. On Windows an npm
/// install leaves `.cmd` and `.ps1` shims, so those count too.
pub fn find(program: &str, configured: &str) -> Option<PathBuf> {
    if !configured.trim().is_empty() {
        let p = berserker_core::signing::expand_home(configured);
        return p.is_file().then_some(p);
    }
    let names: Vec<String> = if cfg!(windows) { ["exe", "cmd", "ps1"].iter().map(|x| format!("{program}.{x}")).collect() } else { vec![program.to_string()] };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(h) = home() {
        dirs.extend([h.join(".local").join("bin"), h.join(format!(".{program}")).join("local"), h.join(format!(".{program}")).join("bin"), h.join(".npm-global").join("bin")]);
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(appdata).join("npm"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join("Microsoft").join("WinGet").join("Links"));
    }
    if !cfg!(windows) {
        dirs.extend([PathBuf::from("/usr/local/bin"), PathBuf::from("/opt/homebrew/bin")]);
    }
    dirs.iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
}

fn extension(exe: &Path) -> String {
    exe.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// A `.cmd` or `.ps1` shim goes through a shell whose command line cannot carry a long multi-line prompt.
fn is_shim(exe: &Path) -> bool {
    cfg!(windows) && ["cmd", "bat", "ps1"].contains(&extension(exe).as_str())
}

fn launcher(exe: &Path) -> Command {
    if extension(exe) == "ps1" {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(exe);
        c
    } else {
        Command::new(exe)
    }
}

fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    berserker_core::host_env::apply(cmd)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub provider: String,
    /// The executable, or Ollama's address.
    pub path: String,
    pub version: String,
}

fn not_found(p: Provider) -> ApiError {
    ApiError::msg(format!("{} was not found. Install it, or give its path under Preferences, Agent Integrations.", p.name()))
}

fn settings(app: &AppHandle) -> AgentSettings {
    st(app).settings.read().unwrap().agent.clone()
}

/// Which agent the buttons use and its version. A CLI only runs `--version`; Ollama is asked for its version.
#[tauri::command]
pub async fn agent_info(app: AppHandle) -> ApiResult<AgentInfo> {
    let s = settings(&app);
    blocking(move || {
        let p = Provider::from_id(&s.provider);
        if p == Provider::Ollama {
            let base = ollama_base(&s.ollama.address)?;
            let body = ollama_get(&base, "/api/version")?;
            let version = body.get("version").and_then(Value::as_str).map(|v| format!("Ollama {v}")).unwrap_or_default();
            return Ok(AgentInfo { provider: p.name().into(), path: base, version });
        }
        let exe = find(p.program(), &p.cli(&s).path).ok_or_else(|| not_found(p))?;
        let mut cmd = launcher(&exe);
        cmd.arg("--version");
        let out = run_process(cmd, String::new(), &CancelToken::new(), VERSION_TIMEOUT, p, &exe)?;
        let version = strip_ansi(&out.stdout).lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string();
        Ok(AgentInfo { provider: p.name().into(), path: exe.display().to_string(), version })
    })
    .await
}

/// The models the Ollama at the configured address has pulled.
#[tauri::command]
pub async fn agent_models(app: AppHandle) -> ApiResult<Vec<String>> {
    let s = settings(&app);
    blocking(move || ollama_models(&ollama_base(&s.ollama.address)?)).await
}

/// Asks the chosen agent for one word, to show that it answers.
#[tauri::command]
pub async fn agent_test(app: AppHandle) -> ApiResult<String> {
    let s = settings(&app);
    let work = st(&app).config_dir.join("agent-work");
    blocking(move || ask(&s, &work, "You check that a connection works. Follow the instruction exactly.", "Reply with the single word: ready".into(), &CancelToken::new(), TEST_TIMEOUT)).await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Task {
    CommitMessage,
    Review,
    ExplainCommit { sha: String },
    /// Revisions: the branch being proposed and the one it goes into.
    PullRequest { head: String, base: String },
    ExplainConflict { path: String },
}

impl Task {
    fn label(&self) -> &'static str {
        match self {
            Task::CommitMessage => "Agent: writing a commit message",
            Task::Review => "Agent: reviewing the changes",
            Task::ExplainCommit { .. } => "Agent: explaining the commit",
            Task::PullRequest { .. } => "Agent: writing the pull request",
            Task::ExplainConflict { .. } => "Agent: explaining the conflict",
        }
    }

    fn system(&self) -> &'static str {
        match self {
            Task::CommitMessage => "You write git commit messages. Reply with the message only, with no preamble and no code fences: a summary line in the imperative mood of at most 72 characters, then, when the change is not obvious, a blank line and a short body wrapped at 72 characters that says what changed and why. Follow the style of the repository's recent commit subjects.",
            Task::Review => "You review a change before it is committed. List real problems only (bugs, mistakes, missing pieces, risky edits), most serious first, each with its file and line. If nothing is wrong, say so in one line. No praise and no preamble.",
            Task::ExplainCommit { .. } => "You explain a git commit to the developer who owns the repository. Be concise and concrete: what changed, the likely reason, and anything risky. Plain text with short paragraphs or lists, no preamble.",
            Task::PullRequest { .. } => "You write pull request descriptions. Reply with the title on the first line (at most 72 characters), a blank line, then a Markdown description: what changes and why, and how to check it. No preamble and no code fences around the whole answer.",
            Task::ExplainConflict { .. } => "You help resolve a git merge conflict. For each conflict, say what each side changed and suggest a resolution, showing the resolved text. Be concise; no preamble.",
        }
    }
}

fn git(repo: &Repo, args: &[&str]) -> String {
    repo.cmd().args(args).read_only().quiet().run().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

fn clip(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[{} more characters left out]\n", &text[..end], text.len() - end)
}

const DIFF: [&str; 4] = ["--no-color", "--no-ext-diff", "--no-textconv", "-U3"];

/// What the agent is shown for a task, gathered with git.
fn input(repo: &Repo, task: &Task) -> ApiResult<String> {
    let branch = git(repo, &["branch", "--show-current"]).trim().to_string();
    Ok(match task {
        Task::CommitMessage | Task::Review => {
            let staged = git(repo, &[&["diff", "--cached"][..], &DIFF].concat());
            let (which, diff) = if staged.trim().is_empty() { ("all uncommitted changes (nothing is staged)", git(repo, &[&["diff"][..], &DIFF].concat())) } else { ("the staged changes", staged) };
            let untracked = git(repo, &["ls-files", "--others", "--exclude-standard"]);
            if diff.trim().is_empty() && untracked.trim().is_empty() {
                return Err(ApiError::msg("there are no changes to show the agent"));
            }
            let recent = git(repo, &["log", "-15", "--format=%s"]);
            format!(
                "Branch: {branch}\n\nRecent commit subjects:\n{recent}\nThe change ({which}):\n{}\nNew files not yet added:\n{}",
                clip(&diff, MAX_DIFF),
                clip(&untracked, 4_000)
            )
        }
        Task::ExplainCommit { sha } => {
            let head = git(repo, &["show", "--no-patch", "--format=fuller", "--end-of-options", sha]);
            if head.trim().is_empty() {
                return Err(ApiError::msg("that commit is not in this repository"));
            }
            let patch = git(repo, &[&["show", "--format=", "--stat", "-p"][..], &DIFF, &["--end-of-options", sha]].concat());
            format!("{head}\n{}", clip(&patch, MAX_DIFF))
        }
        Task::PullRequest { head, base } => {
            let range = format!("{base}..{head}");
            let log = git(repo, &["log", "--no-merges", "-50", "--format=- %s%n%b", "--end-of-options", &range]);
            if log.trim().is_empty() {
                return Err(ApiError::msg(format!("{head} has no commits that {base} lacks")));
            }
            let three = format!("{base}...{head}");
            let stat = git(repo, &["diff", "--stat", "--end-of-options", &three]);
            let diff = git(repo, &[&["diff"][..], &DIFF, &["--end-of-options", &three]].concat());
            format!("Pull request from {head} into {base}.\n\nCommits:\n{log}\nFiles:\n{stat}\nChanges:\n{}", clip(&diff, MAX_DIFF))
        }
        Task::ExplainConflict { path } => {
            let file = berserker_core::files::inside(repo, path)?;
            let text = std::fs::read(&file).map(|b| String::from_utf8_lossy(&b).into_owned()).map_err(|e| ApiError::msg(format!("{path}: {e}")))?;
            let state = git(repo, &["status", "--short", "--branch"]);
            format!("Conflicted file {path}, with git's conflict markers:\n{}\nRepository status:\n{}", clip(&text, MAX_DIFF), clip(&state, 4_000))
        }
    })
}

// ---------------------------------------------------------------- command lines

/// One run of a CLI agent: its arguments, what goes to its stdin, extra environment, and the file it
/// writes its final message to, when it has one.
#[derive(Debug, Default, PartialEq)]
struct Invocation {
    args: Vec<String>,
    stdin: String,
    env: Vec<(String, String)>,
    last_message: Option<PathBuf>,
}

/// OpenCode merges this over the user's own config, so their providers and keys still load. Every tool
/// is named as well as `*`, because a user's own rule for one tool would otherwise outrank the wildcard.
const OPENCODE_TOOLS: [&str; 24] = [
    "*", "read", "edit", "write", "patch", "glob", "grep", "list", "bash", "shell", "execute", "task", "subagent", "skill", "question", "webfetch", "websearch", "codesearch", "lsp",
    "todowrite", "todoread", "external_directory", "generate_image", "doom_loop",
];

fn opencode_locked() -> String {
    let deny: serde_json::Map<String, Value> = OPENCODE_TOOLS.iter().map(|t| (t.to_string(), json!("deny"))).collect();
    let agent = json!({ "permission": deny });
    json!({ "permission": deny, "agent": { "build": agent, "plan": agent }, "share": "disabled", "autoupdate": false }).to_string()
}

/// Codex features that give the model a tool; `-c` ignores a name a Codex version does not know.
const CODEX_OFF: [&str; 12] = ["unified_exec", "code_mode", "code_mode_host", "code_mode_only", "view_image", "apps", "plugins", "multi_agent", "multi_agent_v2", "browser_use", "computer_use", "image_generation"];

fn whole(system: &str, material: &str) -> String {
    format!("{system}\n\n{material}")
}

/// `argv_prompt`: whether the program can take the whole prompt as an argument (a real executable, not a shim).
fn invocation(p: Provider, c: &AgentCli, user_settings: bool, argv_prompt: bool, system: &str, material: &str, work: &Path) -> Invocation {
    let mut args: Vec<String> = Vec::new();
    let mut push = |items: &[&str]| args.extend(items.iter().map(|s| s.to_string()));
    let model = c.model.trim();
    let effort = c.effort.trim();
    let mut inv = Invocation::default();
    match p {
        Provider::Claude | Provider::Ollama => {
            // `--tools=` rather than `--tools ""`: Windows PowerShell drops an empty argument on its way
            // through a .ps1 shim, and --tools would then swallow the system prompt as tool names.
            push(&["-p", "--output-format", "json", "--no-session-persistence", "--tools=", "--system-prompt", system]);
            if !user_settings {
                push(&["--safe-mode"]);
            }
            if !model.is_empty() {
                push(&["--model", model]);
            }
            if !effort.is_empty() {
                push(&["--effort", effort]);
            }
            inv.stdin = material.to_string();
        }
        Provider::Codex => {
            let out = work.join(format!("last-message-{}.txt", berserker_core::undo::new_id()));
            push(&["exec", "--sandbox", "read-only", "--skip-git-repo-check", "--ephemeral", "--color", "never", "--output-last-message", &out.to_string_lossy()]);
            // The read-only sandbox still lets a command read any file, so no command runs at all.
            // `--disable` refuses an unknown name, so the run fails rather than keep the shell.
            push(&["--disable", "shell_tool", "-c", "web_search=disabled"]);
            for f in CODEX_OFF {
                push(&["-c", &format!("features.{f}=false")]);
            }
            if !user_settings {
                push(&["--ignore-user-config"]);
            }
            if !model.is_empty() {
                push(&["--model", model]);
            }
            if !effort.is_empty() {
                push(&["-c", &format!("model_reasoning_effort={effort}")]);
            }
            push(&["-"]);
            inv.stdin = whole(system, material);
            inv.last_message = Some(out);
        }
        Provider::OpenCode => {
            // The lock covers the build agent; a user's default_agent of their own could allow tools.
            push(&["run", "--format", "json", "--agent", "build"]);
            if !model.is_empty() {
                push(&["--model", model]);
            }
            // The instructions go as the message; OpenCode appends what it reads from stdin.
            push(&[system]);
            inv.stdin = material.to_string();
            inv.env.push(("OPENCODE_CONFIG_CONTENT".into(), opencode_locked()));
        }
        Provider::Copilot => {
            push(&["-s", "--no-color", "--no-auto-update", "--no-ask-user", "--deny-tool=shell", "--deny-tool=write", "--deny-tool=read", "--deny-tool=url", "--deny-tool=memory"]);
            if !user_settings {
                push(&["--no-custom-instructions", "--disable-builtin-mcps"]);
            }
            if !model.is_empty() {
                push(&["--model", model]);
            }
            let prompt = whole(system, material);
            if argv_prompt && prompt.len() <= MAX_ARGV_PROMPT {
                push(&["-p", &prompt]);
            } else {
                inv.stdin = prompt;
            }
        }
    }
    inv.args = args;
    inv
}

// ---------------------------------------------------------------- answers

fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        if chars.peek() == Some(&'[') {
            chars.next();
            for n in chars.by_ref() {
                if ('@'..='~').contains(&n) {
                    break;
                }
            }
        } else {
            chars.next();
        }
    }
    out
}

/// Text out of `claude -p --output-format json`; plain text is taken as it is.
fn claude_answer(stdout: &str) -> ApiResult<String> {
    let trimmed = stdout.trim();
    match serde_json::from_str::<Value>(trimmed) {
        Ok(v) if v.get("result").is_some() || v.get("is_error").is_some() => {
            let text = v.get("result").and_then(Value::as_str).unwrap_or("").trim().to_string();
            let subtype = v.get("subtype").and_then(Value::as_str).unwrap_or("success");
            if v.get("is_error").and_then(Value::as_bool).unwrap_or(false) || subtype != "success" {
                return Err(ApiError::msg(format!("Claude Code: {}", if text.is_empty() { subtype.to_string() } else { text })));
            }
            Ok(text)
        }
        _ => Ok(trimmed.to_string()),
    }
}

/// `opencode run --format json` prints one event per line. The answer is the text after the last step
/// started; an `error` event is the error.
fn opencode_answer(stdout: &str) -> ApiResult<String> {
    let mut texts: Vec<String> = Vec::new();
    let mut events = 0;
    for line in stdout.lines().map(str::trim).filter(|l| l.starts_with('{')) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        events += 1;
        match v.get("type").and_then(Value::as_str).unwrap_or("") {
            "step_start" => texts.clear(),
            "text" => {
                if let Some(t) = v.pointer("/part/text").and_then(Value::as_str) {
                    texts.push(t.to_string());
                }
            }
            "error" => {
                let detail = ["/error/data/message", "/error/message", "/error/name", "/message"].iter().find_map(|p| v.pointer(p).and_then(Value::as_str)).unwrap_or("the run failed");
                return Err(ApiError::msg(format!("OpenCode: {detail}")));
            }
            _ => {}
        }
    }
    if events == 0 {
        return Ok(strip_ansi(stdout).trim().to_string());
    }
    Ok(texts.join("\n").trim().to_string())
}

/// Copilot CLI with `-s` prints only the answer; without it, a usage summary follows, which is cut off.
fn copilot_answer(stdout: &str) -> String {
    let clean = strip_ansi(stdout);
    let footer = ["Total usage est", "Usage by model", "Total duration", "Total session time", "Total code changes"];
    let lines: Vec<&str> = clean.lines().collect();
    let end = lines.iter().position(|l| footer.iter().any(|f| l.trim_start().starts_with(f))).unwrap_or(lines.len());
    lines[..end].join("\n").trim().to_string()
}

fn answer(p: Provider, stdout: &str, last_message: Option<&str>) -> ApiResult<String> {
    let text = match p {
        Provider::Claude | Provider::Ollama => claude_answer(stdout)?,
        Provider::Codex => last_message.map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).unwrap_or_else(|| strip_ansi(stdout).trim().to_string()),
        Provider::OpenCode => opencode_answer(stdout)?,
        Provider::Copilot => copilot_answer(stdout),
    };
    if text.is_empty() {
        return Err(ApiError::msg(format!("{} gave no answer", p.name())));
    }
    Ok(text)
}

/// Code fences around a whole answer are dropped; inside text is left alone.
fn unfence(text: &str) -> String {
    let t = text.trim();
    match t.strip_prefix("```").and_then(|rest| rest.strip_suffix("```")) {
        Some(inner) => inner.split_once('\n').map(|(_, body)| body).unwrap_or(inner).trim().to_string(),
        None => t.to_string(),
    }
}

/// Reasoning models served by Ollama can start with their thinking; only the answer is kept.
fn without_thinking(text: &str) -> String {
    let t = text.trim_start();
    match t.strip_prefix("<think>").and_then(|rest| rest.split_once("</think>")) {
        Some((_, after)) => after.trim().to_string(),
        None => text.trim().to_string(),
    }
}

// ---------------------------------------------------------------- running

/// An npm install runs the CLI through a `.cmd` shim, so its node process is a grandchild.
fn kill_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        let _ = hidden(Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).stdout(Stdio::null()).stderr(Stdio::null())).status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

struct Finished {
    status: ExitStatus,
    stdout: String,
    stderr: String,
}

fn stopped_or_late(cancel: &CancelToken, p: Provider, limit: Duration) -> ApiError {
    ApiError::msg(if cancel.is_cancelled() { "stopped".to_string() } else { format!("{} took longer than {} minutes and was stopped", p.name(), limit.as_secs().div_ceil(60)) })
}

fn run_process(mut cmd: Command, stdin: String, cancel: &CancelToken, limit: Duration, p: Provider, exe: &Path) -> ApiResult<Finished> {
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = hidden(&mut cmd).spawn().map_err(|e| ApiError::msg(format!("could not start {} ({}): {e}", p.name(), exe.display())))?;
    let mut input = child.stdin.take().expect("piped stdin");
    std::thread::spawn(move || {
        let _ = input.write_all(stdin.as_bytes());
    });
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let out = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    let err = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let started = Instant::now();
    let status = loop {
        if cancel.is_cancelled() || started.elapsed() > limit {
            kill_tree(&mut child);
            return Err(stopped_or_late(cancel, p, limit));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(ApiError::msg(e.to_string())),
        }
    };
    Ok(Finished { status, stdout: out.join().unwrap_or_default(), stderr: err.join().unwrap_or_default() })
}

fn run_cli(p: Provider, s: &AgentSettings, work: &Path, system: &str, material: &str, cancel: &CancelToken, limit: Duration) -> ApiResult<String> {
    let exe = find(p.program(), &p.cli(s).path).ok_or_else(|| not_found(p))?;
    std::fs::create_dir_all(work).map_err(|e| ApiError::msg(format!("{}: {e}", work.display())))?;
    let inv = invocation(p, p.cli(s), s.user_settings, !is_shim(&exe), system, material, work);
    let mut cmd = launcher(&exe);
    cmd.args(&inv.args).current_dir(work);
    for (k, v) in &inv.env {
        cmd.env(k, v);
    }
    let result = run_process(cmd, inv.stdin, cancel, limit, p, &exe);
    let last = inv.last_message.as_ref().and_then(|f| {
        let text = std::fs::read_to_string(f).ok();
        let _ = std::fs::remove_file(f);
        text
    });
    let done = result?;
    match answer(p, &done.stdout, last.as_deref()) {
        Ok(text) => Ok(text),
        Err(_) if !done.status.success() => {
            let clean = strip_ansi(&done.stderr);
            let lines: Vec<&str> = clean.lines().filter(|l| !l.trim().is_empty()).collect();
            let tail = lines[lines.len().saturating_sub(6)..].join("\n");
            Err(ApiError::msg(if tail.trim().is_empty() { format!("{} ended with {}", p.name(), done.status) } else { format!("{}: {}", p.name(), tail.trim()) }))
        }
        Err(e) => Err(e),
    }
}

// ---------------------------------------------------------------- Ollama

/// The address in the settings, or Ollama's default on this computer. A bare `host:port` means http.
fn ollama_base(address: &str) -> ApiResult<String> {
    let a = address.trim().trim_end_matches('/');
    if a.is_empty() {
        return Ok(OLLAMA_DEFAULT.to_string());
    }
    let (scheme, rest) = a.split_once("://").unwrap_or(("http", a));
    let scheme = scheme.to_ascii_lowercase();
    let host = rest.split('/').next().unwrap_or("");
    if !["http", "https"].contains(&scheme.as_str()) || host.is_empty() || host.ends_with(':') || rest.contains(char::is_whitespace) {
        return Err(ApiError::msg(format!("Ollama: {a} is not an http address")));
    }
    Ok(format!("{scheme}://{rest}"))
}

/// No proxy and no redirects: the request goes to the address the user chose and nowhere else.
fn ollama_http(limit: Duration) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(limit)).http_status_as_error(false).max_redirects(0).proxy(None).build().into()
}

fn ollama_reply(base: &str, resp: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> ApiResult<Value> {
    let mut resp = resp.map_err(|e| ApiError::msg(format!("Ollama at {base}: {e}")))?;
    let status = resp.status().as_u16();
    let body: Value = resp.body_mut().read_json().unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        let detail = body.get("error").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("HTTP {status}"));
        return Err(ApiError::msg(format!("Ollama: {detail}")));
    }
    Ok(body)
}

fn ollama_get(base: &str, path: &str) -> ApiResult<Value> {
    ollama_reply(base, ollama_http(VERSION_TIMEOUT).get(&format!("{base}{path}")).call())
}

fn ollama_models(base: &str) -> ApiResult<Vec<String>> {
    Ok(model_names(&ollama_get(base, "/api/tags")?))
}

fn model_names(tags: &Value) -> Vec<String> {
    tags.get("models").and_then(Value::as_array).map(|m| m.iter().filter_map(|x| x.get("name").and_then(Value::as_str).map(str::to_string)).collect()).unwrap_or_default()
}

/// Ollama's own default context is a few thousand tokens and it cuts a longer prompt without saying so;
/// this asks for room for the whole prompt (about three characters a token) and the answer. Ollama reloads
/// the model whenever num_ctx differs from the loaded one, so a prompt that fits the usual default sends none
/// (keeping the user's own setting) and a longer one asks for a power of two, which the next requests share.
fn ollama_context(system: &str, material: &str) -> Option<u64> {
    let needed = (system.len() + material.len()) as u64 / 3 + 2_048;
    (needed > OLLAMA_USUAL_CONTEXT).then(|| needed.next_power_of_two())
}

const OLLAMA_USUAL_CONTEXT: u64 = 4_096;

fn ollama_request(model: &str, system: &str, material: &str) -> Value {
    let mut request = json!({
        "model": model,
        "stream": false,
        "messages": [{ "role": "system", "content": system }, { "role": "user", "content": material }],
    });
    if let Some(ctx) = ollama_context(system, material) {
        request["options"] = json!({ "num_ctx": ctx });
    }
    request
}

fn ollama_answer(body: &Value) -> ApiResult<String> {
    let text = without_thinking(body.pointer("/message/content").and_then(Value::as_str).unwrap_or(""));
    if text.is_empty() {
        return Err(ApiError::msg("Ollama gave no answer"));
    }
    Ok(text)
}

fn run_ollama(s: &AgentSettings, system: &str, material: &str, cancel: &CancelToken, limit: Duration) -> ApiResult<String> {
    let base = ollama_base(&s.ollama.address)?;
    let model = match s.ollama.model.trim() {
        "" => ollama_models(&base)?.into_iter().next().ok_or_else(|| ApiError::msg("Ollama has no models yet; pull one first (ollama pull <name>)"))?,
        m => m.to_string(),
    };
    let request = ollama_request(&model, system, material);
    let (tx, rx) = std::sync::mpsc::channel();
    let url = format!("{base}/api/chat");
    std::thread::spawn(move || {
        let _ = tx.send(ollama_reply(&base, ollama_http(limit).post(&url).send_json(&request)));
    });
    let started = Instant::now();
    loop {
        if cancel.is_cancelled() || started.elapsed() > limit {
            return Err(stopped_or_late(cancel, Provider::Ollama, limit));
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(body) => return ollama_answer(&body?),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => return Err(ApiError::msg("Ollama: the request ended without an answer")),
        }
    }
}

fn ask(s: &AgentSettings, work: &Path, system: &str, material: String, cancel: &CancelToken, limit: Duration) -> ApiResult<String> {
    match Provider::from_id(&s.provider) {
        Provider::Ollama => run_ollama(s, system, &material, cancel, limit),
        p => run_cli(p, s, work, system, &material, cancel, limit),
    }
}

/// The window's own id for each question still running, so one Stop ends that question only.
static REQUESTS: Mutex<Option<HashMap<String, CancelToken>>> = Mutex::new(None);

fn requests<T>(f: impl FnOnce(&mut HashMap<String, CancelToken>) -> T) -> T {
    f(REQUESTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// Ends the question the window asked with `request`; the status bar's cancel still goes through cancel_op.
#[tauri::command]
pub fn agent_stop(request: String) {
    if let Some(c) = requests(|m| m.get(&request).cloned()) {
        c.cancel();
    }
}

/// Asks the chosen agent about the repository. One answer, as text; agent_stop with the same `request`,
/// or cancel_op, ends it.
#[tauri::command]
pub async fn agent_ask(app: AppHandle, repo: String, task: Task, request: Option<String>) -> ApiResult<String> {
    let state = st(&app);
    let r = state.repo(&repo)?;
    let s = state.settings.read().unwrap().agent.clone();
    if !s.enabled {
        return Err(ApiError::msg("The agent buttons are turned off under Preferences, Agent Integrations"));
    }
    let work = state.config_dir.join("agent-work");
    let id = state.next_op.fetch_add(1, Ordering::SeqCst) + 1;
    let cancel = CancelToken::new();
    state.ops.lock().unwrap().insert(id, cancel.clone());
    if let Some(req) = &request {
        requests(|m| m.insert(req.clone(), cancel.clone()));
    }
    let _ = app.emit("op-started", OpStarted { op: id, repo: repo.clone(), label: task.label().into() });
    let result = blocking(move || {
        let prompt = input(&r, &task)?;
        let text = ask(&s, &work, task.system(), prompt, &cancel, TIMEOUT)?;
        Ok(match task {
            Task::CommitMessage | Task::PullRequest { .. } => unfence(&text),
            _ => text,
        })
    })
    .await;
    st(&app).ops.lock().unwrap().remove(&id);
    if let Some(req) = &request {
        requests(|m| m.remove(req));
    }
    let _ = app.emit("op-finished", serde_json::json!({ "op": id, "repo": "", "ok": result.is_ok() }));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(model: &str, effort: &str) -> AgentCli {
        AgentCli { path: String::new(), model: model.into(), effort: effort.into() }
    }

    fn work() -> PathBuf {
        PathBuf::from("work")
    }

    #[test]
    fn claude_code_runs_without_tools_and_reads_the_material_on_stdin() {
        let inv = invocation(Provider::Claude, &cli("", ""), false, true, "Be brief.", "the diff", &work());
        assert_eq!(inv.args, ["-p", "--output-format", "json", "--no-session-persistence", "--tools=", "--system-prompt", "Be brief.", "--safe-mode"]);
        assert!(inv.args.iter().all(|a| !a.is_empty()), "a .ps1 shim drops empty arguments");
        assert_eq!(inv.stdin, "the diff");
        assert!(inv.env.is_empty() && inv.last_message.is_none());
        let own = invocation(Provider::Claude, &cli("opus", "low"), true, true, "S", "M", &work());
        assert!(!own.args.contains(&"--safe-mode".to_string()));
        assert!(own.args.ends_with(&["--model".into(), "opus".into(), "--effort".into(), "low".into()]));
    }

    #[test]
    fn codex_runs_read_only_and_writes_its_last_message_to_a_file() {
        let inv = invocation(Provider::Codex, &cli("gpt-5-codex", "high"), false, true, "Be brief.", "the diff", &work());
        let out = inv.last_message.clone().expect("a last-message file");
        assert!(out.starts_with("work"));
        let out = out.to_string_lossy().into_owned();
        let head = ["exec", "--sandbox", "read-only", "--skip-git-repo-check", "--ephemeral", "--color", "never", "--output-last-message", &out, "--disable", "shell_tool", "-c", "web_search=disabled"];
        assert_eq!(inv.args[..head.len()], head);
        let tail = ["--ignore-user-config", "--model", "gpt-5-codex", "-c", "model_reasoning_effort=high", "-"];
        assert!(inv.args.ends_with(&tail.map(String::from)));
        assert_eq!(inv.args.len(), head.len() + CODEX_OFF.len() * 2 + tail.len());
        assert_eq!(inv.stdin, "Be brief.\n\nthe diff");
        let own = invocation(Provider::Codex, &cli("", ""), true, true, "S", "M", &work());
        assert!(!own.args.contains(&"--ignore-user-config".to_string()) && !own.args.contains(&"--model".to_string()));
        assert_eq!(own.args.last().map(String::as_str), Some("-"), "the prompt comes from stdin");
    }

    #[test]
    fn codex_can_run_no_command_even_with_the_users_own_settings() {
        for user_settings in [false, true] {
            let inv = invocation(Provider::Codex, &cli("", ""), user_settings, true, "S", "M", &work());
            assert!(inv.args.windows(2).any(|w| w == ["--disable", "shell_tool"]));
            for f in ["unified_exec", "code_mode", "view_image", "computer_use"] {
                assert!(inv.args.windows(2).any(|w| w[0] == "-c" && w[1] == format!("features.{f}=false")), "{f}");
            }
            assert!(inv.args.windows(2).any(|w| w == ["--sandbox", "read-only"]));
        }
    }

    #[test]
    fn opencode_gets_the_instructions_as_its_message_and_no_tools() {
        let inv = invocation(Provider::OpenCode, &cli("ollama/qwen3:8b", ""), false, true, "Be brief.", "the diff", &work());
        assert_eq!(inv.args, ["run", "--format", "json", "--agent", "build", "--model", "ollama/qwen3:8b", "Be brief."]);
        assert_eq!(inv.stdin, "the diff");
        assert_eq!(inv.env, [("OPENCODE_CONFIG_CONTENT".to_string(), opencode_locked())]);
        let locked: Value = serde_json::from_str(&opencode_locked()).unwrap();
        for tool in ["*", "bash", "shell", "read", "edit", "webfetch"] {
            assert_eq!(locked["permission"][tool], "deny", "{tool}");
            assert_eq!(locked["agent"]["build"]["permission"][tool], "deny", "{tool}");
        }
        let own = invocation(Provider::OpenCode, &cli("", ""), true, true, "S", "M", &work());
        assert_eq!(own.env, inv.env, "the user's own settings never give OpenCode its tools back");
    }

    #[test]
    fn copilot_grants_no_tools_and_takes_a_long_prompt_on_stdin() {
        let inv = invocation(Provider::Copilot, &cli("gpt-5", ""), false, true, "Be brief.", "the diff", &work());
        assert_eq!(
            inv.args,
            [
                "-s",
                "--no-color",
                "--no-auto-update",
                "--no-ask-user",
                "--deny-tool=shell",
                "--deny-tool=write",
                "--deny-tool=read",
                "--deny-tool=url",
                "--deny-tool=memory",
                "--no-custom-instructions",
                "--disable-builtin-mcps",
                "--model",
                "gpt-5",
                "-p",
                "Be brief.\n\nthe diff"
            ]
        );
        assert!(inv.stdin.is_empty());
        assert!(!inv.args.iter().any(|a| a.starts_with("--allow")), "no tool permission is granted");
        let shim = invocation(Provider::Copilot, &cli("", ""), true, false, "S", "M", &work());
        assert!(!shim.args.contains(&"-p".to_string()) && !shim.args.contains(&"--no-custom-instructions".to_string()));
        assert_eq!(shim.stdin, "S\n\nM");
        let long = invocation(Provider::Copilot, &cli("", ""), false, true, "S", &"x".repeat(MAX_ARGV_PROMPT), &work());
        assert!(!long.args.contains(&"-p".to_string()) && long.stdin.len() > MAX_ARGV_PROMPT);
    }

    #[test]
    fn answers_and_errors_from_claude_code() {
        let c = |s| answer(Provider::Claude, s, None);
        assert_eq!(c(r#"{"type":"result","subtype":"success","is_error":false,"result":"Fix the oars\n"}"#).unwrap(), "Fix the oars");
        assert!(c(r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in"}"#).unwrap_err().message.contains("Not logged in"));
        assert!(c(r#"{"type":"result","subtype":"error_max_turns","is_error":false}"#).unwrap_err().message.contains("error_max_turns"));
        assert_eq!(c("plain words").unwrap(), "plain words");
        assert!(c("  ").is_err());
    }

    #[test]
    fn codex_answers_from_its_file_or_else_stdout() {
        assert_eq!(answer(Provider::Codex, "noise", Some("  Tune the oars\n")).unwrap(), "Tune the oars");
        assert_eq!(answer(Provider::Codex, "\u{1b}[1mTune the oars\u{1b}[0m\n", Some("")).unwrap(), "Tune the oars");
        assert!(answer(Provider::Codex, "", None).unwrap_err().message.contains("Codex CLI gave no answer"));
    }

    #[test]
    fn opencode_events_give_the_last_steps_text_or_the_error() {
        let run = [
            r#"{"type":"step_start","part":{"type":"step-start"}}"#,
            r#"{"type":"text","part":{"type":"text","text":"Let me look."}}"#,
            r#"{"type":"step_finish","part":{"type":"step-finish"}}"#,
            r#"{"type":"step_start","part":{"type":"step-start"}}"#,
            r#"{"type":"text","part":{"type":"text","text":"Tune the oars"}}"#,
            r#"{"type":"step_finish","part":{"type":"step-finish"}}"#,
        ]
        .join("\n");
        assert_eq!(answer(Provider::OpenCode, &run, None).unwrap(), "Tune the oars");
        let failed = r#"{"type":"error","error":{"name":"ProviderAuthError","data":{"message":"no key for the provider"}}}"#;
        assert_eq!(answer(Provider::OpenCode, failed, None).unwrap_err().message, "OpenCode: no key for the provider");
        assert_eq!(answer(Provider::OpenCode, "plain answer\n", None).unwrap(), "plain answer");
        assert!(answer(Provider::OpenCode, r#"{"type":"step_start"}"#, None).is_err());
    }

    #[test]
    fn copilot_usage_lines_are_cut_off() {
        let out = "Tune the oars\n\nLonger strokes.\n\nTotal usage est:       1 Premium request\nTotal duration (API):  4.2s\n";
        assert_eq!(answer(Provider::Copilot, out, None).unwrap(), "Tune the oars\n\nLonger strokes.");
        assert_eq!(answer(Provider::Copilot, "\u{1b}[32mready\u{1b}[0m", None).unwrap(), "ready");
    }

    #[test]
    fn ollama_requests_and_answers() {
        assert_eq!(ollama_base("").unwrap(), OLLAMA_DEFAULT);
        assert_eq!(ollama_base(" 192.168.1.20:11434/ ").unwrap(), "http://192.168.1.20:11434");
        assert_eq!(ollama_base("HTTPS://box.lan").unwrap(), "https://box.lan");
        assert!(ollama_base("ftp://box").is_err() && ollama_base("http://").is_err());
        let r = ollama_request("qwen3:8b", "Be brief.", "the diff");
        assert_eq!(r["stream"], false);
        assert_eq!(r["messages"][0]["role"], "system");
        assert_eq!(r["messages"][1]["content"], "the diff");
        assert!(r.get("options").is_none(), "a short prompt keeps whatever context the loaded model has");
        let big = ollama_request("qwen3:8b", "Be brief.", &"x".repeat(MAX_DIFF));
        let ctx = big["options"]["num_ctx"].as_u64().unwrap();
        assert!(ctx >= MAX_DIFF as u64 / 3 + 2_048 && ctx.is_power_of_two(), "a large diff gets room in the context: {ctx}");
        let sizes: std::collections::BTreeSet<u64> = (20..40).map(|kb| ollama_context("S", &"x".repeat(kb * 1_000)).unwrap()).collect();
        assert_eq!(sizes.len(), 1, "diffs of similar size reuse the loaded model: {sizes:?}");
        assert_eq!(ollama_answer(&json!({ "message": { "role": "assistant", "content": "<think>hmm</think>\n\nTune the oars" } })).unwrap(), "Tune the oars");
        assert!(ollama_answer(&json!({ "message": { "content": " " } })).is_err());
        assert_eq!(model_names(&json!({ "models": [{ "name": "llama3.2:latest" }, { "name": "qwen3:8b" }] })), ["llama3.2:latest", "qwen3:8b"]);
    }

    #[test]
    fn stop_ends_only_the_question_it_names() {
        let (a, b) = (CancelToken::new(), CancelToken::new());
        requests(|m| {
            m.insert("test-stop-a".into(), a.clone());
            m.insert("test-stop-b".into(), b.clone());
        });
        agent_stop("test-stop-a".into());
        agent_stop("test-stop-unknown".into());
        assert!(a.is_cancelled() && !b.is_cancelled());
        requests(|m| {
            m.remove("test-stop-a");
            m.remove("test-stop-b");
        });
    }

    #[test]
    fn helpers() {
        assert_eq!(unfence("```text\nAdd oars\n\nBody\n```"), "Add oars\n\nBody");
        assert_eq!(unfence("Add `oars`"), "Add `oars`");
        assert_eq!(clip("abcdef", 3), "abc\n[3 more characters left out]\n");
        assert_eq!(clip("åäö", 3), "å\n[4 more characters left out]\n", "cut at a character boundary");
        assert_eq!(Provider::from_id("nonsense"), Provider::Claude);
        assert!(find("claude", "C:\\nowhere\\claude.exe").is_none());
        if cfg!(windows) {
            assert!(is_shim(Path::new("C:\\npm\\copilot.cmd")) && is_shim(Path::new("C:\\npm\\copilot.PS1")) && !is_shim(Path::new("C:\\bin\\copilot.exe")));
        }
    }
}
