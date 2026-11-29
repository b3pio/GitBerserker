//! External editor and terminal: which of the known ones are installed, and launching the chosen one
//! with the user's arguments.

use crate::settings::{EditorTool, TerminalTool, ToolsSettings, TOOL_CUSTOM, TOOL_DETECTED, TOOL_NONE};
use serde::Serialize;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const NO_EDITOR: &str = "No external editor is set. Choose one under External Tools in Preferences.";
pub const NO_TERMINAL: &str = "No external terminal is set. Choose one under External Tools in Preferences.";

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KnownTool {
    pub id: String,
    pub name: String,
    pub found: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedTools {
    pub editors: Vec<KnownTool>,
    pub terminals: Vec<KnownTool>,
    pub merge_tools: Vec<crate::compare_tools::KnownCompareTool>,
    pub diff_tools: Vec<crate::compare_tools::KnownCompareTool>,
}

/// Where an installer puts a program.
#[derive(Debug, Clone, Copy)]
pub enum Loc {
    /// A path below the folder an environment variable names.
    At(&'static str, &'static str),
    /// `exe` inside the newest folder of `parent` (below the variable's folder) whose name starts with
    /// `prefix`, for installs that put the version in the folder name.
    Newest { var: &'static str, parent: &'static str, prefix: &'static str, exe: &'static str },
    Abs(&'static str),
}

struct EditorDef {
    id: &'static str,
    name: &'static str,
    locations: &'static [Loc],
    /// Looked up on PATH when none of the locations exists.
    binaries: &'static [&'static str],
    file_args: &'static str,
    repo_args: &'static str,
}

pub const FILE_ARGS: &str = "$REPO_PATH $FILE_PATH";
pub const REPO_ARGS: &str = "$REPO_PATH";

use Loc::At;

/// JetBrains IDEs: the Toolbox's launch scripts, then a standalone install under Program Files.
pub(crate) const JB_IDEA: &[Loc] = &[
    At("LOCALAPPDATA", r"JetBrains\Toolbox\scripts\idea.cmd"),
    Loc::Newest { var: "ProgramFiles", parent: "JetBrains", prefix: "IntelliJ IDEA", exe: r"bin\idea64.exe" },
    At("HOME", ".local/share/JetBrains/Toolbox/scripts/idea"),
];
pub(crate) const JB_RIDER: &[Loc] = &[
    At("LOCALAPPDATA", r"JetBrains\Toolbox\scripts\rider.cmd"),
    Loc::Newest { var: "ProgramFiles", parent: "JetBrains", prefix: "JetBrains Rider", exe: r"bin\rider64.exe" },
    At("HOME", ".local/share/JetBrains/Toolbox/scripts/rider"),
];
pub(crate) const JB_PYCHARM: &[Loc] = &[
    At("LOCALAPPDATA", r"JetBrains\Toolbox\scripts\pycharm.cmd"),
    Loc::Newest { var: "ProgramFiles", parent: "JetBrains", prefix: "PyCharm", exe: r"bin\pycharm64.exe" },
    At("HOME", ".local/share/JetBrains/Toolbox/scripts/pycharm"),
];
pub(crate) const JB_WEBSTORM: &[Loc] = &[
    At("LOCALAPPDATA", r"JetBrains\Toolbox\scripts\webstorm.cmd"),
    Loc::Newest { var: "ProgramFiles", parent: "JetBrains", prefix: "WebStorm", exe: r"bin\webstorm64.exe" },
    At("HOME", ".local/share/JetBrains/Toolbox/scripts/webstorm"),
];

const EDITORS: &[EditorDef] = &[
    EditorDef {
        id: "code",
        name: "Visual Studio Code",
        locations: &[At("LOCALAPPDATA", r"Programs\Microsoft VS Code\Code.exe"), At("ProgramFiles", r"Microsoft VS Code\Code.exe")],
        binaries: &["code"],
        file_args: FILE_ARGS,
        repo_args: REPO_ARGS,
    },
    EditorDef {
        id: "code-insiders",
        name: "Visual Studio Code Insiders",
        locations: &[At("LOCALAPPDATA", r"Programs\Microsoft VS Code Insiders\Code - Insiders.exe")],
        binaries: &["code-insiders"],
        file_args: FILE_ARGS,
        repo_args: REPO_ARGS,
    },
    EditorDef {
        id: "cursor",
        name: "Cursor",
        locations: &[At("LOCALAPPDATA", r"Programs\cursor\Cursor.exe"), At("ProgramFiles", r"cursor\Cursor.exe")],
        binaries: &["cursor"],
        file_args: FILE_ARGS,
        repo_args: REPO_ARGS,
    },
    EditorDef {
        id: "windsurf",
        name: "Windsurf",
        locations: &[At("LOCALAPPDATA", r"Programs\Windsurf\Windsurf.exe")],
        binaries: &["windsurf"],
        file_args: FILE_ARGS,
        repo_args: REPO_ARGS,
    },
    EditorDef {
        id: "vscodium",
        name: "VSCodium",
        locations: &[At("LOCALAPPDATA", r"Programs\VSCodium\VSCodium.exe"), At("ProgramFiles", r"VSCodium\VSCodium.exe")],
        binaries: &["codium"],
        file_args: FILE_ARGS,
        repo_args: REPO_ARGS,
    },
    EditorDef {
        id: "zed",
        name: "Zed",
        locations: &[At("LOCALAPPDATA", r"Programs\Zed\zed.exe")],
        binaries: &["zed", "zeditor"],
        file_args: FILE_ARGS,
        repo_args: REPO_ARGS,
    },
    EditorDef {
        id: "sublime",
        name: "Sublime Text",
        locations: &[At("ProgramFiles", r"Sublime Text\subl.exe"), At("ProgramFiles", r"Sublime Text 3\subl.exe")],
        binaries: &["subl"],
        file_args: FILE_ARGS,
        repo_args: REPO_ARGS,
    },
    EditorDef {
        id: "notepadpp",
        name: "Notepad++",
        locations: &[At("ProgramFiles", r"Notepad++\notepad++.exe"), At("ProgramFiles(x86)", r"Notepad++\notepad++.exe")],
        binaries: &["notepad++"],
        file_args: "$FILE_PATH",
        repo_args: "-openFoldersAsWorkspace $REPO_PATH",
    },
    EditorDef {
        id: "idea",
        name: "IntelliJ IDEA",
        locations: JB_IDEA,
        binaries: &["idea", "intellij-idea-ultimate", "intellij-idea-community"],
        file_args: "$FILE_PATH",
        repo_args: REPO_ARGS,
    },
    EditorDef {
        id: "rider",
        name: "JetBrains Rider",
        locations: JB_RIDER,
        binaries: &["rider"],
        file_args: "$FILE_PATH",
        repo_args: REPO_ARGS,
    },
    EditorDef {
        id: "pycharm",
        name: "PyCharm",
        locations: JB_PYCHARM,
        binaries: &["pycharm", "pycharm-community", "pycharm-professional"],
        file_args: "$FILE_PATH",
        repo_args: REPO_ARGS,
    },
    EditorDef {
        id: "webstorm",
        name: "WebStorm",
        locations: JB_WEBSTORM,
        binaries: &["webstorm"],
        file_args: "$FILE_PATH",
        repo_args: REPO_ARGS,
    },
    EditorDef {
        id: "kate",
        name: "Kate",
        locations: &[At("ProgramFiles", r"Kate\bin\kate.exe")],
        binaries: &["kate"],
        file_args: "$FILE_PATH",
        repo_args: REPO_ARGS,
    },
];

#[cfg(windows)]
const TERMINALS: &[(&str, &str)] = &[
    ("wt", "Windows Terminal"),
    ("pwsh", "PowerShell 7"),
    ("powershell", "Windows PowerShell"),
    ("cmd", "Command Prompt"),
    ("git-bash", "Git Bash"),
];

/// `x-terminal-emulator` is whichever terminal the desktop is set to use (Debian, Ubuntu, Mint).
#[cfg(not(windows))]
const TERMINALS: &[(&str, &str)] = &[
    ("x-terminal-emulator", "Default terminal"),
    ("gnome-terminal", "GNOME Terminal"),
    ("ptyxis", "Ptyxis"),
    ("kgx", "GNOME Console"),
    ("konsole", "Konsole"),
    ("xfce4-terminal", "Xfce Terminal"),
    ("mate-terminal", "MATE Terminal"),
    ("tilix", "Tilix"),
    ("kitty", "kitty"),
    ("alacritty", "Alacritty"),
    ("wezterm", "WezTerm"),
    ("xterm", "XTerm"),
];

// ---------------------------------------------------------------- finding

/// App execution aliases such as `wt.exe` are reparse points that `metadata` cannot follow, so ask
/// about the entry itself.
fn exists_as_file(p: &Path) -> bool {
    std::fs::symlink_metadata(p).map(|m| !m.is_dir()).unwrap_or(false)
}

fn below_env(var: &str, rel: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(|d| PathBuf::from(d).join(rel)).filter(|p| exists_as_file(p))
}

fn newest_below(var: &str, parent: &str, prefix: &str, exe: &str) -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os(var)?).join(parent);
    let prefix = prefix.to_lowercase();
    let mut names: Vec<String> = std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.to_lowercase().starts_with(&prefix)).collect();
    names.sort_by(|a, b| b.cmp(a));
    names.into_iter().map(|n| dir.join(n).join(exe)).find(|p| exists_as_file(p))
}

