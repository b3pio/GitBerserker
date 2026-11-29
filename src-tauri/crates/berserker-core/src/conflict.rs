//! Three-way conflict model for the merge editor.
//!
//! The three index stages (base, ours, theirs) are merged with `git merge-file --diff3` using an
//! unusually long marker so conflict markers already present in the file cannot be confused with
//! ours. The result is split into common text and conflict chunks; the UI picks a side per chunk or
//! edits the output, and `resolve` writes the file and stages it.

use crate::error::{Error, Result};
use crate::repo::{Repo, RepoState};
use serde::{Deserialize, Serialize};

const MARKER: usize = 41;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StageBlob {
    pub sha: String,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Chunk {
    Common { lines: Vec<String> },
    Conflict { index: usize, ours: Vec<String>, base: Vec<String>, theirs: Vec<String> },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictFile {
    pub path: String,
    pub code: String,
    pub base: Option<StageBlob>,
    pub ours: Option<StageBlob>,
    pub theirs: Option<StageBlob>,
    /// Binary, not valid UTF-8, a submodule or a symbolic link: only whole-file choices are offered.
    pub whole_file_only: bool,
    pub reason: Option<String>,
    pub eol: String,
    pub final_newline: bool,
    pub chunks: Vec<Chunk>,
    pub conflict_count: usize,
    pub ours_label: String,
    pub theirs_label: String,
}

fn split_lines(text: &str) -> (Vec<String>, bool) {
    let final_newline = text.ends_with('\n');
    let body = text.strip_suffix('\n').unwrap_or(text);
    if body.is_empty() && !final_newline {
        return (Vec::new(), false);
    }
    (body.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect(), final_newline)
}

fn detect_eol(text: &str) -> &'static str {
    let crlf = text.matches("\r\n").count();
    let lf = text.matches('\n').count();
    if crlf > 0 && crlf * 2 >= lf {
        "crlf"
    } else {
        "lf"
    }
}

pub fn stage_entries(repo: &Repo, path: &str) -> Result<(Option<StageBlob>, Option<StageBlob>, Option<StageBlob>)> {
    let out = repo.cmd().args(["ls-files", "-u", "-z", "--", path]).read_only().quiet().run()?;
    let (mut b, mut o, mut t) = (None, None, None);
    for rec in out.stdout.split(|c| *c == 0).filter(|s| !s.is_empty()) {
        let rec = String::from_utf8_lossy(rec);
        let Some((meta, _p)) = rec.split_once('\t') else { continue };
        let f: Vec<&str> = meta.split_whitespace().collect();
        if f.len() < 3 {
            continue;
        }
        let blob = StageBlob { mode: f[0].to_string(), sha: f[1].to_string() };
        match f[2] {
            "1" => b = Some(blob),
            "2" => o = Some(blob),
            "3" => t = Some(blob),
            _ => {}
        }
    }
    Ok((b, o, t))
}

fn blob(repo: &Repo, sha: &str) -> Result<Vec<u8>> {
    Ok(repo.cmd().args(["cat-file", "blob", sha]).read_only().quiet().run()?.stdout)
}

fn labels(repo: &Repo) -> (String, String) {
    let head = repo.head().ok().and_then(|h| h.branch).unwrap_or_else(|| "HEAD".to_string());
    match repo.state() {
        RepoState::Merging { head: m } => {
            let msg = std::fs::read_to_string(repo.gitdir.join("MERGE_MSG")).unwrap_or_default();
            let first = msg.lines().next().unwrap_or("").to_string();
            let theirs = first
                .split('\'')
                .nth(1)
                .map(str::to_string)
                .or_else(|| m.map(|s| s[..s.len().min(10)].to_string()))
                .unwrap_or_else(|| "incoming".into());
            (head, theirs)
        }
        RepoState::Rebasing { onto, head_name, .. } => {
            let onto = onto.map(|s| s[..s.len().min(10)].to_string()).unwrap_or_else(|| "upstream".into());
            (format!("{onto} (rebase base)"), head_name.unwrap_or_else(|| "commit being replayed".into()))
        }
        RepoState::CherryPicking { head: h } => (head, h.map(|s| format!("cherry-pick {}", &s[..s.len().min(10)])).unwrap_or_default()),
        RepoState::Reverting { head: h } => (head, h.map(|s| format!("revert {}", &s[..s.len().min(10)])).unwrap_or_default()),
        _ => (head, "incoming".into()),
    }
}

pub fn load(repo: &Repo, path: &str, code: &str) -> Result<ConflictFile> {
    let (base, ours, theirs) = stage_entries(repo, path)?;
    let (ours_label, theirs_label) = labels(repo);
    let mut cf = ConflictFile {
        path: path.to_string(),
        code: code.to_string(),
        base,
        ours,
        theirs,
        whole_file_only: false,
        reason: None,
        eol: "lf".into(),
        final_newline: true,
        chunks: Vec::new(),
        conflict_count: 0,
        ours_label,
        theirs_label,
    };
    let (Some(o), Some(t)) = (&cf.ours, &cf.theirs) else {
        cf.whole_file_only = true;
        cf.reason = Some(match (&cf.ours, &cf.theirs) {
            (None, _) => "deleted on our side, changed on theirs".into(),
            (_, None) => "changed on our side, deleted on theirs".into(),
            _ => "missing stages".into(),
        });
        return Ok(cf);
    };
    if o.mode == "160000" || t.mode == "160000" {
        cf.whole_file_only = true;
        cf.reason = Some("submodule conflict".into());
        return Ok(cf);
    }
    if [Some(o), Some(t), cf.base.as_ref()].into_iter().flatten().any(|s| s.mode == "120000") {
        cf.whole_file_only = true;
        cf.reason = Some("symbolic link".into());
        return Ok(cf);
    }
    let ours_b = blob(repo, &o.sha)?;
    let theirs_b = blob(repo, &t.sha)?;
    let base_b = match &cf.base {
        Some(b) => blob(repo, &b.sha)?,
        None => Vec::new(),
    };
    let is_binary = |b: &[u8]| b.iter().take(8000).any(|c| *c == 0);
    if is_binary(&ours_b) || is_binary(&theirs_b) || is_binary(&base_b) {
        cf.whole_file_only = true;
        cf.reason = Some("binary file".into());
        return Ok(cf);
    }
    if std::str::from_utf8(&ours_b).is_err() || std::str::from_utf8(&theirs_b).is_err() || std::str::from_utf8(&base_b).is_err() {
        cf.whole_file_only = true;
        cf.reason = Some("not UTF-8 text".into());
        return Ok(cf);
    }
    let dir = repo.data_dir()?.join(format!("merge-{}", crate::undo::new_id()));
    std::fs::create_dir_all(&dir)?;
    let (po, pb, pt) = (dir.join("ours"), dir.join("base"), dir.join("theirs"));
    std::fs::write(&po, &ours_b)?;
    std::fs::write(&pb, &base_b)?;
    std::fs::write(&pt, &theirs_b)?;
    let out = repo
        .cmd()
        .args(["merge-file", "-p", "--diff3", &format!("--marker-size={MARKER}"), "-L", "ours", "-L", "base", "-L", "theirs"])
        .arg(&po)
        .arg(&pb)
        .arg(&pt)
        .ok_codes(&(0..=127).collect::<Vec<i32>>())
        .read_only()
        .quiet()
        .run();
    let _ = std::fs::remove_dir_all(&dir);
    let out = out?;
    let merged = String::from_utf8_lossy(&out.stdout).into_owned();
    cf.eol = detect_eol(&String::from_utf8_lossy(&ours_b)).to_string();
    let (lines, final_newline) = split_lines(&merged);
    cf.final_newline = final_newline;
    cf.chunks = parse_chunks(&lines);
    cf.conflict_count = cf.chunks.iter().filter(|c| matches!(c, Chunk::Conflict { .. })).count();
    Ok(cf)
}

pub fn parse_chunks(lines: &[String]) -> Vec<Chunk> {
    let open = "<".repeat(MARKER);
    let mid_base = "|".repeat(MARKER);
    let sep = "=".repeat(MARKER);
    let close = ">".repeat(MARKER);
    let mut chunks = Vec::new();
    let mut common: Vec<String> = Vec::new();
    let mut i = 0;
    let mut index = 0;
    while i < lines.len() {
        let l = &lines[i];
        if l.starts_with(&open) && (l.len() == MARKER || l.as_bytes()[MARKER] == b' ') {
            if !common.is_empty() {
                chunks.push(Chunk::Common { lines: std::mem::take(&mut common) });
            }
            let (mut ours, mut base, mut theirs) = (Vec::new(), Vec::new(), Vec::new());
            let mut section = 0;
            i += 1;
            while i < lines.len() {
                let l = &lines[i];
                let is = |m: &str| l.starts_with(m) && (l.len() == MARKER || l.as_bytes()[MARKER] == b' ');
                if is(&mid_base) {
                    section = 1;
                } else if is(&sep) {
                    section = 2;
                } else if is(&close) {
                    break;
                } else {
                    match section {
                        0 => ours.push(l.clone()),
                        1 => base.push(l.clone()),
                        _ => theirs.push(l.clone()),
                    }
                }
                i += 1;
            }
            chunks.push(Chunk::Conflict { index, ours, base, theirs });
            index += 1;
        } else {
            common.push(l.clone());
        }
        i += 1;
    }
    if !common.is_empty() {
        chunks.push(Chunk::Common { lines: common });
    }
    chunks
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum WholeFileChoice {
    Ours,
    Theirs,
    /// Keep the file as it is in the working tree (resolved outside, or a modify/delete "keep").
    Keep,
    Delete,
}

/// Refuses a conflicted path whose merged text would be written through a symbolic link: a link stage, or a
/// link (or junction) anywhere on the way to it, which could point outside the repository.
pub fn check_writable(repo: &Repo, path: &str) -> Result<()> {
    let (base, ours, theirs) = stage_entries(repo, path)?;
    if [base, ours, theirs].into_iter().flatten().any(|s| s.mode == "120000") {
        return Err(Error::msg(format!("{path} is a symbolic link; pick ours or theirs for it as a whole")));
    }
    let mut at = repo.workdir.clone();
    for part in std::path::Path::new(path).components() {
        at.push(part);
        if at.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(Error::msg(format!("refusing to write {path}: {} is a symbolic link", at.strip_prefix(&repo.workdir).unwrap_or(&at).display())));
        }
    }
    Ok(())
}

/// Writes the merged text and stages it.
pub fn resolve_with_text(repo: &Repo, path: &str, text: &str, eol: &str, final_newline: bool) -> Result<()> {
    let mut body = text.replace("\r\n", "\n");
    if body.ends_with('\n') {
        body.pop();
    }
    let mut out = if eol == "crlf" { body.replace('\n', "\r\n") } else { body };
    if final_newline {
        out.push_str(if eol == "crlf" { "\r\n" } else { "\n" });
    }
    check_writable(repo, path)?;
    let full = repo.workdir.join(path);
    if let Some(p) = full.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(&full, out.as_bytes())?;
    repo.cmd().args(["add", "--", path]).run()?;
    Ok(())
}

pub fn resolve_whole(repo: &Repo, path: &str, choice: WholeFileChoice) -> Result<()> {
    match choice {
        WholeFileChoice::Ours | WholeFileChoice::Theirs => {
            let (_, ours, theirs) = stage_entries(repo, path)?;
            let side = if choice == WholeFileChoice::Ours { ours } else { theirs };
            if side.is_none() {
                repo.cmd().args(["rm", "--quiet", "--", path]).run()?;
                return Ok(());
            }
            let flag = if choice == WholeFileChoice::Ours { "--ours" } else { "--theirs" };
            repo.cmd().args(["checkout", flag, "--", path]).run()?;
            repo.cmd().args(["add", "--", path]).run()?;
        }
        WholeFileChoice::Keep => {
            if repo.workdir.join(path).exists() {
                repo.cmd().args(["add", "--", path]).run()?;
            } else {
                repo.cmd().args(["rm", "--quiet", "--", path]).run()?;
            }
        }
        WholeFileChoice::Delete => {
            repo.cmd().args(["rm", "--quiet", "--force", "--", path]).run()?;
        }
    }
    Ok(())
}

/// Text with every conflict resolved by `choices[index]` ("ours", "theirs", "both", "bothReversed", "base").
pub fn render(chunks: &[Chunk], choices: &[String]) -> Result<String> {
    let mut out: Vec<&str> = Vec::new();
    for c in chunks {
        match c {
            Chunk::Common { lines } => out.extend(lines.iter().map(String::as_str)),
            Chunk::Conflict { index, ours, base, theirs } => {
                let choice = choices.get(*index).map(String::as_str).unwrap_or("");
                match choice {
                    "ours" => out.extend(ours.iter().map(String::as_str)),
                    "theirs" => out.extend(theirs.iter().map(String::as_str)),
                    "base" => out.extend(base.iter().map(String::as_str)),
                    "both" => out.extend(ours.iter().chain(theirs).map(String::as_str)),
                    "bothReversed" => out.extend(theirs.iter().chain(ours).map(String::as_str)),
                    other => return Err(Error::msg(format!("conflict {} has no choice ({other:?})", index + 1))),
                }
            }
        }
    }
    Ok(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_from_markers() {
        let m = |c: char| c.to_string().repeat(MARKER);
        let lines: Vec<String> = vec![
            "a".into(),
            format!("{} ours", m('<')),
            "o1".into(),
            format!("{} base", m('|')),
            "b1".into(),
            m('='),
            "t1".into(),
            "t2".into(),
            format!("{} theirs", m('>')),
            "z".into(),
            "<<<<<<< not ours, a short marker inside the file".into(),
        ];
        let chunks = parse_chunks(&lines);
        assert_eq!(chunks.len(), 3);
        match &chunks[1] {
            Chunk::Conflict { ours, base, theirs, .. } => {
                assert_eq!(ours, &vec!["o1".to_string()]);
                assert_eq!(base, &vec!["b1".to_string()]);
                assert_eq!(theirs.len(), 2);
            }
            _ => panic!("expected conflict"),
        }
        let text = render(&chunks, &["both".into()]).unwrap();
        assert_eq!(text, "a\no1\nt1\nt2\nz\n<<<<<<< not ours, a short marker inside the file");
        assert!(render(&chunks, &[]).is_err());
    }
}
