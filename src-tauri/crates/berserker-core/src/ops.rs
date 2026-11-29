use crate::error::{Error, Result};
use crate::git::CancelToken;
use crate::repo::Repo;
use crate::undo::{self, WipScope};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub phase: String,
    pub percent: Option<u8>,
    pub text: String,
}

pub fn parse_progress(line: &str) -> Progress {
    let text = line.trim().to_string();
    let body = text.strip_prefix("remote: ").unwrap_or(&text);
    let (phase, rest) = match body.split_once(':') {
        Some((p, r)) => (p.trim().to_string(), r),
        None => (String::new(), body),
    };
    let percent = rest.split_whitespace().find_map(|w| w.strip_suffix('%')).and_then(|n| n.parse::<u8>().ok());
    Progress { phase, percent, text }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpOutcome {
    /// The operation stopped with conflicts the user has to resolve.
    pub conflicts: bool,
    pub message: String,
}

impl OpOutcome {
    fn ok(message: impl Into<String>) -> Self {
        OpOutcome { conflicts: false, message: message.into() }
    }
}

fn message_file(repo: &Repo, message: &str) -> Result<std::path::PathBuf> {
    let p = repo.data_dir()?.join(format!("msg-{}.txt", undo::new_id()));
    std::fs::write(&p, message.as_bytes())?;
    Ok(p)
}

pub fn validate_branch_name(repo: &Repo, name: &str) -> Result<()> {
    let out = repo.cmd().args(["check-ref-format", "--branch", name]).ok_codes(&[0, 1, 128]).read_only().quiet().run()?;
    if out.code != 0 {
        return Err(Error::msg(format!("\"{name}\" is not a valid branch name")));
    }
    Ok(())
}

// ---------------------------------------------------------------- commit

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CommitOptions {
    pub message: String,
    #[serde(default)]
    pub amend: bool,
    #[serde(default)]
    pub sign_off: bool,
    #[serde(default)]
    pub no_verify: bool,
    #[serde(default)]
    pub allow_empty: bool,
    /// Drop `#` comment lines, as a commit template's instructions usually are.
    #[serde(default)]
    pub strip_comments: bool,
}

pub fn commit(repo: &Repo, o: &CommitOptions) -> Result<String> {
    if o.message.trim().is_empty() {
        return Err(Error::msg("commit message is empty"));
    }
    let file = message_file(repo, &o.message)?;
    let first = o.message.lines().next().unwrap_or("").to_string();
    let label = if o.amend { format!("Amend \"{first}\"") } else { format!("Commit \"{first}\"") };
    let result = undo::journaled(repo, if o.amend { "amend" } else { "commit" }, &label, WipScope::None, || {
        let cleanup = if o.strip_comments { "--cleanup=strip" } else { "--cleanup=whitespace" };
        let mut cmd = repo.cmd().args(["commit", cleanup, "-F"]).arg(&file);
        if o.amend {
            cmd = cmd.arg("--amend");
        }
        if o.sign_off {
            cmd = cmd.arg("--signoff");
        }
        if o.no_verify {
            cmd = cmd.arg("--no-verify");
        }
        if o.allow_empty {
            cmd = cmd.arg("--allow-empty");
        }
        cmd.run()?;
        Ok(repo.rev_parse("HEAD")?.unwrap_or_default())
    });
    let _ = std::fs::remove_file(&file);
    result
}

/// The template file the Commit preferences edit, shared by the repository's worktrees.
const TEMPLATE_FILE: &str = "berserker-commit-template.txt";

fn our_template(repo: &Repo) -> std::path::PathBuf {
    repo.common_dir.join(TEMPLATE_FILE)
}

fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    let norm = |p: &std::path::Path| p.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    norm(a) == norm(b)
}

/// The text of the commit template git would use (this repository's, else the global one).
pub fn commit_template(repo: &Repo) -> Result<Option<String>> {
    let out = repo.cmd().args(["config", "--path", "--get", "commit.template"]).ok_codes(&[0, 1]).read_only().quiet().run()?;
    if out.code != 0 {
        return Ok(None);
    }
    let p = std::path::PathBuf::from(out.line());
    let p = if p.is_absolute() { p } else { repo.workdir.join(p) };
    Ok(std::fs::read_to_string(p).ok().map(|t| t.replace("\r\n", "\n")))
}

