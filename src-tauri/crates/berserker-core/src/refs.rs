use crate::error::Result;
use crate::repo::Repo;
use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RefKind {
    Local,
    Remote,
    Tag,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefInfo {
    pub name: String,
    /// `main`, `origin/main`, `v1.0`.
    pub short: String,
    pub kind: RefKind,
    /// Object the ref points at (the tag object for annotated tags).
    pub target: String,
    /// Commit the ref resolves to.
    pub commit: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub upstream_gone: bool,
    pub is_head: bool,
    pub remote: Option<String>,
    pub worktree_path: Option<String>,
    pub date: i64,
    pub subject: String,
    /// `origin/HEAD` style symbolic refs.
    pub symbolic_target: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StashInfo {
    pub index: u32,
    pub name: String,
    pub sha: String,
    pub parents: Vec<String>,
    pub message: String,
    pub time: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub name: String,
    pub fetch_url: Option<String>,
    pub push_url: Option<String>,
}

const REF_FORMAT: &str = "%(refname)%00%(objectname)%00%(objecttype)%00%(*objectname)%00%(upstream)%00%(upstream:track,nobracket)%00%(HEAD)%00%(worktreepath)%00%(creatordate:unix)%00%(symref)%00%(contents:subject)";

fn parse_track(track: &str) -> (u32, u32, bool) {
    if track == "gone" {
        return (0, 0, true);
    }
    let (mut ahead, mut behind) = (0, 0);
    for part in track.split(',') {
        let part = part.trim();
        if let Some(n) = part.strip_prefix("ahead ") {
            ahead = n.parse().unwrap_or(0);
        } else if let Some(n) = part.strip_prefix("behind ") {
            behind = n.parse().unwrap_or(0);
        }
    }
    (ahead, behind, false)
}

pub fn list_refs(repo: &Repo) -> Result<Vec<RefInfo>> {
    let out = repo
        .cmd()
        .args(["for-each-ref", &format!("--format={REF_FORMAT}"), "refs/heads", "refs/remotes", "refs/tags"])
        .read_only()
        .quiet()
        .run()?;
    let text = out.text();
    let mut refs = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\0').collect();
        if f.len() < 11 {
            continue;
        }
        let name = f[0].to_string();
        let (kind, short, remote) = if let Some(s) = name.strip_prefix("refs/heads/") {
            (RefKind::Local, s.to_string(), None)
        } else if let Some(s) = name.strip_prefix("refs/remotes/") {
            let remote = s.split('/').next().map(str::to_string);
            (RefKind::Remote, s.to_string(), remote)
        } else if let Some(s) = name.strip_prefix("refs/tags/") {
            (RefKind::Tag, s.to_string(), None)
        } else {
            continue;
        };
        let target = f[1].to_string();
        let commit = if f[2] == "tag" && !f[3].is_empty() { f[3].to_string() } else { target.clone() };
        let (ahead, behind, gone) = parse_track(f[5]);
        let upstream = Some(f[4]).filter(|s| !s.is_empty()).map(|s| s.trim_start_matches("refs/remotes/").to_string());
        refs.push(RefInfo {
            name,
            short,
            kind,
            target,
            commit,
            upstream,
            ahead,
            behind,
            upstream_gone: gone,
            is_head: f[6] == "*",
            remote,
            worktree_path: Some(f[7]).filter(|s| !s.is_empty()).map(str::to_string),
            date: f[8].parse().unwrap_or(0),
            symbolic_target: Some(f[9]).filter(|s| !s.is_empty()).map(str::to_string),
            subject: f[10..].join("\0"),
        });
    }
    Ok(refs)
}

pub fn list_stashes(repo: &Repo) -> Result<Vec<StashInfo>> {
    let out = repo
        .cmd()
        .args(["stash", "list", "--format=%H%x00%P%x00%gd%x00%gs%x00%ct"])
        .read_only()
        .quiet()
        .run()?;
    let mut list = Vec::new();
    for (i, line) in out.text().lines().enumerate() {
        let f: Vec<&str> = line.split('\0').collect();
        if f.len() < 5 {
            continue;
        }
        list.push(StashInfo {
            index: i as u32,
            sha: f[0].to_string(),
            parents: f[1].split_whitespace().map(str::to_string).collect(),
            name: f[2].to_string(),
            message: f[3].to_string(),
            time: f[4].parse().unwrap_or(0),
        });
    }
    Ok(list)
}

pub fn list_remotes(repo: &Repo) -> Result<Vec<RemoteInfo>> {
    let out = repo
        .cmd()
        .args(["config", "--get-regexp", r"^remote\..*\.(url|pushurl)$"])
        .ok_codes(&[0, 1])
        .read_only()
        .quiet()
        .run()?;
    let mut remotes: Vec<RemoteInfo> = Vec::new();
    for line in out.text().lines() {
        let Some((key, value)) = line.split_once(' ') else { continue };
        let Some(rest) = key.strip_prefix("remote.") else { continue };
        let (name, field) = match rest.rsplit_once('.') {
            Some(x) => x,
            None => continue,
        };
        let entry = match remotes.iter_mut().find(|r| r.name == name) {
            Some(e) => e,
            None => {
                remotes.push(RemoteInfo { name: name.to_string(), fetch_url: None, push_url: None });
                remotes.last_mut().unwrap()
            }
        };
        if field == "url" {
            entry.fetch_url = Some(value.to_string());
        } else {
            entry.push_url = Some(value.to_string());
        }
    }
    Ok(remotes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_parsing() {
        assert_eq!(parse_track("ahead 3, behind 2"), (3, 2, false));
        assert_eq!(parse_track("behind 7"), (0, 7, false));
        assert_eq!(parse_track("gone"), (0, 0, true));
        assert_eq!(parse_track(""), (0, 0, false));
    }
}