pub(crate) fn find_at(loc: &Loc) -> Option<PathBuf> {
    match *loc {
        Loc::At(var, rel) => below_env(var, rel),
        Loc::Newest { var, parent, prefix, exe } => newest_below(var, parent, prefix, exe),
        Loc::Abs(p) => Some(PathBuf::from(p)).filter(|p| exists_as_file(p)),
    }
}

pub(crate) fn on_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    let exts: &[&str] = if cfg!(windows) && Path::new(name).extension().is_none() { &[".exe", ".cmd", ".bat", ".com"] } else { &[""] };
    std::env::split_paths(&paths).find_map(|dir| exts.iter().map(|e| dir.join(format!("{name}{e}"))).find(|p| exists_as_file(p)))
}

/// The first install location that exists, then the first binary on PATH.
pub(crate) fn find_program(locations: &[Loc], binaries: &[&str]) -> Option<PathBuf> {
    locations.iter().find_map(find_at).or_else(|| binaries.iter().find_map(|b| on_path(b)))
}

fn find_editor(def: &EditorDef) -> Option<PathBuf> {
    find_program(def.locations, def.binaries)
}

#[cfg(windows)]
fn git_bash(git_exe: Option<&Path>) -> Option<PathBuf> {
    let beside_git = git_exe.and_then(|g| Some(g.parent()?.parent()?.join("git-bash.exe"))).filter(|p| p.is_file());
    beside_git.or_else(|| below_env("ProgramFiles", r"Git\git-bash.exe"))
}

