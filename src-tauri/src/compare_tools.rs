//! External merge and diff tools: the well-known ones, where they install, the command line each takes,
//! and launching the chosen one on a conflicted file or on the two sides of a change.

use crate::settings::{CompareTool, ToolsSettings, TOOL_CUSTOM, TOOL_DETECTED, TOOL_GIT_CONFIG, TOOL_NONE, TOOL_USE_MERGE};
use crate::tools::{self, Loc, Window, JB_IDEA, JB_PYCHARM, JB_RIDER, JB_WEBSTORM};
use berserker_core::Repo;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const NO_MERGE_TOOL: &str = "No external merge tool is set. Choose one under External Tools in Preferences.";
pub const NO_DIFF_TOOL: &str = "No external diff tool is set. Choose one under External Tools in Preferences.";

/// What the custom tool gets when its arguments are left blank, in git's placeholder names.
pub const MERGE_ARGS: &str = r#""$BASE" "$LOCAL" "$REMOTE" "$MERGED""#;
pub const DIFF_ARGS: &str = r#""$LOCAL" "$REMOTE""#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Merge,
    Diff,
}

struct ToolDef {
    id: &'static str,
    name: &'static str,
    windows: bool,
    linux: bool,
    locations: &'static [Loc],
    binaries: &'static [&'static str],
    merge: Option<&'static str>,
    diff: Option<&'static str>,
    /// A terminal program (vimdiff and the like): it gets a console window of its own.
    console: bool,
}

use Loc::At;

const VSCODE_MERGE: &str = r#"--wait --merge "$REMOTE" "$LOCAL" "$BASE" "$MERGED""#;
const VSCODE_DIFF: &str = r#"--wait --diff "$LOCAL" "$REMOTE""#;
const JB_MERGE: &str = r#"merge "$LOCAL" "$REMOTE" "$BASE" "$MERGED""#;
const JB_DIFF: &str = r#"diff "$LOCAL" "$REMOTE""#;
const VIM_MERGE: &str = r#"-f -d -c "4wincmd w | wincmd J" "$LOCAL" "$BASE" "$REMOTE" "$MERGED""#;
const VIM_DIFF: &str = r#"-f -d "$LOCAL" "$REMOTE""#;