/// Saves the template for this repository in its own file and points the local `commit.template` at it.
/// Empty text removes that file and the setting, so a global template applies again.
pub fn set_commit_template(repo: &Repo, text: &str) -> Result<()> {
    let ours = our_template(repo);
    let local = repo.cmd().args(["config", "--local", "--path", "--get", "commit.template"]).ok_codes(&[0, 1]).read_only().quiet().run()?;
    let points_here = local.code == 0 && same_file(std::path::Path::new(&local.line()), &ours);
    if text.trim().is_empty() {
        if points_here {
            repo.cmd().args(["config", "--local", "--unset", "commit.template"]).ok_codes(&[0, 5]).run()?;
        }
        let _ = std::fs::remove_file(&ours);
        return Ok(());
    }
    std::fs::write(&ours, format!("{}\n", text.trim_end()))?;
    if !points_here {
        repo.cmd().args(["config", "--local", "commit.template", &ours.to_string_lossy().replace('\\', "/")]).run()?;
    }
    Ok(())
}

// ---------------------------------------------------------------- branches

pub fn create_branch(repo: &Repo, name: &str, start: &str, checkout: bool) -> Result<()> {
    validate_branch_name(repo, name)?;
    let label = format!("Create branch {name}");
    undo::journaled(repo, "branch-create", &label, WipScope::None, || {
        if checkout {
            repo.cmd().args(["switch", "--quiet", "--no-track", "-c", name, start]).run()?;
        } else {
            repo.cmd().args(["branch", "--no-track", "--", name, start]).run()?;
        }
        Ok(())
    })
}

pub fn delete_branch(repo: &Repo, name: &str, force: bool) -> Result<()> {
    undo::journaled(repo, "branch-delete", &format!("Delete branch {name}"), WipScope::None, || {
        repo.cmd().args(["branch", if force { "-D" } else { "-d" }, "--", name]).run()?;
        Ok(())
    })
}

pub fn rename_branch(repo: &Repo, old: &str, new: &str) -> Result<()> {
    validate_branch_name(repo, new)?;
    undo::journaled(repo, "branch-rename", &format!("Rename branch {old} → {new}"), WipScope::None, || {
        repo.cmd().args(["branch", "-m", "--", old, new]).run()?;
        Ok(())
    })
}

pub fn set_upstream(repo: &Repo, branch: &str, upstream: Option<&str>) -> Result<()> {
    match upstream {
        Some(u) => repo.cmd().args(["branch", &format!("--set-upstream-to={u}"), "--", branch]).run()?,
        None => repo.cmd().args(["branch", "--unset-upstream", "--", branch]).run()?,
    };
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "kind")]
pub enum CheckoutTarget {
    Branch { name: String },
    /// `origin/feature` → creates or reuses a tracking branch.
    Remote { name: String, local_name: Option<String> },
    Detached { rev: String },
}

pub fn checkout(repo: &Repo, target: &CheckoutTarget) -> Result<()> {
    let label = match target {
        CheckoutTarget::Branch { name } => format!("Checkout {name}"),
        CheckoutTarget::Remote { name, .. } => format!("Checkout {name}"),
        CheckoutTarget::Detached { rev } => format!("Checkout {}", &rev[..rev.len().min(10)]),
    };
    undo::journaled(repo, "checkout", &label, WipScope::None, || {
        match target {
            CheckoutTarget::Branch { name } => {
                repo.cmd().args(["switch", "--quiet", name]).run()?;
            }
            CheckoutTarget::Remote { name, local_name } => {
                let local = local_name.clone().unwrap_or_else(|| name.split_once('/').map(|(_, b)| b.to_string()).unwrap_or_else(|| name.clone()));
                if repo.rev_parse(&format!("refs/heads/{local}"))?.is_some() {
                    repo.cmd().args(["switch", "--quiet", &local]).run()?;
                } else {
                    validate_branch_name(repo, &local)?;
                    repo.cmd().args(["switch", "--quiet", "-c", &local, "--track", name]).run()?;
                }
            }
            CheckoutTarget::Detached { rev } => {
                repo.cmd().args(["switch", "--quiet", "--detach", rev]).run()?;
            }
        }
        Ok(())
    })
}

// ---------------------------------------------------------------- merge / rebase / pick / revert / reset

