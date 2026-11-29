//! Submodules through `git submodule`. Only add, update and the recursive variants reach a submodule's
//! remote, and only when the user starts them.

use crate::bail;
use crate::error::Result;
use crate::git::{CancelToken, Cmd};
use crate::ops::{parse_progress, Progress};
use crate::repo::Repo;
use crate::undo::{self, WipScope};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SubmoduleState {
    /// Checked out at the commit the superproject records.
    Current,
    /// Checked out at another commit than the recorded one.
    Moved,
    /// Not initialised or not cloned yet.
    Uninitialized,
    /// Conflicted in a merge of the superproject.
    Conflict,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Submodule {
    pub name: String,
    pub path: String,
    /// As written in `.gitmodules`; relative URLs are relative to the superproject's remote.
    pub url: Option<String>,
    /// Branch that `update --remote` follows.
    pub branch: Option<String>,
    /// Commit the superproject's index records.
    pub recorded: Option<String>,
    /// Commit checked out inside the submodule.
    pub checked_out: Option<String>,
    pub state: SubmoduleState,
    /// Uncommitted or untracked changes inside the submodule.
    pub dirty: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateOptions {
    /// Initialise submodules that are not yet.
    pub init: bool,
    pub recursive: bool,
    /// Move to the newest commit of the tracked branch instead of the recorded commit.
    pub remote: bool,
}

impl Default for UpdateOptions {
    fn default() -> Self {
        UpdateOptions { init: true, recursive: true, remote: false }
    }
}

/// `submodule.<name>.<key>` entries of `.gitmodules`, by name. Names may contain dots; the key never does.
fn gitmodules(repo: &Repo) -> Result<Vec<(String, HashMap<String, String>)>> {
    if !repo.workdir.join(".gitmodules").exists() {
        return Ok(Vec::new());
    }
    let out = repo.cmd().args(["config", "-f", ".gitmodules", "-z", "--get-regexp", r"^submodule\."]).ok_codes(&[0, 1]).read_only().quiet().run()?;
    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, HashMap<String, String>> = HashMap::new();
    for rec in out.stdout.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let s = String::from_utf8_lossy(rec);
        let (k, v) = s.split_once('\n').unwrap_or((&s, ""));
        let Some((name, key)) = k.strip_prefix("submodule.").and_then(|r| r.rsplit_once('.')) else { continue };
        if !map.contains_key(name) {
            order.push(name.to_string());
        }
        map.entry(name.to_string()).or_default().insert(key.to_string(), v.to_string());
    }
    Ok(order.into_iter().filter_map(|n| map.remove(&n).map(|m| (n, m))).collect())
}

/// Gitlinks in the index: path -> recorded commit (stage 0, or "ours" during a conflict).
fn gitlinks(repo: &Repo) -> Result<HashMap<String, (String, bool)>> {
    let out = repo.cmd().args(["ls-files", "--stage", "-z"]).read_only().quiet().run()?;
    let mut map: HashMap<String, (String, bool)> = HashMap::new();
    for rec in out.stdout.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let s = String::from_utf8_lossy(rec);
        let Some((meta, path)) = s.split_once('\t') else { continue };
        let mut f = meta.split(' ');
        let (Some("160000"), Some(sha), Some(stage)) = (f.next(), f.next(), f.next()) else { continue };
        let e = map.entry(path.to_string()).or_insert_with(|| (sha.to_string(), false));
        if stage != "0" {
            e.1 = true;
            if stage == "2" {
                e.0 = sha.to_string();
            }
        }
    }
    Ok(map)
}

/// `git submodule status` lines, matched against known paths because a path may contain spaces or parentheses.
pub fn parse_status(text: &str, paths: &[&str]) -> HashMap<String, (char, String)> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let mut chars = line.chars();
        let Some(flag) = chars.next() else { continue };
        let Some((sha, rest)) = chars.as_str().split_once(' ') else { continue };
        let mut best: Option<&str> = None;
        for p in paths {
            if (rest == *p || rest.starts_with(&format!("{p} ("))) && best.map_or(true, |b| p.len() > b.len()) {
                best = Some(p);
            }
        }
        if let Some(p) = best {
            out.insert(p.to_string(), (flag, sha.to_string()));
        }
    }
    out
}

