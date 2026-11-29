use crate::diff::{self, FileDiff};
use crate::error::{Error, Result};
use crate::repo::Repo;
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LineAction {
    /// Worktree → index.
    Stage,
    /// Index → back to HEAD.
    Unstage,
    /// Worktree change thrown away (back to the index version).
    Discard,
}

fn nul_join(paths: &[String]) -> Vec<u8> {
    let mut v = Vec::new();
    for p in paths {
        v.extend_from_slice(p.as_bytes());
        v.push(0);
    }
    v
}

pub fn stage_paths(repo: &Repo, paths: &[String]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    repo.cmd().args(["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"]).stdin(nul_join(paths)).run()?;
    Ok(())
}

/// Stages files even though .gitignore matches them (`git add --force`).
pub fn stage_ignored(repo: &Repo, paths: &[String]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    repo.cmd().args(["add", "--force", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"]).stdin(nul_join(paths)).run()?;
    Ok(())
}

pub fn stage_all(repo: &Repo) -> Result<()> {
    repo.cmd().args(["add", "-A"]).run()?;
    Ok(())
}

/// Works on unborn branches too (reset treats a missing HEAD as the empty tree).
pub fn unstage_paths(repo: &Repo, paths: &[String]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    repo.cmd().args(["reset", "-q", "--pathspec-from-file=-", "--pathspec-file-nul"]).stdin(nul_join(paths)).run()?;
    Ok(())
}

pub fn unstage_all(repo: &Repo) -> Result<()> {
    repo.cmd().args(["reset", "-q"]).run()?;
    Ok(())
}

/// Restores tracked files from the index. Untracked files must go through `delete_untracked`.
pub fn discard_worktree(repo: &Repo, paths: &[String]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    repo.cmd().args(["restore", "--worktree", "--pathspec-from-file=-", "--pathspec-file-nul"]).stdin(nul_join(paths)).run()?;
    Ok(())
}

/// True when `dir` is or contains another repository (a `.git` file or folder). Links are not followed.
pub fn holds_repo(dir: &Path) -> bool {
    if !std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return false;
    }
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            if e.file_name() == ".git" {
                return true;
            }
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(e.path());
            }
        }
    }
    false
}

/// The untracked paths that hold another repository. Undo cannot restore those (a snapshot only records a
/// gitlink), so they are never deleted.
pub fn nested_repos(repo: &Repo, paths: &[String]) -> Vec<String> {
    paths.iter().filter(|p| holds_repo(&repo.workdir.join(p.as_str()))).cloned().collect()
}

pub fn nested_repo_error(found: &[String]) -> Error {
    let list: Vec<&str> = found.iter().map(|p| p.trim_end_matches('/')).collect();
    let (what, verb) = if list.len() == 1 { ("is another git repository", "it") } else { ("are other git repositories", "them") };
    Error::msg(format!("{} {what}, and undo could not bring {verb} back; delete {verb} outside the app if you mean to", list.join(", ")))
}

pub fn delete_untracked(repo: &Repo, paths: &[String]) -> Result<()> {
    for p in paths {
        let full = repo.workdir.join(p);
        // Refuse anything that escapes the work tree.
        if !full.starts_with(&repo.workdir) || p.split(['/', '\\']).any(|c| c == "..") {
            return Err(Error::msg(format!("refusing to delete {p}: outside the repository")));
        }
    }
    let nested = nested_repos(repo, paths);
    if !nested.is_empty() {
        return Err(nested_repo_error(&nested));
    }
    for p in paths {
        let full = repo.workdir.join(p);
        if full.is_dir() {
            std::fs::remove_dir_all(&full)?;
        } else if full.exists() {
            std::fs::remove_file(&full)?;
        }
    }
    Ok(())
}