const fn gui(id: &'static str, name: &'static str, locations: &'static [Loc], binaries: &'static [&'static str], merge: Option<&'static str>, diff: Option<&'static str>) -> ToolDef {
    ToolDef { id, name, windows: true, linux: true, locations, binaries, merge, diff, console: false }
}

const fn windows_only(t: ToolDef) -> ToolDef {
    ToolDef { linux: false, ..t }
}

const fn linux_only(t: ToolDef) -> ToolDef {
    ToolDef { windows: false, ..t }
}

const TOOLS: &[ToolDef] = &[
    gui(
        "bc",
        "Beyond Compare",
        &[
            Loc::Newest { var: "ProgramFiles", parent: "", prefix: "Beyond Compare", exe: "BComp.exe" },
            Loc::Newest { var: "LOCALAPPDATA", parent: "Programs", prefix: "Beyond Compare", exe: "BComp.exe" },
        ],
        &["bcompare"],
        Some(r#""$LOCAL" "$REMOTE" "$BASE" -mergeoutput="$MERGED""#),
        Some(r#""$LOCAL" "$REMOTE""#),
    ),
    gui(
        "kdiff3",
        "KDiff3",
        &[At("ProgramFiles", r"KDiff3\bin\kdiff3.exe"), At("ProgramFiles", r"KDiff3\kdiff3.exe")],
        &["kdiff3"],
        Some(r#"--auto "$BASE" "$LOCAL" "$REMOTE" -o "$MERGED""#),
        Some(r#""$LOCAL" "$REMOTE""#),
    ),
    gui(
        "meld",
        "Meld",
        &[At("ProgramFiles", r"Meld\Meld.exe"), At("ProgramFiles(x86)", r"Meld\Meld.exe"), At("LOCALAPPDATA", r"Programs\Meld\Meld.exe"), Loc::Abs("/var/lib/flatpak/exports/bin/org.gnome.meld")],
        &["meld"],
        Some(r#"--output "$MERGED" "$LOCAL" "$BASE" "$REMOTE""#),
        Some(r#""$LOCAL" "$REMOTE""#),
    ),
    gui("p4merge", "P4Merge", &[At("ProgramFiles", r"Perforce\p4merge.exe")], &["p4merge"], Some(r#""$BASE" "$LOCAL" "$REMOTE" "$MERGED""#), Some(r#""$LOCAL" "$REMOTE""#)),
    windows_only(gui(
        "winmerge",
        "WinMerge",
        &[At("ProgramFiles", r"WinMerge\WinMergeU.exe"), At("LOCALAPPDATA", r"Programs\WinMerge\WinMergeU.exe"), At("ProgramFiles(x86)", r"WinMerge\WinMergeU.exe")],
        &["WinMergeU"],
        Some(r#"-u -e -fm -wl -wr -dl Local -dm Base -dr Remote "$LOCAL" "$BASE" "$REMOTE" -o "$MERGED""#),
        Some(r#"-u -e "$LOCAL" "$REMOTE""#),
    )),
    windows_only(gui(
        "tortoisegitmerge",
        "TortoiseGitMerge",
        &[At("ProgramFiles", r"TortoiseGit\bin\TortoiseGitMerge.exe")],
        &["TortoiseGitMerge"],
        Some(r#"/base:"$BASE" /mine:"$LOCAL" /theirs:"$REMOTE" /merged:"$MERGED""#),
        Some(r#"/base:"$LOCAL" /mine:"$REMOTE""#),
    )),
    gui(
        "vscode",
        "Visual Studio Code",
        &[At("LOCALAPPDATA", r"Programs\Microsoft VS Code\bin\code.cmd"), At("ProgramFiles", r"Microsoft VS Code\bin\code.cmd")],
        &["code"],
        Some(VSCODE_MERGE),
        Some(VSCODE_DIFF),
    ),
    gui(
        "vscodium",
        "VSCodium",
        &[At("LOCALAPPDATA", r"Programs\VSCodium\bin\codium.cmd"), At("ProgramFiles", r"VSCodium\bin\codium.cmd"), Loc::Abs("/var/lib/flatpak/exports/bin/com.vscodium.codium")],
        &["codium"],
        Some(VSCODE_MERGE),
        Some(VSCODE_DIFF),
    ),
    gui("smerge", "Sublime Merge", &[At("ProgramFiles", r"Sublime Merge\smerge.exe")], &["smerge"], Some(r#"mergetool "$BASE" "$LOCAL" "$REMOTE" -o "$MERGED""#), None),
    windows_only(gui(
        "araxis",
        "Araxis Merge",
        &[At("ProgramFiles", r"Araxis\Araxis Merge\compare.exe")],
        &[],
        Some(r#"-wait -merge -3 -a1 "$BASE" "$LOCAL" "$REMOTE" "$MERGED""#),
        Some(r#"-wait -2 "$LOCAL" "$REMOTE""#),
    )),
    gui(
        "diffmerge",
        "DiffMerge",
        &[At("ProgramFiles", r"SourceGear\Common\DiffMerge\sgdm.exe")],
        &["sgdm", "diffmerge"],
        Some(r#"--merge --result="$MERGED" "$LOCAL" "$BASE" "$REMOTE""#),
        Some(r#""$LOCAL" "$REMOTE""#),
    ),
    gui(
        "semanticmerge",
        "SemanticMerge",
        &[At("LOCALAPPDATA", r"semanticmerge\semanticmergetool.exe"), At("ProgramFiles", r"PlasticSCM5\semanticmerge\semanticmergetool.exe")],
        &["semanticmergetool"],
        Some(r#"-s="$REMOTE" -d="$LOCAL" -b="$BASE" -r="$MERGED""#),
        Some(r#"-s="$LOCAL" -d="$REMOTE""#),
    ),
    gui("idea", "IntelliJ IDEA", JB_IDEA, &["idea", "intellij-idea-ultimate", "intellij-idea-community"], Some(JB_MERGE), Some(JB_DIFF)),
    gui("rider", "JetBrains Rider", JB_RIDER, &["rider"], Some(JB_MERGE), Some(JB_DIFF)),
    gui("pycharm", "PyCharm", JB_PYCHARM, &["pycharm", "pycharm-community", "pycharm-professional"], Some(JB_MERGE), Some(JB_DIFF)),
    gui("webstorm", "WebStorm", JB_WEBSTORM, &["webstorm"], Some(JB_MERGE), Some(JB_DIFF)),
    linux_only(gui("kompare", "Kompare", &[], &["kompare"], None, Some(r#""$LOCAL" "$REMOTE""#))),
    ToolDef { console: true, ..gui("vimdiff", "Vim (vimdiff)", &[Loc::Newest { var: "ProgramFiles", parent: "Vim", prefix: "vim", exe: "vim.exe" }], &["vim"], Some(VIM_MERGE), Some(VIM_DIFF)) },
    ToolDef { console: true, ..gui("nvimdiff", "Neovim (nvimdiff)", &[At("ProgramFiles", r"Neovim\bin\nvim.exe")], &["nvim"], Some(VIM_MERGE), Some(VIM_DIFF)) },
];

fn here(d: &ToolDef) -> bool {
    if cfg!(windows) {
        d.windows
    } else {
        d.linux
    }
}

fn template(d: &ToolDef, purpose: Purpose) -> Option<&'static str> {
    match purpose {
        Purpose::Merge => d.merge,
        Purpose::Diff => d.diff,
    }
}

fn known_tool(id: &str) -> Option<&'static ToolDef> {
    TOOLS.iter().find(|d| d.id == id && here(d))
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KnownCompareTool {
    pub id: String,
    pub name: String,
    pub found: bool,
    pub path: Option<String>,
    /// The command line it gets unless the user gives another.
    pub args: String,
}

/// The tools for this system that can do `purpose`, installed or not.
pub fn detect(purpose: Purpose) -> Vec<KnownCompareTool> {
    TOOLS
        .iter()
        .filter(|d| here(d))
        .filter_map(|d| {
            let args = template(d, purpose)?;
            let found = tools::find_program(d.locations, d.binaries);
            Some(KnownCompareTool { id: d.id.into(), name: d.name.into(), found: found.is_some(), path: found.map(|p| p.display().to_string()), args: args.into() })
        })
        .collect()
}

// ---------------------------------------------------------------- choosing

#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// `git mergetool` or `git difftool`, with whatever git config chooses.
    Git,
    Run { exe: PathBuf, template: String, console: bool },
}

fn or_default(value: &str, default: &str) -> String {
    if value.trim().is_empty() {
        default.to_string()
    } else {
        value.to_string()
    }
}

/// `own_args` is false when the merge tool stands in as the diff tool: its arguments are for merging.
fn resolve(t: &CompareTool, purpose: Purpose, own_args: bool) -> Result<Plan, String> {
    let default_args = if purpose == Purpose::Merge { MERGE_ARGS } else { DIFF_ARGS };
    let args = if own_args { t.args.as_str() } else { "" };
    match t.kind.as_str() {
        TOOL_NONE => Err(if purpose == Purpose::Merge { NO_MERGE_TOOL } else { NO_DIFF_TOOL }.into()),
        TOOL_GIT_CONFIG => Ok(Plan::Git),
        TOOL_CUSTOM => {
            let path = t.path.trim();
            if path.is_empty() {
                return Err("Set the tool's executable under External Tools in Preferences.".into());
            }
            let exe = tools::resolve_custom(path).ok_or_else(|| format!("The tool at {path} was not found. Check External Tools in Preferences."))?;
            Ok(Plan::Run { exe, template: or_default(args, default_args), console: false })
        }
        TOOL_DETECTED => {
            let def = known_tool(&t.name).ok_or_else(|| format!("\"{}\" is not a known tool. Choose another under External Tools in Preferences.", t.name))?;
            let builtin = template(def, purpose).ok_or_else(|| format!("{} does not compare two files. Choose a diff tool under External Tools in Preferences.", def.name))?;
            let exe = tools::find_program(def.locations, def.binaries).ok_or_else(|| format!("{} was not found on this computer. Choose another tool under External Tools in Preferences.", def.name))?;
            Ok(Plan::Run { exe, template: or_default(args, builtin), console: def.console })
        }
        other => Err(format!("\"{other}\" is not a kind of tool")),
    }
}

pub fn plan(tools: &ToolsSettings, purpose: Purpose) -> Result<Plan, String> {
    match purpose {
        Purpose::Merge => resolve(&tools.merge_tool, Purpose::Merge, true),
        Purpose::Diff if tools.diff_tool.kind == TOOL_USE_MERGE => resolve(&tools.merge_tool, Purpose::Diff, false).map_err(|e| if tools.merge_tool.kind == TOOL_NONE { NO_DIFF_TOOL.to_string() } else { e }),
        Purpose::Diff => resolve(&tools.diff_tool, Purpose::Diff, true),
    }
}

// ---------------------------------------------------------------- command lines

/// The files a tool is given. A diff leaves `base` empty; `merged` is then the file in the repository.
#[derive(Debug, Clone, Default)]
pub struct Files {
    pub base: String,
    pub local: String,
    pub remote: String,
    pub merged: String,
}

pub fn command_line(template: &str, f: &Files) -> Vec<String> {
    tools::expand(&tools::split_template(template), &[("$BASE", &f.base), ("$LOCAL", &f.local), ("$REMOTE", &f.remote), ("$MERGED", &f.merged)])
}

/// How a terminal program is shown on Linux: inside a terminal that stays in the foreground until it
/// closes, the user's own first when it is one of them.
#[cfg(not(windows))]
fn in_terminal(preferred: &str, exe: &Path, args: Vec<String>) -> Result<(PathBuf, Vec<String>), String> {
    const WAYS: &[(&str, &[&str])] = &[
        ("konsole", &["--nofork", "-e"]),
        ("alacritty", &["-e"]),
        ("kitty", &[]),
        ("wezterm", &["start", "--always-new-process", "--"]),
        ("xfce4-terminal", &["--disable-server", "-x"]),
        ("gnome-terminal", &["--wait", "--"]),
        ("xterm", &["-e"]),
        ("x-terminal-emulator", &["-e"]),
    ];
    let order = WAYS.iter().filter(|(t, _)| *t == preferred).chain(WAYS.iter().filter(|(t, _)| *t != preferred));
    for (term, flags) in order {
        if let Some(path) = tools::on_path(term) {
            let mut full: Vec<String> = flags.iter().map(|s| s.to_string()).collect();
            full.push(exe.display().to_string());
            full.extend(args);
            return Ok((path, full));
        }
    }
    Err("No terminal was found to run the tool in.".into())
}

fn start(exe: &Path, args: Vec<String>, console: bool, cwd: &str, tools_settings: &ToolsSettings) -> Result<std::process::Child, String> {
    if console {
        #[cfg(windows)]
        {
            let _ = tools_settings;
            return tools::spawn(exe, &args, cwd, Window::Console);
        }
        #[cfg(not(windows))]
        {
            let (term, full) = in_terminal(&tools_settings.terminal.name, exe, args)?;
            return tools::spawn(term, &full, cwd, Window::Normal);
        }
    }
    let _ = tools_settings;
    tools::spawn(exe, &args, cwd, if tools::is_script(exe) { Window::Hidden } else { Window::Normal })
}

// ---------------------------------------------------------------- temporary copies

fn scratch_root() -> PathBuf {
    std::env::temp_dir().join("GitBerserker-compare")
}

/// A fresh folder for one launch. Folders older than a day go first: a diff tool may still be reading
/// its copies after it returns, so they are not removed when it does.
fn scratch_dir() -> Result<PathBuf, String> {
    let root = scratch_root();
    if let Ok(entries) = std::fs::read_dir(&root) {
        let day = Duration::from_secs(24 * 60 * 60);
        for e in entries.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > day);
            if old {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    let dir = root.join(berserker_core::undo::new_id());
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

/// `name.LABEL.ext`, so the tool still knows the file type.
pub fn copy_name(path: &str, label: &str) -> String {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match file.rfind('.') {
        Some(i) if i > 0 => format!("{}.{label}{}", &file[..i], &file[i..]),
        _ => format!("{file}.{label}"),
    }
}

/// A revision as a file name part: a full commit id is shortened, characters a file name cannot hold are replaced.
pub fn rev_label(rev: &str) -> String {
    let hex = rev.chars().take_while(|c| c.is_ascii_hexdigit()).count();
    let short = if hex >= 12 { format!("{}{}", &rev[..10], &rev[hex..]) } else { rev.to_string() };
    short.chars().map(|c| if c.is_ascii_alphanumeric() || "._-~^".contains(c) { c } else { '_' }).take(24).collect()
}

fn write_copy(dir: &Path, name: &str, bytes: &[u8]) -> Result<String, String> {
    let p = dir.join(name);
    std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(p.display().to_string())
}

fn blob(repo: &Repo, spec: &str) -> Option<Vec<u8>> {
    repo.cmd().args(["cat-file", "blob", spec]).read_only().quiet().run().ok().map(|o| o.stdout)
}

fn workdir_file(repo: &Repo, path: &str) -> PathBuf {
    berserker_core::repo::normalize(&repo.workdir.join(path).to_string_lossy())
}

fn configured_tool(repo: &Repo, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| {
        let out = repo.cmd().args(["config", "--get", k]).ok_codes(&[0, 1]).read_only().quiet().run().ok()?;
        Some(out.line()).filter(|v| !v.trim().is_empty())
    })
}

/// git runs its tools without a window of its own here, so a terminal tool would wait unseen.
fn needs_terminal(tool: &str) -> bool {
    let t = tool.trim().to_ascii_lowercase();
    t.starts_with("vimdiff") || t.starts_with("nvimdiff") || t == "emerge"
}

fn check_git_tool(repo: &Repo, keys: &[&str], what: &str) -> Result<(), String> {
    match configured_tool(repo, keys) {
        None => Err(format!("git config names no {what} ({}). Choose one under External Tools in Preferences.", keys.join(" or "))),
        Some(t) if needs_terminal(&t) => Err(format!("git config chooses {t}, which runs in a terminal. Choose it from the list under External Tools in Preferences instead.")),
        Some(_) => Ok(()),
    }
}

// ---------------------------------------------------------------- merging

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MergeOutcome {
    /// The file was saved without conflict markers and is staged.
    pub resolved: bool,
    pub message: String,
}

pub fn has_markers(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.lines().any(|l| l.starts_with("<<<<<<< ") || l == "<<<<<<<" || l.starts_with(">>>>>>> ") || l == ">>>>>>>")
}

/// Whether what the tool left behind counts as a resolution: git's own rule for tools whose exit code it
/// does not trust (the file changed), and no conflict markers left in it.
pub fn counts_as_resolved(before: Option<&[u8]>, after: Option<&[u8]>) -> bool {
    match after {
        Some(a) => Some(a) != before && !has_markers(a),
        None => false,
    }
}

/// Opens the merge tool on `path` and waits until it closes; a saved resolution is staged.
pub fn merge(repo: &Repo, tools_settings: &ToolsSettings, path: &str) -> Result<MergeOutcome, String> {
    berserker_core::conflict::check_writable(repo, path).map_err(|e| e.to_string())?;
    match plan(tools_settings, Purpose::Merge)? {
        Plan::Git => {
            check_git_tool(repo, &["merge.tool"], "merge tool")?;
            let out = repo.cmd().args(["mergetool", "--no-prompt", "--", path]).ok_codes(&[0, 1]).run().map_err(|e| e.to_string())?;
            Ok(if out.code == 0 {
                MergeOutcome { resolved: true, message: format!("Resolved {path}") }
            } else {
                let why = out.stderr_text();
                MergeOutcome { resolved: false, message: if why.trim().is_empty() { format!("{path} is still conflicted") } else { why.trim().to_string() } }
            })
        }
        Plan::Run { exe, template, console } => {
            let (base, ours, theirs) = berserker_core::conflict::stage_entries(repo, path).map_err(|e| e.to_string())?;
            let (Some(ours), Some(theirs)) = (ours, theirs) else {
                return Err("One side deleted this file. Resolve it in the conflict view instead.".into());
            };
            let dir = scratch_dir()?;
            let side = |label: &str, sha: Option<&str>| -> Result<String, String> {
                let bytes = sha.and_then(|s| blob(repo, s)).unwrap_or_default();
                write_copy(&dir, &copy_name(path, label), &bytes)
            };
            let merged = workdir_file(repo, path);
            let files = Files { base: side("BASE", base.as_ref().map(|b| b.sha.as_str()))?, local: side("LOCAL", Some(&ours.sha))?, remote: side("REMOTE", Some(&theirs.sha))?, merged: merged.display().to_string() };
            let before = std::fs::read(&merged).ok();
            let workdir = repo.workdir.display().to_string();
            let waited = start(&exe, command_line(&template, &files), console, &workdir, tools_settings).and_then(|mut child| child.wait().map_err(|e| e.to_string()));
            let _ = std::fs::remove_dir_all(&dir);
            waited?;
            let after = std::fs::read(&merged).ok();
            if !counts_as_resolved(before.as_deref(), after.as_deref()) {
                let message = if after.as_deref().is_some_and(has_markers) { format!("{path} still has conflict markers, so it was not staged") } else { format!("{path} was not saved, so it is still conflicted") };
                return Ok(MergeOutcome { resolved: false, message });
            }
            repo.cmd().args(["add", "--", path]).run().map_err(|e| e.to_string())?;
            Ok(MergeOutcome { resolved: true, message: format!("Resolved {path}") })
        }
    }
}

// ---------------------------------------------------------------- diffs

/// One side of a comparison. `Empty` stands for a file that does not exist there, such as the left side
/// of an untracked file.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Side {
    Worktree,
    Index,
    Rev { rev: String },
    Empty,
}

/// git's tree with nothing in it: what a root commit's parent or an unborn HEAD compares as.
pub const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// `HEAD` before the first commit and `<root>^` name nothing; for git they are the empty tree.
fn git_side(repo: &Repo, side: &Side) -> Side {
    let commit = |rev: &str| {
        let spec = format!("{rev}^{{commit}}");
        repo.cmd().args(["rev-parse", "--verify", "--quiet", &spec]).ok_codes(&[0, 1, 128]).read_only().quiet().run().is_ok_and(|o| o.code == 0)
    };
    let empty = Side::Rev { rev: EMPTY_TREE.into() };
    match side {
        Side::Empty => empty,
        Side::Rev { rev } if rev == "HEAD" && !commit(rev) => empty,
        Side::Rev { rev } if rev.ends_with('^') && !commit(rev) && commit(&rev[..rev.len() - 1]) => empty,
        _ => side.clone(),
    }
}

/// `git difftool` arguments (before `--`) for two sides.
pub fn difftool_args(left: &Side, right: &Side) -> Result<Vec<String>, String> {
    let empty = Side::Rev { rev: EMPTY_TREE.into() };
    let left = if *left == Side::Empty { &empty } else { left };
    Ok(match (left, right) {
        (Side::Index, Side::Worktree) => Vec::new(),
        (Side::Rev { rev }, Side::Worktree) => vec![rev.clone()],
        (Side::Rev { rev }, Side::Index) => vec!["--cached".into(), rev.clone()],
        (Side::Rev { rev: a }, Side::Rev { rev: b }) => vec![a.clone(), b.clone()],
        _ => return Err("git difftool cannot compare those two sides".into()),
    })
}

/// The file for one side: the working tree file itself, or a copy of the version (empty where the file
/// does not exist on that side).
fn materialize(repo: &Repo, dir: &Path, side: &Side, path: &str, taken: &str) -> Result<String, String> {
    let (label, spec) = match side {
        Side::Worktree => return Ok(workdir_file(repo, path).display().to_string()),
        Side::Index => ("INDEX".to_string(), Some(format!(":{path}"))),
        Side::Rev { rev } => (rev_label(rev), Some(format!("{rev}:{path}"))),
        Side::Empty => ("EMPTY".to_string(), None),
    };
    let mut name = copy_name(path, &label);
    if name == taken {
        name = copy_name(path, &format!("{label}-2"));
    }
    write_copy(dir, &name, &spec.and_then(|s| blob(repo, &s)).unwrap_or_default())
}

/// Opens the diff tool on one file; `old_path` is the left side's name after a rename. Returns once the
/// tool is running.
pub fn diff(repo: &Repo, tools_settings: &ToolsSettings, path: &str, old_path: Option<&str>, left: &Side, right: &Side) -> Result<(), String> {
    let left_path = old_path.filter(|p| !p.is_empty()).unwrap_or(path);
    match plan(tools_settings, Purpose::Diff)? {
        Plan::Git => {
            check_git_tool(repo, &["diff.tool", "merge.tool"], "diff tool")?;
            let mut args: Vec<String> = vec!["difftool".into(), "--no-prompt".into()];
            let mut ok_codes: &[i32] = &[0];
            if *left == Side::Empty && *right == Side::Worktree {
                // git diff leaves untracked files out, so the new file is compared with an empty one outside git.
                let dir = scratch_dir()?;
                let blank = write_copy(&dir, &copy_name(path, "EMPTY"), b"")?;
                args.extend(["--no-index".into(), "--".into(), blank, workdir_file(repo, path).display().to_string()]);
                ok_codes = &[0, 1];
            } else {
                args.extend(difftool_args(&git_side(repo, left), &git_side(repo, right))?);
                args.push("--".into());
                if left_path != path {
                    args.push(left_path.into());
                }
                args.push(path.into());
            }
            let cmd = repo.cmd().args(&args).ok_codes(ok_codes);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(cmd.run().map(|_| ()).map_err(|e| e.to_string()));
            });
            // A tool that fails to start does so at once; one that started keeps running past this.
            match rx.recv_timeout(Duration::from_millis(1500)) {
                Ok(r) => r,
                Err(_) => Ok(()),
            }
        }
        Plan::Run { exe, template, console } => {
            let dir = scratch_dir()?;
            let local = materialize(repo, &dir, left, left_path, "")?;
            let remote = materialize(repo, &dir, right, path, Path::new(&local).file_name().and_then(|n| n.to_str()).unwrap_or(""))?;
            let files = Files { base: String::new(), local, remote, merged: workdir_file(repo, path).display().to_string() };
            let mut child = start(&exe, command_line(&template, &files), console, &repo.workdir.display().to_string(), tools_settings)?;
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Files {
        Files { base: r"C:\t\a.BASE.rs".into(), local: r"C:\t\a.LOCAL.rs".into(), remote: r"C:\t\a.REMOTE.rs".into(), merged: r"C:\my repo\[x]\a.rs".into() }
    }

    fn def(id: &str) -> &'static ToolDef {
        TOOLS.iter().find(|d| d.id == id).unwrap()
    }

    #[test]
    fn merge_command_lines_put_each_file_where_the_tool_wants_it() {
        let f = files();
        assert_eq!(command_line(def("bc").merge.unwrap(), &f), vec![f.local.clone(), f.remote.clone(), f.base.clone(), format!("-mergeoutput={}", f.merged)]);
        assert_eq!(command_line(def("kdiff3").merge.unwrap(), &f), vec!["--auto".into(), f.base.clone(), f.local.clone(), f.remote.clone(), "-o".into(), f.merged.clone()]);
        assert_eq!(command_line(def("meld").merge.unwrap(), &f), vec!["--output".into(), f.merged.clone(), f.local.clone(), f.base.clone(), f.remote.clone()]);
        assert_eq!(command_line(def("p4merge").merge.unwrap(), &f), vec![f.base.clone(), f.local.clone(), f.remote.clone(), f.merged.clone()]);
        assert_eq!(command_line(def("vscode").merge.unwrap(), &f), vec!["--wait".into(), "--merge".into(), f.remote.clone(), f.local.clone(), f.base.clone(), f.merged.clone()]);
        assert_eq!(
            command_line(def("tortoisegitmerge").merge.unwrap(), &f),
            vec![format!("/base:{}", f.base), format!("/mine:{}", f.local), format!("/theirs:{}", f.remote), format!("/merged:{}", f.merged)]
        );
        assert_eq!(command_line(def("idea").merge.unwrap(), &f), vec!["merge".into(), f.local.clone(), f.remote.clone(), f.base.clone(), f.merged.clone()]);
        assert_eq!(command_line(def("vimdiff").merge.unwrap(), &f), vec!["-f".into(), "-d".into(), "-c".into(), "4wincmd w | wincmd J".into(), f.local.clone(), f.base.clone(), f.remote.clone(), f.merged.clone()]);
        assert_eq!(command_line(MERGE_ARGS, &f), vec![f.base.clone(), f.local.clone(), f.remote.clone(), f.merged.clone()]);
    }

    #[test]
    fn diff_command_lines_get_left_then_right() {
        let f = Files { local: r"C:\t\a.INDEX.rs".into(), remote: r"C:\my repo\a.rs".into(), ..Files::default() };
        for t in TOOLS.iter().filter(|t| t.diff.is_some()) {
            let line = command_line(t.diff.unwrap(), &f);
            let (l, r) = (line.iter().position(|a| a.ends_with(&f.local)), line.iter().position(|a| a.ends_with(&f.remote)));
            assert!(matches!((l, r), (Some(l), Some(r)) if l < r), "{}: {line:?}", t.id);
        }
        assert_eq!(command_line(DIFF_ARGS, &f), vec![f.local.clone(), f.remote.clone()]);
        assert_eq!(command_line(def("winmerge").diff.unwrap(), &f), vec!["-u".to_string(), "-e".into(), f.local.clone(), f.remote.clone()]);
    }

    #[test]
    fn every_merge_template_uses_all_four_files() {
        for t in TOOLS.iter().filter(|t| t.merge.is_some()) {
            let m = t.merge.unwrap();
            assert!(["$BASE", "$LOCAL", "$REMOTE", "$MERGED"].iter().all(|p| m.contains(p)), "{}", t.id);
        }
        for t in TOOLS {
            assert!(t.merge.is_some() || t.diff.is_some(), "{} does nothing", t.id);
            assert!(t.windows || t.linux, "{} runs nowhere", t.id);
        }
        let mut ids: Vec<_> = TOOLS.iter().map(|t| t.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), TOOLS.len(), "ids are unique");
    }

    #[test]
    fn the_lists_offer_only_what_each_purpose_can_use() {
        let merge = detect(Purpose::Merge);
        let diff = detect(Purpose::Diff);
        assert!(merge.iter().any(|t| t.id == "smerge") && !diff.iter().any(|t| t.id == "smerge"));
        assert!(merge.iter().chain(&diff).all(|t| t.found == t.path.is_some() && !t.args.is_empty()));
        assert_eq!(merge.iter().any(|t| t.id == "winmerge"), cfg!(windows));
    }

    fn tools_with(merge: CompareTool, diff: CompareTool) -> ToolsSettings {
        ToolsSettings { merge_tool: merge, diff_tool: diff, ..ToolsSettings::default() }
    }

    fn tool(kind: &str, name: &str, path: &str, args: &str) -> CompareTool {
        CompareTool { kind: kind.into(), name: name.into(), path: path.into(), args: args.into() }
    }

    #[test]
    fn choices_resolve_to_git_or_a_program() {
        let defaults = ToolsSettings::default();
        assert_eq!(plan(&defaults, Purpose::Merge), Ok(Plan::Git));
        assert_eq!(plan(&defaults, Purpose::Diff), Ok(Plan::Git), "the diff tool follows the merge tool");

        let none = tools_with(tool(TOOL_NONE, "", "", ""), tool(TOOL_USE_MERGE, "", "", ""));
        assert_eq!(plan(&none, Purpose::Merge).unwrap_err(), NO_MERGE_TOOL);
        assert_eq!(plan(&none, Purpose::Diff).unwrap_err(), NO_DIFF_TOOL);

        let missing = tools_with(tool(TOOL_CUSTOM, "", r"C:\definitely\not\here.exe", ""), tool(TOOL_CUSTOM, "", "", ""));
        assert!(plan(&missing, Purpose::Merge).unwrap_err().contains("was not found"));
        assert!(plan(&missing, Purpose::Diff).unwrap_err().contains("Set the tool's executable"));

        let unknown = tools_with(tool(TOOL_DETECTED, "no-such-tool", "", ""), tool(TOOL_GIT_CONFIG, "", "", ""));
        assert!(plan(&unknown, Purpose::Merge).unwrap_err().contains("not a known tool"));
        assert_eq!(plan(&unknown, Purpose::Diff), Ok(Plan::Git));
    }

    #[test]
    fn a_custom_program_gets_its_own_arguments_or_the_default() {
        let exe = std::env::current_exe().unwrap();
        let exe_s = exe.display().to_string();
        let merge_args = r#"-m "$MERGED" "$LOCAL" "$REMOTE""#;
        let t = tools_with(tool(TOOL_CUSTOM, "", &exe_s, merge_args), tool(TOOL_USE_MERGE, "", "", "ignored"));
        assert_eq!(plan(&t, Purpose::Merge), Ok(Plan::Run { exe: exe.clone(), template: merge_args.into(), console: false }));
        assert_eq!(plan(&t, Purpose::Diff), Ok(Plan::Run { exe: exe.clone(), template: DIFF_ARGS.into(), console: false }), "merge arguments do not fit a diff");
        let t = tools_with(tool(TOOL_CUSTOM, "", &exe_s, ""), tool(TOOL_CUSTOM, "", &exe_s, " "));
        assert_eq!(plan(&t, Purpose::Merge), Ok(Plan::Run { exe: exe.clone(), template: MERGE_ARGS.into(), console: false }));
        assert_eq!(plan(&t, Purpose::Diff), Ok(Plan::Run { exe, template: DIFF_ARGS.into(), console: false }));
    }

    #[test]
    fn a_merge_only_tool_cannot_stand_in_for_diffs() {
        let t = tools_with(tool(TOOL_DETECTED, "smerge", "", ""), tool(TOOL_USE_MERGE, "", "", ""));
        let e = plan(&t, Purpose::Diff).unwrap_err();
        assert!(e.contains("does not compare two files") || e.contains("not a known tool"), "{e}");
    }

    #[test]
    fn difftool_gets_the_revisions_git_expects() {
        let rev = |r: &str| Side::Rev { rev: r.into() };
        assert_eq!(difftool_args(&Side::Index, &Side::Worktree).unwrap(), Vec::<String>::new());
        assert_eq!(difftool_args(&rev("HEAD"), &Side::Index).unwrap(), vec!["--cached", "HEAD"]);
        assert_eq!(difftool_args(&rev("abc^"), &rev("abc")).unwrap(), vec!["abc^", "abc"]);
        assert_eq!(difftool_args(&rev("HEAD"), &Side::Worktree).unwrap(), vec!["HEAD"]);
        assert!(difftool_args(&Side::Worktree, &Side::Index).is_err());
        assert_eq!(difftool_args(&Side::Empty, &rev("abc")).unwrap(), vec![EMPTY_TREE, "abc"]);
    }

    #[test]
    fn copies_keep_their_extension_and_a_readable_label() {
        assert_eq!(copy_name("src/main.rs", "BASE"), "main.BASE.rs");
        assert_eq!(copy_name(".gitignore", "LOCAL"), ".gitignore.LOCAL");
        assert_eq!(copy_name("Makefile", "REMOTE"), "Makefile.REMOTE");
        assert_eq!(copy_name("a.tar.gz", "INDEX"), "a.tar.INDEX.gz");
        assert_eq!(rev_label("0123456789abcdef0123456789abcdef01234567^"), "0123456789^");
        assert_eq!(rev_label("HEAD"), "HEAD");
        assert_eq!(rev_label("refs/heads/main"), "refs_heads_main");
    }

    #[test]
    fn a_resolution_is_a_changed_file_without_markers() {
        let conflicted = b"a\n<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> other\n".as_slice();
        assert!(has_markers(conflicted));
        assert!(!has_markers(b"a\nx\ny\n// <<<<<<< not at the start\n"));
        assert!(counts_as_resolved(Some(conflicted), Some(b"a\nx\n")));
        assert!(!counts_as_resolved(Some(conflicted), Some(conflicted)), "closed without saving");
        assert!(!counts_as_resolved(Some(conflicted), Some(b"a\n<<<<<<< HEAD\nx\n")), "saved half done");
        assert!(!counts_as_resolved(Some(b"bin"), Some(b"bin")));
        assert!(!counts_as_resolved(Some(conflicted), None));
        assert!(counts_as_resolved(None, Some(b"new")));
    }

    /// A scratch repository with `a.txt` conflicted between "ours" and "theirs".
    #[cfg(windows)]
    fn conflicted_repo(name: &str) -> (PathBuf, Repo) {
        let git = std::sync::Arc::new(berserker_core::git::Git::locate(None).unwrap());
        let dir = std::env::temp_dir().join(format!("gb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let run = |args: &[&str]| {
            let mut c = std::process::Command::new(git.exe());
            c.args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"]).args(args).current_dir(&dir);
            c.output().unwrap()
        };
        let write = |text: &str| std::fs::write(dir.join("a.txt"), text).unwrap();
        run(&["init", "-q", "-b", "main"]);
        write("base\n");
        run(&["add", "a.txt"]);
        run(&["commit", "-q", "-m", "base"]);
        run(&["checkout", "-q", "-b", "other"]);
        write("theirs\n");
        run(&["commit", "-q", "-am", "theirs"]);
        run(&["checkout", "-q", "main"]);
        write("ours\n");
        run(&["commit", "-q", "-am", "ours"]);
        assert!(!run(&["merge", "-q", "other"]).status.success(), "the merge conflicts");
        let repo = Repo::open(git, &dir).unwrap();
        (dir, repo)
    }

    #[cfg(windows)]
    #[test]
    fn a_custom_tool_runs_on_a_real_conflict_and_only_a_saved_resolution_is_staged() {
        let (dir, repo) = conflicted_repo("mergetool");
        let unmerged = |r: &Repo| !r.cmd().args(["ls-files", "-u"]).quiet().run().unwrap().stdout.is_empty();
        let with = |args: &str| tools_with(tool(TOOL_CUSTOM, "", "cmd", args), tool(TOOL_USE_MERGE, "", "", ""));

        let closed = merge(&repo, &with("/c exit 0"), "a.txt").unwrap();
        assert!(!closed.resolved && closed.message.contains("conflict markers"), "{closed:?}");
        assert!(unmerged(&repo));

        let saved = merge(&repo, &with(r#"/c copy /y "$REMOTE" "$MERGED" >nul"#), "a.txt").unwrap();
        assert!(saved.resolved, "{saved:?}");
        assert!(!unmerged(&repo));
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "theirs\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// git config's diff tool on a new file, a file in a repository with no commits and a root commit:
    /// each opens with an empty left side instead of nothing or a bad revision.
    #[test]
    fn the_git_config_diff_tool_opens_new_files_and_root_commits() {
        let git = std::sync::Arc::new(berserker_core::git::Git::locate(None).unwrap());
        let base = std::env::temp_dir().join(format!("gb-difftool-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("repo");
        std::fs::create_dir_all(&dir).unwrap();
        let run = |args: &[&str]| {
            let mut c = std::process::Command::new(git.exe());
            c.args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"]).args(args).current_dir(&dir);
            let out = c.output().unwrap();
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        };
        let out = base.display().to_string().replace('\\', "/");
        run(&["init", "-q", "-b", "main"]);
        run(&["config", "core.autocrlf", "false"]);
        run(&["config", "diff.tool", "fake"]);
        run(&["config", "difftool.fake.cmd", &format!(r#"cat "$LOCAL" > '{out}/left.out'; cat "$REMOTE" > '{out}/right.out'"#)]);
        let repo = Repo::open(git.clone(), &dir).unwrap();
        let defaults = ToolsSettings::default();
        let sides = |left: Side, right: Side, path: &str| -> (String, String) {
            let (l, r) = (base.join("left.out"), base.join("right.out"));
            let _ = (std::fs::remove_file(&l), std::fs::remove_file(&r));
            diff(&repo, &defaults, path, None, &left, &right).unwrap();
            let start = std::time::Instant::now();
            while !(l.exists() && r.exists()) && start.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(50));
            }
            std::thread::sleep(Duration::from_millis(100));
            (std::fs::read_to_string(&l).unwrap_or_else(|_| "(tool not run)".into()), std::fs::read_to_string(&r).unwrap_or_else(|_| "(tool not run)".into()))
        };
        let head = || Side::Rev { rev: "HEAD".into() };

        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        std::fs::write(dir.join("new.txt"), "new\n").unwrap();
        run(&["add", "a.txt"]);
        assert_eq!(sides(head(), Side::Index, "a.txt"), ("".into(), "one\n".into()), "staged before the first commit");
        assert_eq!(sides(Side::Empty, Side::Worktree, "new.txt"), ("".into(), "new\n".into()), "untracked before the first commit");

        run(&["commit", "-q", "-m", "root"]);
        let root = String::from_utf8(std::process::Command::new(git.exe()).args(["rev-parse", "HEAD"]).current_dir(&dir).output().unwrap().stdout).unwrap().trim().to_string();
        assert_eq!(sides(Side::Rev { rev: format!("{root}^") }, Side::Rev { rev: root.clone() }, "a.txt"), ("".into(), "one\n".into()), "the root commit");
        assert_eq!(sides(Side::Empty, Side::Worktree, "new.txt"), ("".into(), "new\n".into()), "untracked");

        let bad = diff(&repo, &defaults, "a.txt", None, &Side::Rev { rev: "no-such-branch^".into() }, &head());
        assert!(bad.is_err(), "a name that resolves to nothing still fails");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn git_configured_terminal_tools_are_refused() {
        assert!(needs_terminal("vimdiff") && needs_terminal("nvimdiff3") && needs_terminal("emerge"));
        assert!(!needs_terminal("gvimdiff") && !needs_terminal("bc") && !needs_terminal("meld"));
    }
}