/// Paths whose submodule has changes of its own, from `git status --porcelain=v2`.
pub fn parse_dirty(text: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut recs = text.split(|b| *b == 0).filter(|r| !r.is_empty());
    while let Some(rec) = recs.next() {
        let s = String::from_utf8_lossy(rec);
        let fields: Vec<&str> = s.splitn(if s.starts_with("2 ") { 10 } else { 9 }, ' ').collect();
        if s.starts_with("2 ") {
            recs.next();
        }
        if !(s.starts_with("1 ") || s.starts_with("2 ")) || fields.len() < 9 {
            continue;
        }
        let sub = fields[2].as_bytes();
        if sub.len() == 4 && sub[0] == b'S' && (sub[2] == b'M' || sub[3] == b'U') {
            out.push(fields[fields.len() - 1].to_string());
        }
    }
    out
}

pub fn list(repo: &Repo) -> Result<Vec<Submodule>> {
    let modules = gitmodules(repo)?;
    let links = gitlinks(repo)?;
    if modules.is_empty() && links.is_empty() {
        return Ok(Vec::new());
    }
    let paths: Vec<String> = modules.iter().filter_map(|(_, m)| m.get("path").cloned()).chain(links.keys().cloned()).collect();
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    let status = repo.cmd().args(["submodule", "status"]).ok_codes(&[0, 1, 128]).read_only().quiet().run()?;
    let flags = parse_status(&status.text(), &refs);
    let porcelain = repo.cmd().args(["status", "--porcelain=v2", "-z", "--ignore-submodules=none", "--untracked-files=no"]).read_only().quiet().run()?;
    let dirty = parse_dirty(&porcelain.stdout);

    // A gitlink without a .gitmodules entry still shows, named after its path.
    let mut entries: Vec<(String, String, HashMap<String, String>)> = modules.into_iter().filter_map(|(name, m)| Some((name, m.get("path")?.clone(), m))).collect();
    let mut orphans: Vec<&String> = links.keys().filter(|p| !entries.iter().any(|e| &e.1 == *p)).collect();
    orphans.sort();
    entries.extend(orphans.into_iter().map(|p| (p.clone(), p.clone(), HashMap::new())));

    let mut out: Vec<Submodule> = Vec::new();
    for (name, path, m) in entries {
        if out.iter().any(|s| s.path == path) {
            continue;
        }
        let link = links.get(&path);
        let flag = flags.get(&path);
        let state = match (flag.map(|f| f.0), link) {
            (_, Some((_, true))) | (Some('U'), _) => SubmoduleState::Conflict,
            (Some('-'), _) | (None, _) => SubmoduleState::Uninitialized,
            (Some('+'), _) => SubmoduleState::Moved,
            _ => SubmoduleState::Current,
        };
        let checked_out = match state {
            SubmoduleState::Current | SubmoduleState::Moved => flag.map(|f| f.1.clone()),
            _ => None,
        };
        out.push(Submodule {
            name,
            url: m.get("url").cloned(),
            branch: m.get("branch").cloned(),
            recorded: link.map(|l| l.0.clone()),
            checked_out,
            state,
            dirty: dirty.contains(&path),
            path,
        });
    }
    Ok(out)
}

fn clean_paths(paths: &[String]) -> Vec<String> {
    paths.iter().map(|p| p.trim().trim_end_matches(['/', '\\']).replace('\\', "/")).filter(|p| !p.is_empty()).collect()
}

fn streamed(cmd: Cmd, cancel: &CancelToken, on: &mut dyn FnMut(Progress)) -> Result<()> {
    cmd.run_streaming(cancel, |l| on(parse_progress(l)))?;
    Ok(())
}

/// Clones `url` into `path` and records it in `.gitmodules` and the index.
pub fn add(repo: &Repo, url: &str, path: &str, branch: Option<&str>, cancel: &CancelToken, on: &mut dyn FnMut(Progress)) -> Result<()> {
    let url = url.trim();
    let path = path.trim().trim_end_matches(['/', '\\']).replace('\\', "/");
    if url.is_empty() {
        bail!("give the URL of the repository to add");
    }
    if path.is_empty() || path.starts_with('/') || path.split('/').any(|s| s == "..") || std::path::Path::new(&path).is_absolute() {
        bail!("the path must be a folder inside this repository");
    }
    if url.starts_with('-') || path.starts_with('-') {
        bail!("the URL and path cannot start with a dash");
    }
    let mut cmd = repo.cmd().args(["submodule", "add", "--progress"]);
    if let Some(b) = branch.map(str::trim).filter(|b| !b.is_empty()) {
        cmd = cmd.args(["-b", b]);
    }
    streamed(cmd.args(["--", url, &path]), cancel, on)
}

/// Copies the URLs from `.gitmodules` into this repository's config without cloning anything.
pub fn init(repo: &Repo, paths: &[String]) -> Result<()> {
    repo.cmd().args(["submodule", "init", "--"]).args(clean_paths(paths)).run()?;
    Ok(())
}

