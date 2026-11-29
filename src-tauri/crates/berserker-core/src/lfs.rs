//! Git LFS through the `git lfs` command line. Nothing here talks to a server except the commands the user
//! starts: fetch, pull, prune with remote verification, and the lock commands.

use crate::bail;
use crate::error::{Error, Result};
use crate::git::{CancelToken, Cmd};
use crate::ops::{parse_progress, Progress};
use crate::repo::Repo;
use crate::undo::{self, WipScope};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LfsInfo {
    pub installed: bool,
    pub version: Option<String>,
    /// The clean/smudge filter is configured, here or globally.
    pub filter: bool,
    /// The pre-push hook that uploads LFS objects is in this repository's hooks folder.
    pub hooks: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LfsPattern {
    /// As git-lfs lists it, relative to the repository root and escaped the way it is stored.
    pub pattern: String,
    /// The attributes file that holds it, relative to the repository root with `/` separators.
    pub source: String,
    pub lockable: bool,
    pub excluded: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LfsFile {
    pub path: String,
    pub oid: String,
    pub size: u64,
    /// The object is in the local LFS store.
    pub downloaded: bool,
    /// The working tree holds the real content, not the pointer text.
    pub checked_out: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LfsLock {
    pub id: String,
    pub path: String,
    pub owner: String,
    pub locked_at: Option<String>,
    pub ours: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackOptions {
    /// Treat the patterns as literal file names; special glob characters are escaped.
    pub literal: bool,
    pub lockable: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct FetchOptions {
    pub remote: Option<String>,
    /// Every ref, not just the current one and the recent ones.
    pub all: bool,
    pub recent: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PruneOptions {
    pub dry_run: bool,
    /// Ask the server whether it has an object before deleting the local copy.
    pub verify_remote: bool,
}

/// git-lfs runs git itself with glob pathspecs; the runner's literal-pathspec default makes those match nothing.
fn lfs(repo: &Repo) -> Cmd {
    repo.cmd().env("GIT_LITERAL_PATHSPECS", "0").arg("lfs")
}

fn friendly(e: Error) -> Error {
    match &e {
        Error::Git(f) if f.stderr.contains("is not a git command") => Error::msg("Git LFS is not installed"),
        _ => e,
    }
}

pub fn parse_version(text: &str) -> Option<String> {
    let rest = text.trim().strip_prefix("git-lfs/")?;
    Some(rest.split_whitespace().next()?.to_string())
}

pub fn info(repo: &Repo) -> Result<LfsInfo> {
    let v = repo.cmd().args(["lfs", "version"]).ok_codes(&[0, 1, 2, 128]).read_only().quiet().run()?;
    let installed = v.code == 0;
    let hook = repo.cmd().args(["rev-parse", "--git-path", "hooks/pre-push"]).read_only().quiet().run()?.line();
    let hook = PathBuf::from(&hook);
    let hook = if hook.is_absolute() { hook } else { repo.workdir.join(hook) };
    Ok(LfsInfo {
        installed,
        version: if installed { parse_version(&v.text()) } else { None },
        filter: repo.config_get("filter.lfs.clean")?.is_some(),
        hooks: std::fs::read_to_string(hook).map_or(false, |t| t.contains("git lfs")),
    })
}

/// Sets up the filter and the hooks for this repository only.
pub fn install(repo: &Repo) -> Result<()> {
    lfs(repo).args(["install", "--local"]).run().map_err(friendly)?;
    Ok(())
}

// ---------------------------------------------------------------- tracking patterns

pub fn parse_patterns(text: &str) -> Vec<LfsPattern> {
    let mut excluded = false;
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with("Listing excluded") {
            excluded = true;
        } else if line.starts_with("Listing tracked") {
            excluded = false;
        } else if line.starts_with(char::is_whitespace) && !line.trim().is_empty() {
            let body = line.trim();
            let Some((head, source)) = body.strip_suffix(')').and_then(|b| b.rsplit_once(" (")) else { continue };
            let (pattern, lockable) = match head.strip_suffix(" [lockable]") {
                Some(p) => (p, true),
                None => (head, false),
            };
            out.push(LfsPattern { pattern: pattern.to_string(), source: source.replace('\\', "/"), lockable, excluded });
        }
    }
    out
}

pub fn patterns(repo: &Repo) -> Result<Vec<LfsPattern>> {
    let out = lfs(repo).arg("track").read_only().quiet().run().map_err(friendly)?;
    Ok(parse_patterns(&out.text()))
}

fn clean_patterns(patterns: &[String]) -> Result<Vec<String>> {
    let list: Vec<String> = patterns.iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    if list.is_empty() {
        bail!("give at least one pattern, for example *.psd");
    }
    if list.iter().any(|p| p.contains(['\n', '\r', '\0'])) {
        bail!("a pattern cannot span lines");
    }
    Ok(list)
}

fn pattern_label(verb: &str, list: &[String]) -> String {
    if list.len() == 1 {
        format!("{verb} {} with Git LFS", list[0])
    } else {
        format!("{verb} {} patterns with Git LFS", list.len())
    }
}

/// Adds the patterns to the root `.gitattributes`.
pub fn track(repo: &Repo, patterns: &[String], o: &TrackOptions) -> Result<()> {
    let list = clean_patterns(patterns)?;
    undo::journaled(repo, "lfs-track", &pattern_label("Track", &list), WipScope::Paths(vec![".gitattributes".into()]), || {
        let mut cmd = lfs(repo).arg("track");
        if o.literal {
            cmd = cmd.arg("--filename");
        }
        if o.lockable {
            cmd = cmd.arg("--lockable");
        }
        cmd.arg("--").args(&list).run().map_err(friendly)?;
        Ok(())
    })
}

/// Removes a pattern as `patterns` lists it. git-lfs refuses some escaped forms and only finds a pattern
/// from inside the folder of the attributes file, so the file is edited directly when that happens.
pub fn untrack(repo: &Repo, pattern: &str, source: &str) -> Result<()> {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        bail!("no pattern to remove");
    }
    let dir = source.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let local = if dir.is_empty() { pattern } else { pattern.strip_prefix(&format!("{dir}/")).unwrap_or(pattern) };
    let file = repo.workdir.join(source);
    let scope = WipScope::Paths(vec![source.to_string()]);
    undo::journaled(repo, "lfs-untrack", &format!("Stop tracking {pattern} with Git LFS"), scope, || {
        let is_lfs_line = |l: &str| {
            let mut tokens = l.split_whitespace();
            // Other attributes for the same pattern are not git-lfs's and stay.
            tokens.next() == Some(local) && tokens.any(|t| matches!(t, "filter=lfs" | "-filter" | "!filter"))
        };
        let has = |text: &str| text.lines().any(is_lfs_line);
        let before = std::fs::read_to_string(&file).map_err(|_| Error::msg(format!("{source} could not be read")))?;
        if !has(&before) {
            bail!("{pattern} is not in {source}");
        }
        if source.ends_with(".gitattributes") && !source.starts_with(".git/") && !Path::new(source).is_absolute() {
            let cwd = if dir.is_empty() { repo.workdir.clone() } else { repo.workdir.join(dir) };
            let _ = repo.git.command(&cwd).env("GIT_LITERAL_PATHSPECS", "0").args(["lfs", "untrack", "--", local]).run();
        }
        let after = std::fs::read_to_string(&file).unwrap_or_default();
        if has(&after) {
            let kept: String = after.split_inclusive('\n').filter(|l| !is_lfs_line(l)).collect();
            std::fs::write(&file, kept)?;
        }
        Ok(())
    })
}

// ---------------------------------------------------------------- files

pub fn parse_ls_debug(text: &str) -> Vec<LfsFile> {
    let mut out: Vec<LfsFile> = Vec::new();
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("filepath: ") {
            out.push(LfsFile { path: path.to_string(), oid: String::new(), size: 0, downloaded: false, checked_out: false });
            continue;
        }
        let Some(cur) = out.last_mut() else { continue };
        let Some((key, value)) = line.trim_start().split_once(':') else { continue };
        let value = value.trim();
        match key {
            "size" => cur.size = value.parse().unwrap_or(0),
            "checkout" => cur.checked_out = value == "true",
            "download" => cur.downloaded = value == "true",
            "oid" => cur.oid = value.split_whitespace().last().unwrap_or("").to_string(),
            _ => {}
        }
    }
    out
}

/// Every LFS file in HEAD with the state of its content.
pub fn files(repo: &Repo) -> Result<Vec<LfsFile>> {
    if repo.head()?.sha.is_none() {
        return Ok(Vec::new());
    }
    let out = lfs(repo).args(["ls-files", "--debug"]).read_only().quiet().run().map_err(friendly)?;
    Ok(parse_ls_debug(&out.text()))
}

// ---------------------------------------------------------------- transfers

/// Runs a transfer command; its progress lines go to `on`. Returns the last line it printed on stdout, or
/// the last stderr line that is not a progress meter: newer git-lfs prints its summary there.
fn transfer(cmd: Cmd, cancel: &CancelToken, on: &mut dyn FnMut(Progress)) -> Result<String> {
    let out = cmd.env("GIT_LFS_FORCE_PROGRESS", "1").run_streaming(cancel, |l| on(parse_progress(l))).map_err(friendly)?;
    Ok(last_line(&out.text(), false).or_else(|| last_line(&out.stderr_text(), true)).unwrap_or_default())
}

fn last_line(text: &str, skip_progress: bool) -> Option<String> {
    text.split(['\n', '\r']).rev().map(str::trim).find(|l| !l.is_empty() && !(skip_progress && parse_progress(l).percent.is_some())).map(str::to_string)
}

pub fn fetch(repo: &Repo, o: &FetchOptions, cancel: &CancelToken, on: &mut dyn FnMut(Progress)) -> Result<String> {
    let mut cmd = lfs(repo).arg("fetch");
    if o.all {
        cmd = cmd.arg("--all");
    } else if o.recent {
        cmd = cmd.arg("--recent");
    }
    if let Some(r) = o.remote.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
        cmd = cmd.arg(r);
    }
    transfer(cmd, cancel, on)
}

/// Downloads what the current checkout needs and replaces the pointer files with the real content.
pub fn pull(repo: &Repo, cancel: &CancelToken, on: &mut dyn FnMut(Progress)) -> Result<String> {
    transfer(lfs(repo).arg("pull"), cancel, on)
}

/// Replaces pointer files with content that is already in the local store.
pub fn checkout(repo: &Repo, cancel: &CancelToken, on: &mut dyn FnMut(Progress)) -> Result<String> {
    transfer(lfs(repo).arg("checkout"), cancel, on)
}

pub fn prune(repo: &Repo, o: &PruneOptions, cancel: &CancelToken, on: &mut dyn FnMut(Progress)) -> Result<String> {
    let mut cmd = lfs(repo).arg("prune");
    if o.dry_run {
        cmd = cmd.arg("--dry-run");
    }
    if o.verify_remote {
        cmd = cmd.arg("--verify-remote");
    }
    transfer(cmd, cancel, on)
}

// ---------------------------------------------------------------- locks

fn lock_from(v: &serde_json::Value, ours: bool) -> Option<LfsLock> {
    let text = |x: &serde_json::Value| x.as_str().map(str::to_string).or_else(|| x.as_i64().map(|n| n.to_string()));
    Some(LfsLock {
        id: text(v.get("id")?)?,
        path: v.get("path")?.as_str()?.to_string(),
        owner: v.get("owner").and_then(|o| o.get("name").and_then(|n| n.as_str()).or_else(|| o.as_str())).unwrap_or("").to_string(),
        locked_at: v.get("locked_at").and_then(|t| t.as_str()).map(str::to_string),
        ours,
    })
}

/// Reads `git lfs locks --json`: a list of locks, or with `--verify` an object with `ours` and `theirs`.
pub fn parse_locks(text: &str) -> Result<Vec<LfsLock>> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let v: serde_json::Value = serde_json::from_str(text)?;
    let list = |x: Option<&serde_json::Value>, ours: bool| -> Vec<LfsLock> {
        x.and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|l| lock_from(l, ours)).collect()).unwrap_or_default()
    };
    if v.is_array() {
        return Ok(list(Some(&v), false));
    }
    let mut out = list(v.get("ours"), true);
    out.extend(list(v.get("theirs"), false));
    Ok(out)
}