#[cfg(windows)]
fn find_terminal(id: &str, git_exe: Option<&Path>) -> Option<PathBuf> {
    match id {
        "wt" => on_path("wt").or_else(|| below_env("LOCALAPPDATA", r"Microsoft\WindowsApps\wt.exe")),
        "pwsh" => on_path("pwsh").or_else(|| below_env("ProgramFiles", r"PowerShell\7\pwsh.exe")),
        "powershell" => below_env("SystemRoot", r"System32\WindowsPowerShell\v1.0\powershell.exe"),
        "cmd" => below_env("SystemRoot", r"System32\cmd.exe"),
        "git-bash" => git_bash(git_exe),
        _ => None,
    }
}

#[cfg(not(windows))]
fn find_terminal(id: &str, _git_exe: Option<&Path>) -> Option<PathBuf> {
    TERMINALS.iter().any(|(t, _)| *t == id).then(|| on_path(id)).flatten()
}

fn known(id: &str, name: &str, found: Option<PathBuf>) -> KnownTool {
    KnownTool { id: id.into(), name: name.into(), found: found.is_some(), path: found.map(|p| p.display().to_string()) }
}

/// Profiles still on the default editor or terminal get the first known one this computer has when the
/// default is not installed, so a fresh setup does not point at a missing program. Returns whether anything changed.
pub fn adopt_installed(settings: &mut crate::settings::Settings, git_exe: Option<&Path>) -> bool {
    let (editor_default, terminal_default) = (EditorTool::default().name, TerminalTool::default().name);
    let editor_missing = EDITORS.iter().find(|d| d.id == editor_default).map_or(true, |d| find_editor(d).is_none());
    let terminal_missing = find_terminal(&terminal_default, git_exe).is_none();
    let first_editor = if editor_missing { EDITORS.iter().find(|d| find_editor(d).is_some()).map(|d| d.id) } else { None };
    let first_terminal = if terminal_missing { TERMINALS.iter().map(|(id, _)| *id).find(|id| find_terminal(id, git_exe).is_some()) } else { None };
    let mut changed = false;
    for p in &mut settings.profiles {
        let (e, t) = (&mut p.tools.editor, &mut p.tools.terminal);
        if let Some(id) = first_editor.filter(|_| e.kind == TOOL_DETECTED && e.name == editor_default) {
            e.name = id.to_string();
            changed = true;
        }
        if let Some(id) = first_terminal.filter(|_| t.kind == TOOL_DETECTED && t.name == terminal_default) {
            t.name = id.to_string();
            changed = true;
        }
    }
    changed
}