pub fn quote_path(p: &str) -> String {
    let needs = p.bytes().any(|b| b == b'"' || b == b'\\' || b < 0x20 || b == 0x7f);
    if !needs {
        return p.to_string();
    }
    let mut s = String::from("\"");
    for ch in p.chars() {
        match ch {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\t' => s.push_str("\\t"),
            '\r' => s.push_str("\\r"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => s.push_str(&format!("\\{:03o}", c as u32)),
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

/// Builds a one-hunk patch containing only the selected `+`/`-` lines.
///
/// `forward` (staging): unselected deletions become context, unselected additions are dropped.
/// Reverse (unstage/discard, applied with `--reverse`): unselected additions become context,
/// unselected deletions are dropped. `selected` indexes `hunk.lines`; `None` takes the whole hunk.
pub fn build_partial_patch(file: &FileDiff, hunk_id: &str, selected: Option<&[usize]>, forward: bool) -> Result<Vec<u8>> {
    if file.binary || file.submodule {
        return Err(Error::msg("binary files and submodules can only be staged as a whole"));
    }
    if file.status == 'R' || file.status == 'C' {
        return Err(Error::msg("renamed files can only be staged or unstaged as a whole"));
    }
    let hunk = file
        .hunks
        .iter()
        .find(|h| h.id == hunk_id)
        .ok_or_else(|| Error::msg("the file changed since it was displayed; refresh and try again"))?;
    let body = &hunk.raw_lines[1..];
    if let Some(sel) = selected {
        if sel.iter().any(|&i| i >= body.len()) {
            return Err(Error::msg("line selection is out of range; refresh and try again"));
        }
    }
    let is_sel = |i: usize| selected.map_or(true, |s| s.contains(&i));
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut last_kept = false;
    let (mut old_count, mut new_count, mut changes) = (0u32, 0u32, 0u32);
    for (i, raw) in body.iter().enumerate() {
        let kind = raw.first().copied().unwrap_or(b' ');
        let rest = if raw.is_empty() { &raw[..] } else { &raw[1..] };
        let as_context = || {
            let mut v = vec![b' '];
            v.extend_from_slice(rest);
            v
        };
        match kind {
            b'-' | b'+' => {
                let is_del = kind == b'-';
                let keep_as_change = is_sel(i);
                let to_context = !keep_as_change && (is_del == forward);
                if keep_as_change {
                    out.push(raw.clone());
                    changes += 1;
                    if is_del {
                        old_count += 1;
                    } else {
                        new_count += 1;
                    }
                    last_kept = true;
                } else if to_context {
                    out.push(as_context());
                    old_count += 1;
                    new_count += 1;
                    last_kept = true;
                } else {
                    last_kept = false;
                }
            }
            b'\\' => {
                if last_kept {
                    out.push(raw.clone());
                }
            }
            _ => {
                out.push(as_context());
                old_count += 1;
                new_count += 1;
                last_kept = true;
            }
        }
    }
    if changes == 0 {
        return Err(Error::msg("no changed lines selected"));
    }
    // A "\ No newline" marker may only follow the final line of its side.
    for (i, l) in out.iter().enumerate() {
        if l.first() == Some(&b'\\') && i + 1 < out.len() && out[i + 1].first() != Some(&b'\\') {
            let prev_is_context = i > 0 && out[i - 1].first() == Some(&b' ');
            if prev_is_context {
                return Err(Error::msg("this selection splits the last line of the file; stage the whole hunk instead"));
            }
        }
    }
    let fix = |start: u32, count: u32| if count > 0 && start == 0 { 1 } else { start };
    let path = quote_path(&file.path);
    let header_path = |prefix: &str| {
        if path.starts_with('"') {
            format!("\"{prefix}{}", &path[1..])
        } else {
            format!("{prefix}{path}")
        }
    };
    let mut patch = Vec::new();
    patch.extend_from_slice(format!("diff --git {} {}\n", header_path("a/"), header_path("b/")).as_bytes());
    patch.extend_from_slice(format!("--- {}\n+++ {}\n", header_path("a/"), header_path("b/")).as_bytes());
    patch.extend_from_slice(
        format!("@@ -{},{} +{},{} @@\n", fix(hunk.old_start, old_count), old_count, fix(hunk.new_start, new_count), new_count).as_bytes(),
    );
    for l in out {
        patch.extend_from_slice(&l);
        patch.push(b'\n');
    }
    Ok(patch)
}

/// Stage, unstage or discard one hunk (or selected lines of it).
pub fn apply_lines(
    repo: &Repo,
    path: &str,
    action: LineAction,
    hunk_id: &str,
    selected: Option<&[usize]>,
    context: u32,
) -> Result<()> {
    let staged_side = action == LineAction::Unstage;
    let file = diff::wip_file_diff(repo, path, None, staged_side, false, context)?
        .ok_or_else(|| Error::msg("no changes left in this file; refresh"))?;
    let forward = action == LineAction::Stage;
    let patch = build_partial_patch(&file, hunk_id, selected, forward)?;
    let mut cmd = repo.cmd().arg("apply").arg("--recount").arg("--whitespace=nowarn");
    if context == 0 {
        cmd = cmd.arg("--unidiff-zero");
    }
    cmd = match action {
        LineAction::Stage => cmd.arg("--cached"),
        LineAction::Unstage => cmd.args(["--cached", "--reverse"]),
        LineAction::Discard => cmd.arg("--reverse"),
    };
    cmd.arg("-").stdin(patch).run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{parse, ParseOptions};

    const D: &[u8] = b"diff --git a/f.txt b/f.txt\n--- a/f.txt\n+++ b/f.txt\n@@ -1,4 +1,4 @@\n a\n-b\n-c\n+B\n+C\n d\n";

    fn file() -> FileDiff {
        parse(D, &ParseOptions::default()).remove(0)
    }

    #[test]
    fn forward_partial() {
        let f = file();
        let id = f.hunks[0].id.clone();
        // lines: 0 ' a', 1 '-b', 2 '-c', 3 '+B', 4 '+C', 5 ' d' → stage only "-b" and "+B".
        let p = String::from_utf8(build_partial_patch(&f, &id, Some(&[1, 3]), true).unwrap()).unwrap();
        assert!(p.contains("@@ -1,4 +1,4 @@\n a\n-b\n c\n+B\n d\n"), "{p}");
    }

    #[test]
    fn reverse_partial() {
        let f = file();
        let id = f.hunks[0].id.clone();
        // unstage only "+C": unselected additions become context, unselected deletions vanish.
        let p = String::from_utf8(build_partial_patch(&f, &id, Some(&[4]), false).unwrap()).unwrap();
        assert!(p.contains("@@ -1,3 +1,4 @@\n a\n B\n+C\n d\n"), "{p}");
    }

    #[test]
    fn stale_hunk_rejected() {
        let f = file();
        assert!(build_partial_patch(&f, "deadbeef", None, true).is_err());
    }

    #[test]
    fn quoting() {
        assert_eq!(quote_path("a b/[x].txt"), "a b/[x].txt");
        assert_eq!(quote_path("a\"b"), "\"a\\\"b\"");
    }
}
