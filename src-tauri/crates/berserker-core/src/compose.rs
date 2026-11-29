//! Commit composer: split the working changes into several commits.
//!
//! 1. `snapshot` turns HEAD..working-tree into numbered units: one per hunk, or one per file for
//!    additions, deletions, binaries, submodules and mode changes.
//! 2. A plan assigns units to ordered commits (made by hand in the UI, or by an agent from the JSON).
//! 3. `apply` rebuilds each file's content from its HEAD blob plus the hunks chosen so far (exact line
//!    arithmetic, no fuzzy patching), writes trees in a throwaway index, and proves that the commits
//!    plus the unassigned units reproduce the working tree byte for byte before any ref moves.

use crate::diff::{self, DiffLine, FileDiff, Hunk, ParseOptions};
use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::undo::{self, WipScope};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposeUnit {
    pub index: usize,
    pub path: String,
    pub status: char,
    pub whole_file: bool,
    pub binary: bool,
    pub header: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    pub lines: Vec<DiffLine>,
    #[serde(skip)]
    hunk: Option<Hunk>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposeSnapshot {
    /// `<base>:<work tree>`; a plan made for another token is refused.
    pub token: String,
    pub base: String,
    pub work_tree: String,
    pub include_untracked: bool,
    pub units: Vec<ComposeUnit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanCommit {
    pub message: String,
    pub units: Vec<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposePlan {
    pub token: String,
    pub commits: Vec<PlanCommit>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposeResult {
    pub commits: Vec<String>,
    pub leftover_units: usize,
}

pub fn snapshot(repo: &Repo, include_untracked: bool) -> Result<ComposeSnapshot> {
    let base = repo.head()?.sha.ok_or_else(|| Error::msg("the branch has no commits yet; make a first commit before composing"))?;
    let scope = if include_untracked { WipScope::All } else { WipScope::Tracked };
    let work_tree = undo::worktree_tree(repo, &scope)?;
    let out = repo
        .cmd()
        .args(["diff", "--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", "-U3", &base, &work_tree])
        .read_only()
        .quiet()
        .run()?;
    let files = diff::parse(&out.stdout, &ParseOptions { max_lines: usize::MAX, ..Default::default() });
    let mut units = Vec::new();
    for f in files {
        push_units(&mut units, f);
    }
    Ok(ComposeSnapshot { token: format!("{base}:{work_tree}"), base, work_tree, include_untracked, units })
}

fn push_units(units: &mut Vec<ComposeUnit>, f: FileDiff) {
    let mode_change = f.old_mode.is_some() && f.new_mode.is_some() && f.old_mode != f.new_mode;
    let whole = f.binary || f.submodule || matches!(f.status, 'A' | 'D' | 'T') || mode_change || f.hunks.is_empty();
    if whole {
        units.push(ComposeUnit {
            index: units.len(),
            path: f.path.clone(),
            status: f.status,
            whole_file: true,
            binary: f.binary,
            header: None,
            additions: f.additions,
            deletions: f.deletions,
            lines: f.hunks.iter().flat_map(|h| h.lines.iter().cloned()).take(400).collect(),
            hunk: None,
        });
        return;
    }
    for h in f.hunks {
        let adds = h.lines.iter().filter(|l| l.kind == '+').count() as u32;
        let dels = h.lines.iter().filter(|l| l.kind == '-').count() as u32;
        units.push(ComposeUnit {
            index: units.len(),
            path: f.path.clone(),
            status: 'M',
            whole_file: false,
            binary: false,
            header: Some(format!("@@ -{},{} +{},{} @@ {}", h.old_start, h.old_lines, h.new_start, h.new_lines, h.section).trim_end().to_string()),
            additions: adds,
            deletions: dels,
            lines: h.lines.clone(),
            hunk: Some(h),
        });
    }
}

pub fn validate(snap: &ComposeSnapshot, plan: &ComposePlan) -> Result<()> {
    if plan.token != snap.token {
        return Err(Error::msg("the working tree changed since this plan was made; take a new snapshot"));
    }
    if plan.commits.is_empty() {
        return Err(Error::msg("the plan has no commits"));
    }
    let mut seen = HashSet::new();
    for (ci, c) in plan.commits.iter().enumerate() {
        if c.message.trim().is_empty() {
            return Err(Error::msg(format!("commit {} has no message", ci + 1)));
        }
        if c.units.is_empty() {
            return Err(Error::msg(format!("commit {} has no changes", ci + 1)));
        }
        for &u in &c.units {
            if u >= snap.units.len() {
                return Err(Error::msg(format!("commit {} refers to unit {u}, but there are only {}", ci + 1, snap.units.len())));
            }
            if !seen.insert(u) {
                return Err(Error::msg(format!("unit {u} is used more than once")));
            }
        }
    }
    Ok(())
}

fn split_keep(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, b) in data.iter().enumerate() {
        if *b == b'\n' {
            out.push(&data[start..=i]);
            start = i + 1;
        }
    }
    if start < data.len() {
        out.push(&data[start..]);
    }
    out
}

fn strip_nl(l: &[u8]) -> &[u8] {
    l.strip_suffix(b"\n").unwrap_or(l)
}

/// Applies `hunks` (computed against `base`) to `base`.
pub fn apply_hunks(base: &[u8], hunks: &[&Hunk], path: &str) -> Result<Vec<u8>> {
    let lines = split_keep(base);
    let mut sorted: Vec<&&Hunk> = hunks.iter().collect();
    sorted.sort_by_key(|h| h.old_start);
    let mut out: Vec<u8> = Vec::with_capacity(base.len() + 256);
    let mut cursor = 0usize;
    let mismatch = || Error::msg(format!("{path}: the change no longer matches the file (refresh the composer)"));
    for h in sorted {
        let start = if h.old_lines == 0 { h.old_start as usize } else { (h.old_start as usize).saturating_sub(1) };
        if start < cursor || start > lines.len() {
            return Err(mismatch());
        }
        for l in &lines[cursor..start] {
            out.extend_from_slice(l);
        }
        let mut pos = start;
        let body = &h.raw_lines[1..];
        let mut last_plus = false;
        for raw in body {
            let kind = raw.first().copied().unwrap_or(b' ');
            let text = if raw.is_empty() { &raw[..] } else { &raw[1..] };
            match kind {
                b'\\' => {
                    if last_plus && out.last() == Some(&b'\n') {
                        out.pop();
                    }
                }
                b'+' => {
                    out.extend_from_slice(text);
                    out.push(b'\n');
                    last_plus = true;
                    continue;
                }
                b'-' => {
                    let l = lines.get(pos).ok_or_else(mismatch)?;
                    if strip_nl(l) != text {
                        return Err(mismatch());
                    }
                    pos += 1;
                }
                _ => {
                    let l = lines.get(pos).ok_or_else(mismatch)?;
                    if strip_nl(l) != text {
                        return Err(mismatch());
                    }
                    out.extend_from_slice(l);
                    pos += 1;
                }
            }
            last_plus = false;
        }
        cursor = pos;
    }
    for l in &lines[cursor.min(lines.len())..] {
        out.extend_from_slice(l);
    }
    Ok(out)
}

struct TempIndex {
    path: std::path::PathBuf,
    env: String,
}

impl TempIndex {
    fn new(repo: &Repo, tree: &str) -> Result<TempIndex> {
        let path = repo.data_dir()?.join(format!("compose-index-{}", undo::new_id()));
        let env = path.display().to_string();
        repo.cmd().env("GIT_INDEX_FILE", &env).args(["read-tree", tree]).quiet().run()?;
        Ok(TempIndex { path, env })
    }
    fn copy(&self, repo: &Repo) -> Result<TempIndex> {
        let path = repo.data_dir()?.join(format!("compose-index-{}", undo::new_id()));
        std::fs::copy(&self.path, &path)?;
        let env = path.display().to_string();
        Ok(TempIndex { path, env })
    }
}

impl Drop for TempIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

struct Builder<'a> {
    repo: &'a Repo,
    snap: &'a ComposeSnapshot,
    base_blobs: BTreeMap<String, (String, Vec<u8>)>,
    applied: BTreeMap<String, Vec<usize>>,
}

impl<'a> Builder<'a> {
    fn base_blob(&mut self, path: &str) -> Result<(String, Vec<u8>)> {
        if let Some(v) = self.base_blobs.get(path) {
            return Ok(v.clone());
        }
        let ls = self.repo.cmd().args(["ls-tree", "-z", &self.snap.base, "--", path]).read_only().quiet().run()?;
        let rec = String::from_utf8_lossy(&ls.stdout).into_owned();
        let mode = rec.split_whitespace().next().ok_or_else(|| Error::msg(format!("{path} is not in HEAD")))?.to_string();
        let data = self.repo.cmd().args(["cat-file", "blob", &format!("{}:{}", self.snap.base, path)]).read_only().quiet().run()?.stdout;
        self.base_blobs.insert(path.to_string(), (mode.clone(), data.clone()));
        Ok((mode, data))
    }

    /// Stages `units` into `idx`.
    fn add_units(&mut self, idx: &TempIndex, units: &[usize]) -> Result<()> {
        let mut info: Vec<u8> = Vec::new();
        let mut text_files: Vec<String> = Vec::new();
        for &u in units {
            let unit = &self.snap.units[u];
            if unit.whole_file {
                if unit.status == 'D' {
                    info.extend_from_slice(format!("0 {}\t{}", "0".repeat(40), unit.path).as_bytes());
                    info.push(0);
                } else {
                    let ls = self.repo.cmd().args(["ls-tree", "-z", &self.snap.work_tree, "--", &unit.path]).read_only().quiet().run()?;
                    let rec = String::from_utf8_lossy(&ls.stdout).into_owned();
                    let rec = rec.trim_end_matches('\0');
                    let (meta, _) = rec.split_once('\t').ok_or_else(|| Error::msg(format!("{} is missing from the snapshot", unit.path)))?;
                    let f: Vec<&str> = meta.split_whitespace().collect();
                    info.extend_from_slice(format!("{} {}\t{}", f[0], f[2], unit.path).as_bytes());
                    info.push(0);
                }
            } else {
                self.applied.entry(unit.path.clone()).or_default().push(u);
                if !text_files.contains(&unit.path) {
                    text_files.push(unit.path.clone());
                }
            }
        }
        for path in text_files {
            let (mode, base) = self.base_blob(&path)?;
            let unit_ids = self.applied.get(&path).cloned().unwrap_or_default();
            let hunks: Vec<&Hunk> = unit_ids.iter().filter_map(|&i| self.snap.units[i].hunk.as_ref()).collect();
            let content = apply_hunks(&base, &hunks, &path)?;
            let sha = self.repo.cmd().args(["hash-object", "-w", "--stdin"]).stdin(content).quiet().run()?.line();
            info.extend_from_slice(format!("{mode} {sha}\t{path}").as_bytes());
            info.push(0);
        }
        if !info.is_empty() {
            self.repo.cmd().env("GIT_INDEX_FILE", &idx.env).args(["update-index", "-z", "--index-info"]).stdin(info).quiet().run()?;
        }
        Ok(())
    }
}

fn write_tree(repo: &Repo, idx: &TempIndex) -> Result<String> {
    Ok(repo.cmd().env("GIT_INDEX_FILE", &idx.env).arg("write-tree").quiet().run()?.line())
}

/// Builds the commits without moving any ref. Returns their shas, oldest first.
pub fn build(repo: &Repo, snap: &ComposeSnapshot, plan: &ComposePlan) -> Result<Vec<String>> {
    validate(snap, plan)?;
    let idx = TempIndex::new(repo, &snap.base)?;
    let mut b = Builder { repo, snap, base_blobs: BTreeMap::new(), applied: BTreeMap::new() };
    let mut parent = snap.base.clone();
    let mut commits = Vec::new();
    let msg_dir = repo.data_dir()?;
    for c in &plan.commits {
        b.add_units(&idx, &c.units)?;
        let tree = write_tree(repo, &idx)?;
        let msg_file = msg_dir.join(format!("compose-msg-{}.txt", undo::new_id()));
        std::fs::write(&msg_file, c.message.as_bytes())?;
        let r = repo.cmd().args(["commit-tree", "-p", &parent, "-F"]).arg(&msg_file).arg(&tree).quiet().run();
        let _ = std::fs::remove_file(&msg_file);
        parent = r?.line();
        commits.push(parent.clone());
    }
    // Proof: the commits plus every unassigned unit must give back the snapshot exactly.
    let used: HashSet<usize> = plan.commits.iter().flat_map(|c| c.units.iter().copied()).collect();
    let rest: Vec<usize> = (0..snap.units.len()).filter(|u| !used.contains(u)).collect();
    let check = idx.copy(repo)?;
    b.add_units(&check, &rest)?;
    let full = write_tree(repo, &check)?;
    let want = repo.cmd().args(["rev-parse", &format!("{}^{{tree}}", snap.work_tree)]).read_only().quiet().run()?.line();
    if full != want {
        return Err(Error::msg(format!("safety check failed: rebuilt tree {full} differs from the working tree {want}; nothing was changed")));
    }
    Ok(commits)
}

/// Builds the commits and moves the current branch onto them; the unassigned changes stay as work in progress.
pub fn apply(repo: &Repo, plan: &ComposePlan) -> Result<ComposeResult> {
    let (base, work) = plan.token.split_once(':').ok_or_else(|| Error::msg("invalid plan token"))?;
    let include_untracked = {
        let tracked = undo::worktree_tree(repo, &WipScope::Tracked)?;
        tracked != work
    };
    let snap = snapshot(repo, include_untracked)?;
    if snap.base != base {
        return Err(Error::msg("HEAD moved since this plan was made; take a new snapshot"));
    }
    let commits = build(repo, &snap, plan)?;
    let tip = commits.last().cloned().ok_or_else(|| Error::msg("nothing to commit"))?;
    let used: HashSet<usize> = plan.commits.iter().flat_map(|c| c.units.iter().copied()).collect();
    let mut paths: Vec<String> = snap.units.iter().map(|u| u.path.clone()).collect();
    paths.sort();
    paths.dedup();
    let label = format!("Compose {} commit{}", commits.len(), if commits.len() == 1 { "" } else { "s" });
    undo::journaled(repo, "compose", &label, WipScope::Paths(paths), || {
        let head = repo.head()?;
        match &head.full_ref {
            Some(r) => repo.cmd().args(["update-ref", "-m", "gitberserker compose", r, &tip, &snap.base]).run()?,
            None => repo.cmd().args(["update-ref", "--no-deref", "-m", "gitberserker compose", "HEAD", &tip, &snap.base]).run()?,
        };
        repo.cmd().args(["reset", "--quiet", "--mixed"]).run()?;
        Ok(())
    })?;
    Ok(ComposeResult { commits, leftover_units: snap.units.len() - used.len() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunk(old_start: u32, old_lines: u32, body: &[&str]) -> Hunk {
        let mut raw = vec![b"@@".to_vec()];
        raw.extend(body.iter().map(|l| l.as_bytes().to_vec()));
        Hunk { id: String::new(), old_start, old_lines, new_start: 0, new_lines: 0, section: String::new(), lines: Vec::new(), raw_lines: raw }
    }

    #[test]
    fn applies_subsets_exactly() {
        let base = b"a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n";
        let h1 = hunk(1, 3, &[" a", "-b", "+B", " c"]);
        let h2 = hunk(8, 3, &[" h", "-i", "+I", "+I2", " j"]);
        assert_eq!(apply_hunks(base, &[&h2], "f").unwrap(), b"a\nb\nc\nd\ne\nf\ng\nh\nI\nI2\nj\n");
        assert_eq!(apply_hunks(base, &[&h1, &h2], "f").unwrap(), b"a\nB\nc\nd\ne\nf\ng\nh\nI\nI2\nj\n");
    }

    #[test]
    fn insertion_at_top_and_no_newline() {
        let base = b"x\ny";
        let top = hunk(0, 0, &["+new"]);
        assert_eq!(apply_hunks(base, &[&top], "f").unwrap(), b"new\nx\ny");
        let tail = hunk(2, 1, &["-y", "\\ No newline at end of file", "+y", "+z", "\\ No newline at end of file"]);
        assert_eq!(apply_hunks(base, &[&tail], "f").unwrap(), b"x\ny\nz");
    }

    #[test]
    fn mismatch_is_reported() {
        let base = b"a\nb\n";
        let h = hunk(1, 2, &[" a", "-zzz"]);
        assert!(apply_hunks(base, &[&h], "f").is_err());
    }
}