pub fn detect(git_exe: Option<&Path>) -> DetectedTools {
    DetectedTools {
        editors: EDITORS.iter().map(|d| known(d.id, d.name, find_editor(d))).collect(),
        terminals: TERMINALS.iter().map(|(id, name)| known(id, name, find_terminal(id, git_exe))).collect(),
        merge_tools: crate::compare_tools::detect(crate::compare_tools::Purpose::Merge),
        diff_tools: crate::compare_tools::detect(crate::compare_tools::Purpose::Diff),
    }
}

// ---------------------------------------------------------------- argument templates

/// Splits on whitespace; a double-quoted run keeps its spaces and loses its quotes.
pub fn split_template(template: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut started = false;
    for c in template.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            c => {
                cur.push(c);
                started = true;
            }
        }
    }
    if started {
        out.push(cur);
    }
    out
}

/// Replaces the placeholders inside each argument; an argument that was only a placeholder with
/// nothing to put there (no file) is dropped.
pub fn expand(args: &[String], replacements: &[(&str, &str)]) -> Vec<String> {
    args.iter()
        .filter_map(|a| {
            let mut s = a.clone();
            for (token, value) in replacements {
                s = s.replace(token, value);
            }
            (!s.is_empty() || a.is_empty()).then_some(s)
        })
        .collect()
}

// ---------------------------------------------------------------- launching

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// Nothing visible: for helpers such as `.cmd` shims and explorer.
    Hidden,
    /// A console program gets its own window.
    Console,
    Normal,
}

pub fn spawn_detached(program: impl AsRef<OsStr>, args: &[String], cwd: &str, window: Window) -> Result<(), String> {
    let mut child = spawn(program, args, cwd, window)?;
    if cfg!(unix) {
        // Waited for in the background, so a tool that has closed does not stay behind as a zombie.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
    Ok(())
}

/// Starts a program the caller waits for.
pub fn spawn(program: impl AsRef<OsStr>, args: &[String], cwd: &str, window: Window) -> Result<std::process::Child, String> {
    let program = program.as_ref();
    let mut c = Command::new(program);
    c.args(args).current_dir(cwd);
    berserker_core::host_env::apply(&mut c);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        match window {
            Window::Hidden => c.creation_flags(CREATE_NO_WINDOW),
            Window::Console => c.creation_flags(CREATE_NEW_CONSOLE),
            Window::Normal => &mut c,
        };
    }
    #[cfg(not(windows))]
    let _ = window;
    c.spawn().map_err(|e| format!("could not start {}: {e}", program.to_string_lossy()))
}

/// Opens a file, folder or web address with the program the system uses for it.
pub fn open_with_system(target: &str) -> Result<(), String> {
    let opener = if cfg!(windows) { "explorer" } else { "xdg-open" };
    spawn_detached(opener, &[target.to_string()], ".", Window::Hidden)
}

