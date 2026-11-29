//! `berserk`: GitBerserker's engine on the command line, JSON in and out.
//!
//! Built so a coding agent (or any script) can drive the same engines the app uses: list the composer
//! units, hand back a plan, predict conflicts, read conflicts and write resolutions, plan and run an
//! interactive rebase, undo. See docs/AGENT-SEAM.md for the contracts.

use berserker_core::{compose, conflict, log, predict, rebase_i, stage, status, themes, undo, Error, Git, Repo};
use serde::Serialize;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

const USAGE: &str = "berserk <command> [--repo PATH] [options]

commands:
  doctor                         git location/version and checks
  status                         working tree status
  log [-n N]                     recent commits
  units [--untracked]            composer snapshot: token + numbered units
  compose --plan FILE|- [--dry-run]
                                 build commits from a plan (see docs/AGENT-SEAM.md)
  predict [--target REF]... [--no-wip]
                                 test-merge against other branches
  conflicts                      conflicted files with their three-way chunks
  resolve --path P (--file F|-) | --path P --choice ours|theirs|keep|delete
                                 write a resolution and stage it
  rebase-plan --base REV|--root  commits that an interactive rebase would replay
  rebase (--base REV|--root) --steps FILE|-
                                 run an interactive rebase
  undo [--list]                  undo GitBerserker's last action, or list the journal
  stage --path P [--path P]...   stage files; unstage --path P... takes them out again
  open [--commit REV] [--diff PATH]
                                 show the repository in GitBerserker (a running window is reused)
  propose-commit (--message TEXT | --file FILE | -)
                                 offer a commit message in GitBerserker's commit box; the user commits
  themes [--resolve ID]          UI themes (shipped and the themes folder), or one theme's CSS variables

All output is JSON. Exit code 0 = ok, 1 = error ({\"error\": ...}), 2 = usage.";

struct Args {
    cmd: String,
    repo: PathBuf,
    rest: Vec<String>,
}

impl Args {
    fn flag(&self, name: &str) -> bool {
        self.rest.iter().any(|a| a == name)
    }
    fn value(&self, name: &str) -> Option<String> {
        self.rest.iter().position(|a| a == name).and_then(|i| self.rest.get(i + 1)).cloned()
    }
    fn values(&self, name: &str) -> Vec<String> {
        self.rest.iter().enumerate().filter(|(_, a)| *a == name).filter_map(|(i, _)| self.rest.get(i + 1).cloned()).collect()
    }
}

fn parse_args() -> Option<Args> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next()?;
    let mut repo = std::env::current_dir().ok()?;
    let mut rest = Vec::new();
    while let Some(a) = it.next() {
        if a == "--repo" {
            repo = PathBuf::from(it.next()?);
        } else {
            rest.push(a);
        }
    }
    Some(Args { cmd, repo, rest })
}

fn read_input(spec: &str) -> berserker_core::Result<String> {
    if spec == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s)?;
        Ok(s)
    } else {
        Ok(std::fs::read_to_string(spec)?)
    }
}