/// Checks the submodules out at their recorded commits, cloning the ones that are missing. No paths = all.
pub fn update(repo: &Repo, paths: &[String], o: &UpdateOptions, cancel: &CancelToken, on: &mut dyn FnMut(Progress)) -> Result<()> {
    let mut cmd = repo.cmd().args(["submodule", "update", "--progress"]);
    if o.init {
        cmd = cmd.arg("--init");
    }
    if o.recursive {
        cmd = cmd.arg("--recursive");
    }
    if o.remote {
        cmd = cmd.arg("--remote");
    }
    streamed(cmd.arg("--").args(clean_paths(paths)), cancel, on)
}

/// Copies changed URLs from `.gitmodules` into the config of this repository and of the submodules.
pub fn sync(repo: &Repo, paths: &[String], recursive: bool) -> Result<()> {
    let mut cmd = repo.cmd().args(["submodule", "sync"]);
    if recursive {
        cmd = cmd.arg("--recursive");
    }
    cmd.arg("--").args(clean_paths(paths)).run()?;
    Ok(())
}

/// Unregisters the submodules and empties their folders. `force` also drops their local changes.
pub fn deinit(repo: &Repo, paths: &[String], force: bool) -> Result<()> {
    let list = clean_paths(paths);
    if list.is_empty() {
        bail!("pick the submodules to deinitialize");
    }
    let mut cmd = repo.cmd().args(["submodule", "deinit"]);
    if force {
        cmd = cmd.arg("--force");
    }
    cmd.arg("--").args(list).run()?;
    Ok(())
}

/// Changes the URL in `.gitmodules` and in this repository's config.
pub fn set_url(repo: &Repo, path: &str, url: &str) -> Result<()> {
    let (path, url) = (path.trim().replace('\\', "/"), url.trim().to_string());
    if url.is_empty() {
        bail!("the URL cannot be empty");
    }
    if url.starts_with('-') {
        bail!("the URL cannot start with a dash");
    }
    undo::journaled(repo, "submodule-set-url", &format!("Change the URL of {path}"), WipScope::Paths(vec![".gitmodules".into()]), || {
        repo.cmd().args(["submodule", "set-url", "--", &path, &url]).run()?;
        Ok(())
    })
}

/// Sets the branch `update --remote` follows, or removes it (None) so the remote's default branch is used.
pub fn set_branch(repo: &Repo, path: &str, branch: Option<&str>) -> Result<()> {
    let path = path.trim().replace('\\', "/");
    let branch = branch.map(str::trim).filter(|b| !b.is_empty());
    let label = match branch {
        Some(b) => format!("Follow {b} in {path}"),
        None => format!("Follow the default branch in {path}"),
    };
    undo::journaled(repo, "submodule-set-branch", &label, WipScope::Paths(vec![".gitmodules".into()]), || {
        let cmd = repo.cmd().args(["submodule", "set-branch"]);
        let cmd = match branch {
            Some(b) => cmd.args(["--branch", b]),
            None => cmd.arg("--default"),
        };
        cmd.args(["--", &path]).run()?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_lines_match_known_paths() {
        let text = " 1111111111111111111111111111111111111111 libs/a (heads/main)\n+2222222222222222222222222222222222222222 my lib (v1) (v1.0-2-g2222222)\n-3333333333333333333333333333333333333333 vendor/c\nU0000000000000000000000000000000000000000 libs/d\n";
        let s = parse_status(text, &["libs/a", "my lib (v1)", "my lib", "vendor/c", "libs/d"]);
        assert_eq!(s["libs/a"], (' ', "1111111111111111111111111111111111111111".to_string()));
        assert_eq!(s["my lib (v1)"].0, '+', "the longest known path wins");
        assert!(!s.contains_key("my lib"));
        assert_eq!(s["vendor/c"].0, '-');
        assert_eq!(s["libs/d"].0, 'U');
    }

    #[test]
    fn dirty_submodules_from_porcelain() {
        let text = b"1 .M SC.. 160000 160000 160000 aaaa aaaa libs/a\x001 .M S.M. 160000 160000 160000 bbbb bbbb libs/b c\x001 .M S..U 160000 160000 160000 cccc cccc libs/c\x001 .M N... 100644 100644 100644 dddd dddd file.txt\x002 R. N... 100644 100644 100644 eeee eeee R100 new name\x00old name\x00";
        assert_eq!(parse_dirty(text), vec!["libs/b c", "libs/c"], "a new commit alone is not dirt");
    }
}