/// Locks on the server. The server's own error is returned when it does not support locking.
pub fn locks(repo: &Repo) -> Result<Vec<LfsLock>> {
    let out = lfs(repo).args(["locks", "--json"]).run().map_err(friendly)?;
    let mut all = parse_locks(&out.text())?;
    // Marking our own locks needs the verify call, which not every server offers.
    if let Ok(v) = lfs(repo).args(["locks", "--verify", "--json"]).run() {
        if let Ok(verified) = parse_locks(&v.text()) {
            for l in all.iter_mut() {
                l.ours = verified.iter().any(|m| m.ours && m.id == l.id);
            }
        }
    }
    Ok(all)
}

pub fn lock(repo: &Repo, path: &str) -> Result<()> {
    let path = path.trim();
    if path.is_empty() {
        bail!("give the file to lock");
    }
    lfs(repo).args(["lock", "--", path]).run().map_err(friendly)?;
    Ok(())
}

/// Unlocks by id when given, otherwise by path. `force` breaks a lock someone else holds.
pub fn unlock(repo: &Repo, path: Option<&str>, id: Option<&str>, force: bool) -> Result<()> {
    let mut cmd = lfs(repo).arg("unlock");
    if force {
        cmd = cmd.arg("--force");
    }
    cmd = match (id.filter(|i| !i.is_empty()), path.map(str::trim).filter(|p| !p.is_empty())) {
        (Some(i), _) => cmd.args(["--id", i]),
        (None, Some(p)) => cmd.args(["--", p]),
        _ => bail!("give the lock or the file to unlock"),
    };
    cmd.run().map_err(friendly)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_line() {
        assert_eq!(parse_version("git-lfs/3.6.1 (GitHub; windows amd64; go 1.23.3; git ea47a34b)\n").as_deref(), Some("3.6.1"));
        assert_eq!(parse_version("git: 'lfs' is not a git command."), None);
    }

    #[test]
    fn track_listing() {
        let text = "Listing tracked patterns\n    *.bin (.gitattributes)\n    sub/*.zip (sub\\.gitattributes)\n    *.psd [lockable] (.gitattributes)\n    weird[[:space:]]\\[1\\].dat (.gitattributes)\nListing excluded patterns\n    skip.me (.git/info/attributes)\n";
        let p = parse_patterns(text);
        assert_eq!(p.len(), 5);
        assert_eq!((p[0].pattern.as_str(), p[0].source.as_str(), p[0].lockable, p[0].excluded), ("*.bin", ".gitattributes", false, false));
        assert_eq!(p[1].source, "sub/.gitattributes");
        assert!(p[2].lockable && p[2].pattern == "*.psd");
        assert_eq!(p[3].pattern, "weird[[:space:]]\\[1\\].dat");
        assert!(p[4].excluded && p[4].source == ".git/info/attributes");
        assert!(parse_patterns("Listing tracked patterns\nListing excluded patterns\n").is_empty());
    }

    #[test]
    fn ls_files_debug() {
        let text = "filepath: big.bin\n    size: 1000\ncheckout: false\ndownload: true\n     oid: sha256 41ed\n version: https://git-lfs.github.com/spec/v1\n\nfilepath: dir/spa ce.dat\n    size: 5\ncheckout: true\ndownload: false\n     oid: sha256 2cf2\n version: https://git-lfs.github.com/spec/v1\n";
        let f = parse_ls_debug(text);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0], LfsFile { path: "big.bin".into(), oid: "41ed".into(), size: 1000, downloaded: true, checked_out: false });
        assert_eq!((f[1].path.as_str(), f[1].downloaded, f[1].checked_out), ("dir/spa ce.dat", false, true));
    }

    #[test]
    fn lock_lists() {
        let plain = r#"[{"id":"7","path":"a.psd","owner":{"name":"bob"},"locked_at":"2024-01-02T03:04:05Z"}]"#;
        let l = parse_locks(plain).unwrap();
        assert_eq!((l[0].id.as_str(), l[0].path.as_str(), l[0].owner.as_str(), l[0].ours), ("7", "a.psd", "bob", false));
        assert_eq!(l[0].locked_at.as_deref(), Some("2024-01-02T03:04:05Z"));
        let verified = r#"{"ours":[{"id":"7","path":"a.psd","owner":{"name":"me"},"locked_at":"x"}],"theirs":[{"id":8,"path":"b.psd","owner":"amy"}]}"#;
        let l = parse_locks(verified).unwrap();
        assert_eq!(l.len(), 2);
        assert!(l[0].ours && !l[1].ours);
        assert_eq!((l[1].id.as_str(), l[1].owner.as_str()), ("8", "amy"));
        assert!(parse_locks("").unwrap().is_empty());
        assert!(parse_locks("[]").unwrap().is_empty());
        assert!(parse_locks("not json").is_err());
    }
}