#[derive(Debug, Clone, Copy, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum FfMode {
    #[default]
    Auto,
    FfOnly,
    NoFf,
    Squash,
}

pub(crate) fn conflicted_outcome(repo: &Repo, err: Error, what: &str) -> Result<OpOutcome> {
    let conflicts = !crate::status::status(repo)?.conflicted.is_empty();
    if conflicts {
        Ok(OpOutcome { conflicts: true, message: format!("{what} stopped with conflicts") })
    } else {
        Err(err)
    }
}

pub fn merge(repo: &Repo, target: &str, mode: FfMode) -> Result<OpOutcome> {
    undo::journaled(repo, "merge", &format!("Merge {target}"), WipScope::None, || {
        let mut cmd = repo.cmd().args(["merge", "--no-edit"]);
        cmd = match mode {
            FfMode::Auto => cmd,
            FfMode::FfOnly => cmd.arg("--ff-only"),
            FfMode::NoFf => cmd.arg("--no-ff"),
            FfMode::Squash => cmd.arg("--squash"),
        };
        match cmd.args(["--end-of-options", target]).run() {
            Ok(o) => Ok(OpOutcome::ok(o.text().lines().last().unwrap_or("Merged").to_string())),
            Err(e) => conflicted_outcome(repo, e, "Merge"),
        }
    })
}

