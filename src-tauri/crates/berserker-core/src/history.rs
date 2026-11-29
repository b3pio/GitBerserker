use crate::encoding::TextEncoding;
use crate::error::Result;
use crate::log::{parse_log, Commit};
use crate::repo::Repo;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileRevision {
    pub commit: Commit,
    /// Path of the file in that commit (differs after renames).
    pub path: String,
    pub status: char,
}

/// Commits that touched `path`, following renames.
pub fn file_history(repo: &Repo, path: &str, limit: usize) -> Result<Vec<FileRevision>> {
    let out = repo
        .cmd()
        .args(["log", "--follow", "--name-status", &format!("--max-count={limit}"), "--format=%x1e%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%cn%x1f%ce%x1f%ct%x1f%s%x1f", "--", path])
        .read_only()
        .quiet()
        .run()?;
    let text = out.text();
    let mut revs = Vec::new();
    for rec in text.split('\u{1e}').filter(|r| !r.trim().is_empty()) {
        let (head, rest) = match rec.rfind('\u{1f}') {
            Some(i) => (&rec[..i], &rec[i + 1..]),
            None => (rec, ""),
        };
        let Some(commit) = parse_log(format!("\u{1e}{head}").as_bytes()).into_iter().next() else { continue };
        let mut status = 'M';
        let mut p = path.to_string();
        for line in rest.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() >= 2 {
                status = parts[0].chars().next().unwrap_or('M');
                p = parts.last().unwrap().to_string();
            }
        }
        revs.push(FileRevision { commit, path: p, status });
    }
    Ok(revs)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlameCommit {
    pub sha: String,
    pub author: String,
    pub author_time: i64,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlameLine {
    pub sha: String,
    pub line: u32,
    pub orig_line: u32,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Blame {
    pub lines: Vec<BlameLine>,
    pub commits: HashMap<String, BlameCommit>,
}

/// Porcelain blame; file lines are decoded as `enc`, commit fields as UTF-8.
pub fn parse_blame(raw: &[u8], enc: TextEncoding) -> Blame {
    let enc = enc.settle(raw);
    let mut lines = Vec::new();
    let mut commits: HashMap<String, BlameCommit> = HashMap::new();
    let mut cur_sha = String::new();
    let mut cur_line = (0u32, 0u32);
    for raw_line in raw.split(|b| *b == b'\n') {
        if let Some(content) = raw_line.strip_prefix(b"\t") {
            let content = content.strip_suffix(b"\r").unwrap_or(content);
            lines.push(BlameLine { sha: cur_sha.clone(), orig_line: cur_line.0, line: cur_line.1, text: enc.decode(content) });
            continue;
        }
        let l = String::from_utf8_lossy(raw_line);
        let l = l.as_ref();
        let mut parts = l.split(' ');
        let first = parts.next().unwrap_or("");
        if first.len() == 40 && first.bytes().all(|b| b.is_ascii_hexdigit()) {
            cur_sha = first.to_string();
            let o = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let f = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            cur_line = (o, f);
            commits.entry(cur_sha.clone()).or_insert_with(|| BlameCommit { sha: cur_sha.clone(), author: String::new(), author_time: 0, summary: String::new() });
            continue;
        }
        if let Some(c) = commits.get_mut(&cur_sha) {
            if let Some(v) = l.strip_prefix("author ") {
                c.author = v.to_string();
            } else if let Some(v) = l.strip_prefix("author-time ") {
                c.author_time = v.parse().unwrap_or(0);
            } else if let Some(v) = l.strip_prefix("summary ") {
                c.summary = v.to_string();
            }
        }
    }
    Blame { lines, commits }
}

pub fn blame(repo: &Repo, path: &str, rev: Option<&str>, enc: TextEncoding) -> Result<Blame> {
    let mut cmd = repo.cmd().args(["blame", "--porcelain", "-w"]);
    if let Some(r) = rev {
        cmd = cmd.arg(r);
    }
    let out = cmd.args(["--", path]).read_only().quiet().run()?;
    Ok(parse_blame(&out.stdout, enc))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blame_porcelain() {
        let sha = "a".repeat(40);
        let raw = format!("{sha} 1 1 2\nauthor Ann\nauthor-time 100\nsummary first\nfilename f\n\tline one\n{sha} 2 2\n\tline two\n");
        let b = parse_blame(raw.as_bytes(), TextEncoding::Utf8);
        let latin = parse_blame(format!("{sha} 1 1 1\nauthor Zo\u{eb}\n\tcaf").bytes().chain(*b"\xe9\n").collect::<Vec<u8>>().as_slice(), TextEncoding::from_label("windows-1252"));
        assert_eq!((latin.lines[0].text.as_str(), latin.commits[&sha].author.as_str()), ("caf\u{e9}", "Zo\u{eb}"));
        assert_eq!(b.lines.len(), 2);
        assert_eq!(b.lines[1].line, 2);
        assert_eq!(b.commits[&sha].author, "Ann");
        assert_eq!(b.commits[&sha].summary, "first");
    }
}