/// Opens a web address in the default browser. On Windows, explorer misreads addresses with a query
/// (`?user_code=...`) and opens a folder window, so the address goes to the shell's URL handler instead.
pub fn open_web_address(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let rundll = std::env::var_os("SystemRoot")
            .map(|root| PathBuf::from(root).join("System32").join("rundll32.exe"))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from("rundll32.exe"));
        spawn_detached(rundll.as_os_str(), &["url.dll,FileProtocolHandler".to_string(), url.to_string()], ".", Window::Hidden)
    }
    #[cfg(not(windows))]
    open_with_system(url)
}

/// `rel` (a repository path with `/`, a folder may end in `/`) inside `base`, with this system's separators.
pub fn join_rel(base: &str, rel: Option<&str>) -> PathBuf {
    let base = berserker_core::repo::normalize(base);
    match rel.map(|r| r.trim_matches('/')).filter(|r| !r.is_empty()) {
        Some(r) => r.split('/').filter(|s| !s.is_empty()).fold(base, |p, s| p.join(s)),
        None => base,
    }
}

/// Shows a file selected in the file manager, or opens a folder.
#[cfg(windows)]
pub fn reveal(path: &str) -> Result<(), String> {
    let p = Path::new(path);
    if p.is_file() {
        let parent = p.parent().and_then(|d| d.to_str()).unwrap_or(".");
        return spawn_detached("explorer", &[format!("/select,{path}")], parent, Window::Hidden);
    }
    spawn_detached("explorer", &[path.to_string()], path, Window::Hidden)
}

/// Shows a file selected in the file manager, or opens a folder. File managers that offer the
/// freedesktop `FileManager1` interface (Nautilus, Nemo, Dolphin, Caja) select the file; with any other
/// the file's folder opens.
#[cfg(not(windows))]
pub fn reveal(path: &str) -> Result<(), String> {
    let p = Path::new(path);
    if p.is_file() && show_items(p) {
        return Ok(());
    }
    let dir = if p.is_file() { p.parent().unwrap_or(p) } else { p };
    let dir = dir.to_string_lossy();
    spawn_detached("xdg-open", &[dir.to_string()], &dir, Window::Hidden)
}

#[cfg(not(windows))]
fn show_items(p: &Path) -> bool {
    let mut c = Command::new("dbus-send");
    c.args(["--session", "--print-reply", "--reply-timeout=3000", "--dest=org.freedesktop.FileManager1", "--type=method_call", "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1.ShowItems"]);
    c.arg(format!("array:string:{}", file_uri(p))).arg("string:");
    c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    berserker_core::host_env::apply(&mut c);
    c.status().is_ok_and(|s| s.success())
}

