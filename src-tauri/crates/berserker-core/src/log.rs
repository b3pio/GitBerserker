use crate::error::Result;
use crate::repo::Repo;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub sha: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub author_time: i64,
    pub committer_name: String,
    pub committer_email: String,
    pub commit_time: i64,
    pub subject: String,
}

#[derive(Debug, Clone, Default)]
pub struct LogQuery {
    pub limit: usize,
    /// Explicit revisions; empty = all branches, remotes, tags and HEAD.
    pub revs: Vec<String>,
    pub include_remotes: bool,
    pub include_tags: bool,
    pub first_parent: bool,
    pub paths: Vec<String>,
    pub follow: bool,
    pub grep: Option<String>,
    pub author: Option<String>,
    pub pickaxe: Option<String>,
    /// Full ref names left out as starting points (their commits still show when another ref reaches them).
    pub hidden: Vec<String>,
    /// When set, only these refs (and HEAD) are starting points.
    pub solo: Vec<String>,
}

/// Starting points for a filtered history: the shown kinds of refs, minus hidden ones or only soloed ones,
/// plus HEAD so the checked-out branch and its work in progress always show.
fn filtered_starts(repo: &Repo, q: &LogQuery) -> Result<Vec<String>> {
    let mut namespaces = vec!["refs/heads"];
    if q.include_remotes {
        namespaces.push("refs/remotes");
    }
    if q.include_tags {
        namespaces.push("refs/tags");
    }
    let out = repo.cmd().args(["for-each-ref", "--format=%(refname)"]).args(&namespaces).read_only().quiet().run()?;
    let mut starts: Vec<String> = out
        .text()
        .lines()
        .map(str::trim)
        .filter(|r| !r.is_empty() && !r.ends_with("/HEAD"))
        .filter(|r| if q.solo.is_empty() { !q.hidden.iter().any(|h| h == r) } else { q.solo.iter().any(|s| s == r) })
        .map(str::to_string)
        .collect();
    if repo.rev_parse("HEAD")?.is_some() {
        starts.push("HEAD".into());
    }
    Ok(starts)
}

const FORMAT: &str = "--format=%x1e%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%cn%x1f%ce%x1f%ct%x1f%s";

pub fn parse_log(raw: &[u8]) -> Vec<Commit> {
    let text = String::from_utf8_lossy(raw);
    let mut out = Vec::new();
    for rec in text.split('\u{1e}') {
        let rec = rec.trim_end_matches(['\n', '\r']);
        if rec.is_empty() {
            continue;
        }
        let f: Vec<&str> = rec.split('\u{1f}').collect();
        if f.len() < 9 {
            continue;
        }
        out.push(Commit {
            sha: f[0].to_string(),
            parents: f[1].split_whitespace().map(str::to_string).collect(),
            author_name: f[2].to_string(),
            author_email: f[3].to_string(),
            author_time: f[4].parse().unwrap_or(0),
            committer_name: f[5].to_string(),
            committer_email: f[6].to_string(),
            commit_time: f[7].parse().unwrap_or(0),
            subject: f[8..].join("\u{1f}"),
        });
    }
    out
}

/// Returns up to `limit` commits in date order (children always before parents) and whether more exist.
pub fn log(repo: &Repo, q: &LogQuery) -> Result<(Vec<Commit>, bool)> {
    let mut cmd = repo.cmd().args(["log", "--date-order", FORMAT, "--no-show-signature"]);
    if q.limit > 0 {
        cmd = cmd.arg(format!("--max-count={}", q.limit + 1));
    }
    if q.first_parent {
        cmd = cmd.arg("--first-parent");
    }
    if q.follow {
        cmd = cmd.arg("--follow");
    }
    if let Some(g) = &q.grep {
        cmd = cmd.args(["--regexp-ignore-case", "--fixed-strings"]).arg(format!("--grep={g}"));
    }
    if let Some(a) = &q.author {
        cmd = cmd.arg(format!("--author={a}"));
    }
    if let Some(p) = &q.pickaxe {
        cmd = cmd.arg(format!("-S{p}"));
    }
    if q.revs.is_empty() && (!q.hidden.is_empty() || !q.solo.is_empty()) {
        // From stdin: thousands of refs would overflow the Windows command line.
        let starts = filtered_starts(repo, q)?;
        if starts.is_empty() {
            return Ok((Vec::new(), false));
        }
        cmd = cmd.arg("--stdin").stdin(starts.join("\n") + "\n");
    } else if q.revs.is_empty() {
        cmd = cmd.arg("--branches");
        if q.include_remotes {
            cmd = cmd.arg("--remotes");
        }
        if q.include_tags {
            cmd = cmd.arg("--tags");
        }
        if repo.rev_parse("HEAD")?.is_some() {
            cmd = cmd.arg("HEAD");
        }
    } else {
        cmd = cmd.arg("--end-of-options").args(&q.revs);
    }
    cmd = cmd.arg("--");
    if !q.paths.is_empty() {
        cmd = cmd.args(&q.paths);
    }
    // An empty repository has nothing to walk: git exits 128 with "does not have any commits yet".
    let out = cmd.ok_codes(&[0, 128]).read_only().quiet().run()?;
    if out.code == 128 {
        let err = out.stderr_text();
        if err.contains("does not have any commits") || err.contains("bad default revision") || out.stdout.is_empty() {
            return Ok((Vec::new(), false));
        }
        return Err(crate::error::Error::msg(err.trim().to_string()));
    }
    let mut commits = parse_log(&out.stdout);
    let more = q.limit > 0 && commits.len() > q.limit;
    if more {
        commits.truncate(q.limit);
    }
    Ok((commits, more))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitDetail {
    pub commit: Commit,
    pub body: String,
    pub refs: Vec<String>,
    pub signature: Option<String>,
}

pub fn commit_detail(repo: &Repo, sha: &str) -> Result<CommitDetail> {
    let out = repo
        .cmd()
        .args(["show", "-s", "--no-show-signature", "--format=%x1e%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%cn%x1f%ce%x1f%ct%x1f%s%x1d%B%x1d%D%x1d%G?", "--end-of-options", sha])
        .read_only()
        .quiet()
        .run()?;
    let text = out.text();
    let mut parts = text.splitn(4, '\u{1d}');
    let head = parts.next().unwrap_or_default();
    let body = parts.next().unwrap_or_default().trim_end().to_string();
    let refs = parts.next().unwrap_or_default().split(", ").filter(|s| !s.trim().is_empty()).map(|s| s.trim().to_string()).collect();
    let sig = parts.next().unwrap_or_default().trim().to_string();
    let commit = parse_log(head.as_bytes()).into_iter().next().ok_or_else(|| crate::error::Error::msg(format!("commit {sha} not found")))?;
    Ok(CommitDetail { commit, body, refs, signature: (sig != "N" && !sig.is_empty()).then_some(sig) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_records() {
        let raw = "\u{1e}aaa\u{1f}bbb ccc\u{1f}Ann\u{1f}a@x\u{1f}10\u{1f}Cid\u{1f}c@x\u{1f}11\u{1f}Merge [x] thing\n\u{1e}bbb\u{1f}\u{1f}Ann\u{1f}a@x\u{1f}5\u{1f}Ann\u{1f}a@x\u{1f}6\u{1f}root\n";
        let c = parse_log(raw.as_bytes());
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].parents, vec!["bbb", "ccc"]);
        assert_eq!(c[0].subject, "Merge [x] thing");
        assert!(c[1].parents.is_empty());
        assert_eq!(c[1].commit_time, 6);
    }
}