pub fn rebase(repo: &Repo, onto: &str, autostash: bool) -> Result<OpOutcome> {
    undo::journaled(repo, "rebase", &format!("Rebase onto {onto}"), WipScope::None, || {
        let mut cmd = repo.cmd().arg("rebase");
        if autostash {
            cmd = cmd.arg("--autostash");
        }
        match cmd.args(["--end-of-options", onto]).run() {
            Ok(_) => Ok(OpOutcome::ok(format!("Rebased onto {onto}"))),
            Err(e) => conflicted_outcome(repo, e, "Rebase"),
        }
    })
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Sequencer {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum SequencerAction {
    Continue,
    Abort,
    Skip,
}

pub fn sequencer(repo: &Repo, which: Sequencer, action: SequencerAction) -> Result<OpOutcome> {
    let verb = match which {
        Sequencer::Merge => "merge",
        Sequencer::Rebase => "rebase",
        Sequencer::CherryPick => "cherry-pick",
        Sequencer::Revert => "revert",
    };
    let flag = match action {
        SequencerAction::Continue => "--continue",
        SequencerAction::Abort => "--abort",
        SequencerAction::Skip => "--skip",
    };
    if which == Sequencer::Merge && action == SequencerAction::Skip {
        return Err(Error::msg("a merge cannot be skipped"));
    }
    let label = format!("{} {}", verb, flag.trim_start_matches("--"));
    undo::journaled(repo, verb, &label, WipScope::None, || match repo.cmd().args([verb, flag]).run() {
        Ok(_) => Ok(OpOutcome::ok(label.clone())),
        Err(e) if action != SequencerAction::Abort => conflicted_outcome(repo, e, verb),
        Err(e) => Err(e),
    })
}

pub fn cherry_pick(repo: &Repo, shas: &[String], no_commit: bool) -> Result<OpOutcome> {
    let label = if shas.len() == 1 { format!("Cherry-pick {}", &shas[0][..shas[0].len().min(10)]) } else { format!("Cherry-pick {} commits", shas.len()) };
    undo::journaled(repo, "cherry-pick", &label, WipScope::None, || {
        let mut cmd = repo.cmd().arg("cherry-pick");
        if no_commit {
            cmd = cmd.arg("--no-commit");
        }
        // Merge commits need a mainline; picking the first parent's diff matches the graph's view.
        for s in shas {
            let parents = repo.cmd().args(["rev-list", "--parents", "-n", "1", s]).read_only().quiet().run()?.line();
            if parents.split_whitespace().count() > 2 {
                cmd = cmd.args(["-m", "1"]);
                break;
            }
        }
        match cmd.arg("--end-of-options").args(shas).run() {
            Ok(_) => Ok(OpOutcome::ok(label.clone())),
            Err(e) => conflicted_outcome(repo, e, "Cherry-pick"),
        }
    })
}

pub fn revert(repo: &Repo, sha: &str, no_commit: bool) -> Result<OpOutcome> {
    let label = format!("Revert {}", &sha[..sha.len().min(10)]);
    undo::journaled(repo, "revert", &label, WipScope::None, || {
        let mut cmd = repo.cmd().args(["revert", "--no-edit"]);
        if no_commit {
            cmd = cmd.arg("--no-commit");
        }
        let parents = repo.cmd().args(["rev-list", "--parents", "-n", "1", sha]).read_only().quiet().run()?.line();
        if parents.split_whitespace().count() > 2 {
            cmd = cmd.args(["-m", "1"]);
        }
        match cmd.args(["--end-of-options", sha]).run() {
            Ok(_) => Ok(OpOutcome::ok(label.clone())),
            Err(e) => conflicted_outcome(repo, e, "Revert"),
        }
    })
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum ResetMode {
    Soft,
    Mixed,
    Hard,
    Keep,
}

/// Untracked paths that `reset --hard <target>` would overwrite: files where the target has a file, and files
/// where the target needs a folder. git deletes these without a warning.
fn untracked_in_the_way(repo: &Repo, target: &str) -> Result<Vec<String>> {
    let out = repo
        .cmd()
        .args(["diff-index", "--cached", "--name-only", "-z", "--no-renames", "--diff-filter=D", target, "--"])
        .read_only()
        .quiet()
        .run()?;
    let mut found: Vec<String> = Vec::new();
    for p in out.stdout.split(|c| *c == 0).filter(|s| !s.is_empty()) {
        let p = String::from_utf8_lossy(p).into_owned();
        if repo.workdir.join(&p).symlink_metadata().is_ok() {
            found.push(p);
            continue;
        }
        let mut parent = std::path::Path::new(&p).parent();
        while let Some(dir) = parent.filter(|d| !d.as_os_str().is_empty()) {
            if repo.workdir.join(dir).symlink_metadata().is_ok_and(|m| !m.is_dir()) {
                found.push(dir.to_string_lossy().replace('\\', "/"));
                break;
            }
            parent = dir.parent();
        }
    }
    found.sort();
    found.dedup();
    Ok(found)
}

pub fn reset(repo: &Repo, target: &str, mode: ResetMode) -> Result<()> {
    let (flag, scope) = match mode {
        ResetMode::Soft => ("--soft", WipScope::None),
        ResetMode::Mixed => ("--mixed", WipScope::Tracked),
        ResetMode::Hard => ("--hard", WipScope::TrackedAnd(untracked_in_the_way(repo, target)?)),
        ResetMode::Keep => ("--keep", WipScope::None),
    };
    let label = format!("Reset {} to {}", flag.trim_start_matches("--"), &target[..target.len().min(10)]);
    undo::journaled(repo, "reset", &label, scope, || {
        repo.cmd().args(["reset", "--quiet", flag, target, "--"]).run()?;
        Ok(())
    })
}

// ---------------------------------------------------------------- discard

/// Throw away working-tree changes for these paths (tracked: back to the index; untracked: deleted).
pub fn discard(repo: &Repo, tracked: &[String], untracked: &[String]) -> Result<()> {
    let nested = crate::stage::nested_repos(repo, untracked);
    if !nested.is_empty() {
        return Err(crate::stage::nested_repo_error(&nested));
    }
    let mut all: Vec<String> = tracked.iter().chain(untracked).cloned().collect();
    all.sort();
    all.dedup();
    let label = if all.len() == 1 { format!("Discard changes in {}", all[0]) } else { format!("Discard changes in {} files", all.len()) };
    undo::journaled(repo, "discard", &label, WipScope::Paths(all), || {
        crate::stage::discard_worktree(repo, tracked)?;
        crate::stage::delete_untracked(repo, untracked)?;
        Ok(())
    })
}

/// Discard staged and unstaged changes of every file, and delete untracked files. Untracked folders that hold
/// another repository are kept; they are returned.
pub fn discard_all(repo: &Repo) -> Result<Vec<String>> {
    let st = crate::status::status(repo)?;
    let all_untracked: Vec<String> = st.untracked.iter().map(|f| f.path.clone()).collect();
    let skipped = crate::stage::nested_repos(repo, &all_untracked);
    let untracked: Vec<String> = all_untracked.into_iter().filter(|p| !skipped.contains(p)).collect();
    let mut paths: Vec<String> = st.staged.iter().chain(&st.unstaged).flat_map(|f| [Some(f.path.clone()), f.orig_path.clone()]).flatten().collect();
    paths.extend(untracked.iter().cloned());
    paths.sort();
    paths.dedup();
    undo::journaled(repo, "discard", "Discard all changes", WipScope::Paths(paths), || {
        if repo.head()?.sha.is_some() {
            repo.cmd().args(["reset", "--quiet", "--hard", "HEAD"]).run()?;
        } else {
            repo.cmd().args(["rm", "-r", "-q", "--cached", "--ignore-unmatch", "--", "."]).run()?;
        }
        crate::stage::delete_untracked(repo, &untracked)?;
        Ok(())
    })?;
    Ok(skipped.into_iter().map(|p| p.trim_end_matches('/').to_string()).collect())
}

pub fn discard_lines(repo: &Repo, path: &str, hunk_id: &str, selected: Option<&[usize]>, context: u32) -> Result<()> {
    undo::journaled(repo, "discard", &format!("Discard lines in {path}"), WipScope::Paths(vec![path.to_string()]), || {
        crate::stage::apply_lines(repo, path, crate::stage::LineAction::Discard, hunk_id, selected, context)
    })
}

// ---------------------------------------------------------------- stash

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StashOptions {
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub include_untracked: bool,
    #[serde(default)]
    pub keep_index: bool,
    #[serde(default)]
    pub paths: Vec<String>,
}

pub fn stash_push(repo: &Repo, o: &StashOptions) -> Result<()> {
    let scope = if o.include_untracked { WipScope::All } else { WipScope::Tracked };
    let label = if o.message.is_empty() { "Stash changes".to_string() } else { format!("Stash \"{}\"", o.message) };
    undo::journaled(repo, "stash", &label, scope, || {
        let mut cmd = repo.cmd().args(["stash", "push", "--quiet"]);
        if o.include_untracked {
            cmd = cmd.arg("--include-untracked");
        }
        if o.keep_index {
            cmd = cmd.arg("--keep-index");
        }
        if !o.message.is_empty() {
            cmd = cmd.args(["-m", &o.message]);
        }
        if !o.paths.is_empty() {
            cmd = cmd.arg("--").args(&o.paths);
        }
        cmd.run()?;
        Ok(())
    })
}

pub fn stash_apply(repo: &Repo, name: &str, pop: bool, restore_index: bool) -> Result<OpOutcome> {
    let label = format!("{} {name}", if pop { "Pop" } else { "Apply" });
    undo::journaled(repo, if pop { "stash-pop" } else { "stash-apply" }, &label, WipScope::All, || {
        let mut cmd = repo.cmd().args(["stash", if pop { "pop" } else { "apply" }]);
        if restore_index {
            cmd = cmd.arg("--index");
        }
        match cmd.arg(name).run() {
            Ok(_) => Ok(OpOutcome::ok(label.clone())),
            Err(e) => conflicted_outcome(repo, e, "Stash"),
        }
    })
}

pub fn stash_drop(repo: &Repo, name: &str) -> Result<()> {
    undo::journaled(repo, "stash-drop", &format!("Drop {name}"), WipScope::None, || {
        repo.cmd().args(["stash", "drop", "--quiet", name]).run()?;
        Ok(())
    })
}

// ---------------------------------------------------------------- tags

pub fn create_tag(repo: &Repo, name: &str, target: &str, message: Option<&str>) -> Result<()> {
    let out = repo.cmd().args(["check-ref-format", &format!("refs/tags/{name}")]).ok_codes(&[0, 1]).read_only().quiet().run()?;
    if out.code != 0 {
        return Err(Error::msg(format!("\"{name}\" is not a valid tag name")));
    }
    undo::journaled(repo, "tag-create", &format!("Create tag {name}"), WipScope::None, || {
        match message.filter(|m| !m.trim().is_empty()) {
            Some(m) => {
                let file = message_file(repo, m)?;
                let r = repo.cmd().args(["tag", "-a", "-F"]).arg(&file).args(["--", name, target]).run();
                let _ = std::fs::remove_file(file);
                r?;
            }
            None => {
                repo.cmd().args(["tag", "--no-sign", "--", name, target]).run()?;
            }
        }
        Ok(())
    })
}

pub fn delete_tag(repo: &Repo, name: &str) -> Result<()> {
    undo::journaled(repo, "tag-delete", &format!("Delete tag {name}"), WipScope::None, || {
        repo.cmd().args(["tag", "-d", "--", name]).run()?;
        Ok(())
    })
}

// ---------------------------------------------------------------- network

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FetchOptions {
    pub remote: Option<String>,
    #[serde(default)]
    pub all: bool,
    #[serde(default)]
    pub prune: bool,
    #[serde(default)]
    pub tags: bool,
}

pub fn fetch(repo: &Repo, o: &FetchOptions, cancel: &CancelToken, on: &mut dyn FnMut(Progress)) -> Result<()> {
    let mut cmd = repo.cmd().args(["fetch", "--progress"]);
    if o.prune {
        cmd = cmd.arg("--prune");
    }
    if o.tags {
        cmd = cmd.arg("--tags");
    }
    cmd = if o.all || o.remote.is_none() { cmd.arg("--all") } else { cmd.arg(o.remote.as_deref().unwrap()) };
    cmd.run_streaming(cancel, |l| on(parse_progress(l)))?;
    Ok(())
}

#[derive(Debug, Clone, Copy, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum PullMode {
    #[default]
    FfOnly,
    Merge,
    Rebase,
    /// Whatever `pull.rebase` and `pull.ff` say.
    GitConfig,
}

pub fn pull(repo: &Repo, mode: PullMode, autostash: bool, cancel: &CancelToken, on: &mut dyn FnMut(Progress)) -> Result<OpOutcome> {
    let label = match mode {
        PullMode::FfOnly => "Pull (fast-forward)",
        PullMode::Merge => "Pull (merge)",
        PullMode::Rebase => "Pull (rebase)",
        PullMode::GitConfig => "Pull",
    };
    undo::journaled(repo, "pull", label, WipScope::None, || {
        let mut cmd = repo.cmd().args(["pull", "--progress"]);
        cmd = match mode {
            PullMode::FfOnly => cmd.arg("--ff-only"),
            PullMode::Merge => cmd.args(["--no-rebase", "--no-edit"]),
            PullMode::Rebase => cmd.arg("--rebase"),
            PullMode::GitConfig => cmd.arg("--no-edit"),
        };
        if autostash {
            cmd = cmd.arg("--autostash");
        }
        match cmd.run_streaming(cancel, |l| on(parse_progress(l))) {
            Ok(_) => Ok(OpOutcome::ok(label)),
            Err(Error::Cancelled) => Err(Error::Cancelled),
            Err(e) => conflicted_outcome(repo, e, "Pull"),
        }
    })
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PushOptions {
    pub remote: String,
    /// Local branch (or any rev) to push.
    pub source: String,
    /// Remote branch name; defaults to the source name.
    pub target: Option<String>,
    #[serde(default)]
    pub set_upstream: bool,
    #[serde(default)]
    pub force_with_lease: bool,
    #[serde(default)]
    pub tags: bool,
    #[serde(default)]
    pub delete: bool,
}

pub fn push(repo: &Repo, o: &PushOptions, cancel: &CancelToken, on: &mut dyn FnMut(Progress)) -> Result<()> {
    let mut cmd = repo.cmd().args(["push", "--progress", "--porcelain"]);
    if o.set_upstream {
        cmd = cmd.arg("--set-upstream");
    }
    if o.force_with_lease {
        // Without --force-if-includes a background fetch makes the lease match commits the user never saw.
        cmd = cmd.args(["--force-with-lease", "--force-if-includes"]);
    }
    if o.delete {
        cmd = cmd.arg("--delete");
    }
    cmd = cmd.arg(&o.remote);
    if o.tags && o.source.is_empty() {
        cmd = cmd.arg("--tags");
    } else if o.delete {
        cmd = cmd.arg(o.target.as_deref().unwrap_or(&o.source));
    } else {
        let target = o.target.clone().unwrap_or_else(|| o.source.clone());
        cmd = cmd.arg(format!("{}:{}", o.source, if target.starts_with("refs/") { target } else { format!("refs/heads/{target}") }));
    }
    let journal = undo::begin_not_undoable(repo, "push", &format!("Push {} to {}", o.source, o.remote))?;
    let r = cmd.run_streaming(cancel, |l| on(parse_progress(l)));
    let _ = journal.finish(repo);
    r?;
    Ok(())
}

/// git clones only into a missing or empty folder; this says so before git starts.
fn clone_target(dest: &std::path::Path) -> Result<()> {
    if dest.is_file() {
        return Err(Error::msg(format!("{} is a file; choose a folder", dest.display())));
    }
    if std::fs::read_dir(dest).is_ok_and(|mut entries| entries.next().is_some()) {
        return Err(Error::msg(format!("{} is not empty; choose another folder", dest.display())));
    }
    Ok(())
}

/// `auth` is `-c` pairs for git's login to the host, kept out of the command log.
pub fn clone(git: &crate::git::Git, url: &str, dest: &std::path::Path, auth: &[(String, String)], cancel: &CancelToken, on: &mut dyn FnMut(Progress)) -> Result<()> {
    let parent = dest.parent().ok_or_else(|| Error::msg("invalid destination"))?;
    clone_target(dest)?;
    std::fs::create_dir_all(parent)?;
    git.command(parent).unlogged_config(auth).args(["clone", "--progress", "--", url]).arg(dest).run_streaming(cancel, |l| on(parse_progress(l)))?;
    Ok(())
}

pub fn init(git: &crate::git::Git, path: &std::path::Path, branch: &str) -> Result<()> {
    std::fs::create_dir_all(path)?;
    git.command(path).args(["init", "--quiet", "-b", branch]).run()?;
    Ok(())
}

// ---------------------------------------------------------------- identity

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub signing_key: Option<String>,
}

pub fn identity(repo: &Repo) -> Result<Identity> {
    Ok(Identity {
        name: repo.config_get("user.name")?.unwrap_or_default(),
        email: repo.config_get("user.email")?.unwrap_or_default(),
        signing_key: repo.config_get("user.signingkey")?,
    })
}

/// Writes the identity into this repository's own config (`.git/config`).
pub fn set_identity(repo: &Repo, id: &Identity) -> Result<()> {
    repo.cmd().args(["config", "--local", "user.name", &id.name]).run()?;
    repo.cmd().args(["config", "--local", "user.email", &id.email]).run()?;
    match id.signing_key.as_deref().filter(|k| !k.is_empty()) {
        Some(k) => repo.cmd().args(["config", "--local", "user.signingkey", k]).run()?,
        None => repo.cmd().args(["config", "--local", "--unset", "user.signingkey"]).ok_codes(&[0, 5]).run()?,
    };
    Ok(())
}

// ---------------------------------------------------------------- remotes

pub fn add_remote(repo: &Repo, name: &str, url: &str) -> Result<()> {
    repo.cmd().args(["remote", "add", "--", name, url]).run()?;
    Ok(())
}

pub fn remove_remote(repo: &Repo, name: &str) -> Result<()> {
    repo.cmd().args(["remote", "remove", "--", name]).run()?;
    Ok(())
}

pub fn set_remote_url(repo: &Repo, name: &str, url: &str, push: bool) -> Result<()> {
    let mut cmd = repo.cmd().args(["remote", "set-url"]);
    if push {
        cmd = cmd.arg("--push");
    }
    cmd.args(["--", name, url]).run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_lines() {
        let p = parse_progress("Receiving objects:  45% (450/1000), 1.20 MiB | 1.10 MiB/s");
        assert_eq!(p.phase, "Receiving objects");
        assert_eq!(p.percent, Some(45));
        let p = parse_progress("remote: Counting objects: 100% (5/5), done.");
        assert_eq!(p.phase, "Counting objects");
        assert_eq!(p.percent, Some(100));
        let p = parse_progress("From github.com:x/y");
        assert_eq!(p.percent, None);
    }

    #[test]
    fn clones_only_into_a_missing_or_empty_folder() {
        let root = std::env::temp_dir().join(format!("gb-clone-target-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("empty")).unwrap();
        std::fs::create_dir_all(root.join("full")).unwrap();
        std::fs::write(root.join("full").join("x.txt"), "x").unwrap();
        std::fs::write(root.join("file"), "x").unwrap();
        assert!(clone_target(&root.join("missing")).is_ok());
        assert!(clone_target(&root.join("empty")).is_ok());
        assert!(clone_target(&root.join("full")).unwrap_err().to_string().contains("not empty"));
        assert!(clone_target(&root.join("file")).unwrap_err().to_string().contains("is a file"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