/// A `file://` address of `p`; everything but unreserved characters is percent-encoded, commas too,
/// since `dbus-send` splits arrays on them.
#[cfg(not(windows))]
fn file_uri(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::from("file://");
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(crate) fn is_script(p: &Path) -> bool {
    p.extension().and_then(OsStr::to_str).is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

fn or_default(value: &str, default: &str) -> String {
    if value.trim().is_empty() { default.to_string() } else { value.to_string() }
}

/// A custom tool is a full path, or a bare command name found on PATH.
pub(crate) fn resolve_custom(path: &str) -> Option<PathBuf> {
    let p = Path::new(path);
    if p.is_file() {
        return Some(p.to_path_buf());
    }
    if path.contains(['\\', '/']) { None } else { on_path(path) }
}

/// Opens `file` (a full path), or the repository folder when there is none.
pub fn open_editor(tools: &ToolsSettings, repo: &str, file: Option<&str>) -> Result<(), String> {
    let e = &tools.editor;
    let (exe, file_args, repo_args) = match e.kind.as_str() {
        TOOL_NONE => return Err(NO_EDITOR.into()),
        TOOL_CUSTOM => {
            let path = e.path.trim();
            if path.is_empty() {
                return Err("Set the editor's executable under External Tools in Preferences.".into());
            }
            let exe = resolve_custom(path).ok_or_else(|| format!("The editor at {path} was not found. Check External Tools in Preferences."))?;
            (exe, or_default(&e.file_args, FILE_ARGS), or_default(&e.repo_args, REPO_ARGS))
        }
        _ => {
            let def = EDITORS.iter().find(|d| d.id == e.name).ok_or_else(|| format!("\"{}\" is not a known editor. Choose another under External Tools in Preferences.", e.name))?;
            let exe = find_editor(def).ok_or_else(|| format!("{} was not found on this computer. Choose another editor under External Tools in Preferences.", def.name))?;
            (exe, def.file_args.to_string(), def.repo_args.to_string())
        }
    };
    let template = if file.is_some() { file_args } else { repo_args };
    let args = expand(&split_template(&template), &[("$REPO_PATH", repo), ("$FILE_PATH", file.unwrap_or(""))]);
    spawn_detached(&exe, &args, repo, if is_script(&exe) { Window::Hidden } else { Window::Normal })
}

/// Opens a terminal in `dir`.
pub fn open_terminal(tools: &ToolsSettings, dir: &str, git_exe: Option<&Path>) -> Result<(), String> {
    let t = &tools.terminal;
    match t.kind.as_str() {
        TOOL_NONE => Err(NO_TERMINAL.into()),
        TOOL_CUSTOM => {
            let path = t.path.trim();
            if path.is_empty() {
                return Err("Set the terminal's executable under External Tools in Preferences.".into());
            }
            let exe = resolve_custom(path).ok_or_else(|| format!("The terminal at {path} was not found. Check External Tools in Preferences."))?;
            spawn_detached(exe, &expand(&split_template(&t.args), &[("%d", dir)]), dir, Window::Console)
        }
        _ => open_known_terminal(&t.name, dir, git_exe),
    }
}

#[cfg(windows)]
fn open_known_terminal(name: &str, dir: &str, git_exe: Option<&Path>) -> Result<(), String> {
    let start = |program: &str| spawn_detached("cmd", &["/c".to_string(), "start".to_string(), program.to_string()], dir, Window::Normal);
    match name {
        // Without Windows Terminal installed this has always fallen back to PowerShell.
        "wt" => spawn_detached("wt", &["-d".to_string(), dir.to_string()], dir, Window::Normal).or_else(|_| start("powershell")),
        "pwsh" => start("pwsh"),
        "powershell" => start("powershell"),
        "cmd" => start("cmd"),
        "git-bash" => {
            let bash = git_bash(git_exe).ok_or("git-bash.exe was not found next to git")?;
            spawn_detached(bash, &[format!("--cd={dir}")], dir, Window::Normal)
        }
        other => Err(format!("\"{other}\" is not a known terminal. Choose another under External Tools in Preferences.")),
    }
}

#[cfg(not(windows))]
fn open_known_terminal(name: &str, dir: &str, _git_exe: Option<&Path>) -> Result<(), String> {
    if !TERMINALS.iter().any(|(t, _)| *t == name) {
        return Err(format!("\"{name}\" is not a known terminal. Choose another under External Tools in Preferences."));
    }
    let exe = find_terminal(name, None).ok_or_else(|| format!("{name} was not found on this computer. Choose another terminal under External Tools in Preferences."))?;
    spawn_detached(exe, &terminal_dir_args(name, dir), dir, Window::Normal)
}

/// How each terminal is told where to start; the others start in their working directory.
#[cfg(not(windows))]
fn terminal_dir_args(name: &str, dir: &str) -> Vec<String> {
    match name {
        "gnome-terminal" | "ptyxis" | "kgx" | "xfce4-terminal" | "mate-terminal" | "tilix" => vec![format!("--working-directory={dir}")],
        "konsole" => vec!["--workdir".into(), dir.into()],
        "kitty" => vec!["--directory".into(), dir.into()],
        "alacritty" => vec!["--working-directory".into(), dir.into()],
        "wezterm" => vec!["start".into(), "--cwd".into(), dir.into()],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{EditorTool, TerminalTool, TOOL_DETECTED};

    fn args(template: &str, repo: &str, file: Option<&str>) -> Vec<String> {
        expand(&split_template(template), &[("$REPO_PATH", repo), ("$FILE_PATH", file.unwrap_or(""))])
    }

    #[test]
    fn revealed_paths_use_this_systems_separators() {
        let sep = std::path::MAIN_SEPARATOR;
        let base = if cfg!(windows) { r"D:\[work]\repo" } else { "/home/u/repo" };
        assert_eq!(join_rel(base, Some("src/a b.rs")).to_string_lossy(), format!("{base}{sep}src{sep}a b.rs"));
        assert_eq!(join_rel(base, Some("build/out/")).to_string_lossy(), format!("{base}{sep}build{sep}out"));
        assert_eq!(join_rel(base, None).to_string_lossy(), base);
        assert_eq!(join_rel(base, Some("")).to_string_lossy(), base);
        assert!(!join_rel(base, Some("src/a.rs")).to_string_lossy().contains(if cfg!(windows) { '/' } else { '\\' }));
    }

    #[test]
    fn templates_split_like_a_command_line() {
        assert_eq!(split_template("$REPO_PATH   $FILE_PATH"), vec!["$REPO_PATH", "$FILE_PATH"]);
        assert_eq!(split_template(r#"--goto "$FILE_PATH:12" -n"#), vec!["--goto", "$FILE_PATH:12", "-n"]);
        assert_eq!(split_template(r#"--folder-uri="a b" """#), vec!["--folder-uri=a b", ""]);
        assert!(split_template("   ").is_empty());
    }

    #[test]
    fn paths_with_brackets_and_spaces_stay_one_argument() {
        let repo = r"D:\[work]\my repo";
        let file = r"D:\[work]\my repo\src\a [1].txt";
        assert_eq!(args(FILE_ARGS, repo, Some(file)), vec![repo.to_string(), file.to_string()]);
        assert_eq!(args(REPO_ARGS, repo, None), vec![repo.to_string()]);
        assert_eq!(args("--goto $FILE_PATH:3", repo, Some(file)), vec!["--goto".to_string(), format!("{file}:3")]);
    }

    #[test]
    fn a_file_placeholder_with_no_file_is_dropped() {
        assert_eq!(args("$REPO_PATH $FILE_PATH", "C:\\r", None), vec!["C:\\r"]);
    }

    #[test]
    fn the_terminal_directory_placeholder_is_replaced() {
        let out = expand(&split_template(r#"-d "%d" --title x"#), &[("%d", r"C:\a b")]);
        assert_eq!(out, vec!["-d", r"C:\a b", "--title", "x"]);
    }

    #[test]
    fn every_known_editor_and_terminal_is_listed_found_or_not() {
        let d = detect(None);
        assert_eq!((d.editors.len(), d.terminals.len()), (EDITORS.len(), TERMINALS.len()));
        assert!(d.editors.iter().all(|e| e.found == e.path.is_some()));
    }

    #[test]
    fn only_untouched_defaults_are_swapped_for_an_installed_tool() {
        let mut s = crate::settings::parse(br#"{ "version": 2, "profiles": [
            { "id": "a", "tools": { "editor": { "kind": "custom", "path": "C:\\ed.exe" }, "terminal": { "kind": "none" } } },
            { "id": "b", "tools": { "editor": { "kind": "detected", "name": "sublime" }, "terminal": { "kind": "detected", "name": "cmd" } } }
        ] }"#)
        .unwrap();
        let before = s.clone();
        adopt_installed(&mut s, None);
        assert_eq!(s, before, "choices the user made stay");
    }

    #[test]
    fn nothing_is_launched_for_none_or_a_missing_executable() {
        let mut tools = ToolsSettings::default();
        tools.editor.kind = TOOL_NONE.into();
        tools.terminal.kind = TOOL_NONE.into();
        assert_eq!(open_editor(&tools, "C:\\r", None).unwrap_err(), NO_EDITOR);
        assert_eq!(open_terminal(&tools, "C:\\r", None).unwrap_err(), NO_TERMINAL);

        tools.editor = EditorTool { kind: TOOL_CUSTOM.into(), path: r"C:\definitely\not\here.exe".into(), ..EditorTool::default() };
        tools.terminal = TerminalTool { kind: TOOL_CUSTOM.into(), path: String::new(), ..TerminalTool::default() };
        assert!(open_editor(&tools, "C:\\r", None).unwrap_err().contains("was not found"));
        assert!(open_terminal(&tools, "C:\\r", None).unwrap_err().contains("Set the terminal"));

        tools.editor = EditorTool { kind: TOOL_DETECTED.into(), name: "no-such-editor".into(), ..EditorTool::default() };
        assert!(open_editor(&tools, "C:\\r", None).unwrap_err().contains("not a known editor"));
    }
}