/// GitBerserker itself: `GITBERSERKER_APP`, next to this program, or where the installer puts it.
fn find_app() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("GITBERSERKER_APP").map(PathBuf::from) {
        return p.is_file().then_some(p);
    }
    let name = if cfg!(windows) { "GitBerserker.exe" } else { "GitBerserker" };
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        candidates.push(dir.join(name));
    }
    for var in ["LOCALAPPDATA", "ProgramFiles"] {
        if let Some(base) = std::env::var_os(var) {
            candidates.push(PathBuf::from(base).join("GitBerserker").join(name));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Starts GitBerserker with `args`; a window that is already open takes them over.
fn launch(args: &[String]) -> berserker_core::Result<PathBuf> {
    let app = find_app().ok_or_else(|| Error::msg("GitBerserker was not found; set GITBERSERKER_APP to its program"))?;
    std::process::Command::new(&app).args(args).spawn().map_err(|e| Error::msg(format!("could not start {}: {e}", app.display())))?;
    Ok(app)
}

/// A path as the repository sees it: absolute or relative to here, inside the working tree.
fn repo_path(repo: &Repo, given: &str) -> berserker_core::Result<String> {
    repo_relative(&repo.workdir, &std::env::current_dir()?, given)
}

/// `.` and `..` resolved by name alone, since a deleted file has no path on disk to resolve.
fn lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn repo_relative(workdir: &Path, cwd: &Path, given: &str) -> berserker_core::Result<String> {
    let p = Path::new(given);
    let abs = lexical(&if p.is_absolute() { p.to_path_buf() } else { cwd.join(p) });
    let rel = match abs.strip_prefix(lexical(workdir)) {
        Ok(r) if r.as_os_str().is_empty() => ".".to_string(),
        Ok(r) => r.to_string_lossy().into_owned(),
        Err(_) => given.to_string(),
    };
    let rel = rel.replace('\\', "/");
    if rel.starts_with('/') || rel.split('/').any(|s| s == "..") {
        return Err(Error::msg(format!("{given} is not inside the repository")));
    }
    Ok(rel)
}

fn print<T: Serialize>(v: &T) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_else(|e| format!("{{\"error\":\"{e}\"}}")));
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Doctor {
    git: berserker_core::git::GitInfo,
    minimum: String,
    repo: Option<berserker_core::repo::RepoInfo>,
    repo_error: Option<String>,
    telemetry: &'static str,
}

fn run_themes(a: &Args) -> berserker_core::Result<()> {
    let config = themes::default_config_dir().ok_or_else(|| Error::msg("cannot work out the config folder; set GITBERSERKER_CONFIG_DIR"))?;
    let env = themes::ThemeEnv::new(&config);
    match a.value("--resolve") {
        Some(id) => print(&themes::resolve(&env, &id)?),
        None => print(&themes::list(&env)),
    }
    Ok(())
}

fn run(a: &Args) -> berserker_core::Result<()> {
    if a.cmd == "themes" {
        return run_themes(a);
    }
    let git = Arc::new(Git::locate(std::env::var_os("GITBERSERKER_GIT").map(PathBuf::from).as_deref())?);
    let open = || Repo::open(git.clone(), &a.repo);
    match a.cmd.as_str() {
        "doctor" => {
            let (repo, repo_error) = match open().and_then(|r| r.info()) {
                Ok(i) => (Some(i), None),
                Err(e) => (None, Some(e.to_string())),
            };
            let m = berserker_core::git::MIN_VERSION;
            print(&Doctor { git: git.info.clone(), minimum: format!("{}.{}.{}", m.0, m.1, m.2), repo, repo_error, telemetry: "none" });
        }
        "status" => print(&status::status(&open()?)?),
        "log" => {
            let n = a.value("-n").and_then(|v| v.parse().ok()).unwrap_or(30);
            let (commits, more) = log::log(&open()?, &log::LogQuery { limit: n, include_remotes: true, include_tags: true, ..Default::default() })?;
            print(&serde_json::json!({ "commits": commits, "more": more }));
        }
        "units" => print(&compose::snapshot(&open()?, a.flag("--untracked"))?),
        "compose" => {
            let repo = open()?;
            let plan: compose::ComposePlan = serde_json::from_str(&read_input(&a.value("--plan").ok_or_else(|| Error::msg("--plan FILE|- is required"))?)?)?;
            if a.flag("--dry-run") {
                let include_untracked = plan.token.split_once(':').map(|(_, w)| w.to_string()) != Some(undo::worktree_tree(&repo, &undo::WipScope::Tracked)?);
                let snap = compose::snapshot(&repo, include_untracked)?;
                let commits = compose::build(&repo, &snap, &plan)?;
                print(&serde_json::json!({ "dryRun": true, "commits": commits, "note": "objects written, no ref moved" }));
            } else {
                print(&compose::apply(&repo, &plan)?);
            }
        }
        "predict" => {
            let opts = predict::PredictOptions { include_wip: !a.flag("--no-wip"), targets: a.values("--target"), ..Default::default() };
            print(&predict::predict(&open()?, &opts)?);
        }
        "conflicts" => {
            let repo = open()?;
            let st = status::status(&repo)?;
            let files: Vec<conflict::ConflictFile> = st.conflicted.iter().map(|c| conflict::load(&repo, &c.path, &c.code)).collect::<berserker_core::Result<_>>()?;
            print(&serde_json::json!({ "state": repo.state(), "files": files }));
        }
        "resolve" => {
            let repo = open()?;
            let path = a.value("--path").ok_or_else(|| Error::msg("--path is required"))?;
            if let Some(choice) = a.value("--choice") {
                let c = match choice.as_str() {
                    "ours" => conflict::WholeFileChoice::Ours,
                    "theirs" => conflict::WholeFileChoice::Theirs,
                    "keep" => conflict::WholeFileChoice::Keep,
                    "delete" => conflict::WholeFileChoice::Delete,
                    other => return Err(Error::msg(format!("unknown choice {other}"))),
                };
                conflict::resolve_whole(&repo, &path, c)?;
            } else {
                let text = read_input(&a.value("--file").ok_or_else(|| Error::msg("--file FILE|- or --choice is required"))?)?;
                let code = status::status(&repo)?.conflicted.iter().find(|c| c.path == path).map(|c| c.code.clone()).ok_or_else(|| Error::msg(format!("{path} is not conflicted")))?;
                let cf = conflict::load(&repo, &path, &code)?;
                conflict::resolve_with_text(&repo, &path, &text, &cf.eol, cf.final_newline)?;
            }
            print(&serde_json::json!({ "resolved": path }));
        }
        "rebase-plan" => {
            let base = if a.flag("--root") { None } else { Some(a.value("--base").ok_or_else(|| Error::msg("--base REV or --root is required"))?) };
            print(&rebase_i::plan(&open()?, base.as_deref())?);
        }
        "rebase" => {
            let base = if a.flag("--root") { None } else { Some(a.value("--base").ok_or_else(|| Error::msg("--base REV or --root is required"))?) };
            let steps: Vec<rebase_i::Step> = serde_json::from_str(&read_input(&a.value("--steps").ok_or_else(|| Error::msg("--steps FILE|- is required"))?)?)?;
            print(&rebase_i::run(&open()?, base.as_deref(), &steps)?);
        }
        "undo" => {
            let repo = open()?;
            if a.flag("--list") {
                print(&undo::state(&repo)?);
            } else {
                let id = undo::state(&repo)?.undo_id.ok_or_else(|| Error::msg("nothing to undo"))?;
                print(&undo::undo(&repo, &id)?);
            }
        }
        "stage" | "unstage" => {
            let repo = open()?;
            let paths = a.values("--path").iter().map(|p| repo_path(&repo, p)).collect::<berserker_core::Result<Vec<_>>>()?;
            if paths.is_empty() {
                return Err(Error::msg("give at least one --path"));
            }
            if a.cmd == "stage" {
                stage::stage_paths(&repo, &paths)?;
            } else {
                stage::unstage_paths(&repo, &paths)?;
            }
            print(&status::status(&repo)?);
        }
        "open" => {
            let repo = open()?;
            let mut args = vec!["--repo".to_string(), repo.workdir.display().to_string()];
            if let Some(rev) = a.value("--commit") {
                let out = repo.cmd().args(["rev-parse", "--verify", "--end-of-options", &format!("{rev}^{{commit}}")]).read_only().quiet().run()?;
                args.extend(["--commit".to_string(), out.text().trim().to_string()]);
            }
            if let Some(p) = a.value("--diff") {
                args.extend(["--diff".to_string(), repo_path(&repo, &p)?]);
            }
            let app = launch(&args)?;
            print(&serde_json::json!({ "opened": repo.workdir, "app": app }));
        }
        "propose-commit" => {
            let repo = open()?;
            let text = match (a.value("--message"), a.value("--file")) {
                (Some(m), _) => m,
                (None, Some(f)) => read_input(&f)?,
                (None, None) if a.flag("-") => read_input("-")?,
                _ => return Err(Error::msg("give --message TEXT, --file FILE, or - for stdin")),
            };
            if text.trim().is_empty() {
                return Err(Error::msg("the message is empty"));
            }
            if text.trim().len() as u64 > berserker_core::PROPOSAL_MAX_BYTES {
                return Err(Error::msg(format!("the message is longer than {} KiB, the most GitBerserker takes", berserker_core::PROPOSAL_MAX_BYTES / 1024)));
            }
            let dir = std::env::temp_dir().join("gitberserker-proposals");
            std::fs::create_dir_all(&dir)?;
            let file = dir.join(format!("{}.txt", undo::new_id()));
            std::fs::write(&file, text.trim())?;
            let app = launch(&["--repo".to_string(), repo.workdir.display().to_string(), "--propose-message-file".to_string(), file.display().to_string()])?;
            print(&serde_json::json!({ "proposed": true, "app": app }));
        }
        "help" | "--help" | "-h" => println!("{USAGE}"),
        other => return Err(Error::msg(format!("unknown command {other}\n\n{USAGE}"))),
    }
    Ok(())
}

fn main() -> ExitCode {
    let Some(args) = parse_args() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            print(&serde_json::json!({ "error": e.to_string(), "kind": e.kind(), "stderr": e.stderr() }));
            ExitCode::from(1)
        }
    }
}
