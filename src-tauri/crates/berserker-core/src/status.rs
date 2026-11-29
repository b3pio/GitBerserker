use crate::error::Result;
use crate::repo::Repo;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub path: String,
    pub orig_path: Option<String>,
    /// One of A M D R C T U ? (porcelain letters).
    pub status: char,
    pub submodule: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub branch: Option<String>,
    pub oid: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub staged: Vec<FileChange>,
    pub unstaged: Vec<FileChange>,
    pub untracked: Vec<FileChange>,
    pub conflicted: Vec<ConflictEntry>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConflictEntry {
    pub path: String,
    /// DD AU UD UA DU AA UU.
    pub code: String,
    pub description: String,
}

impl Status {
    pub fn is_clean(&self) -> bool {
        self.staged.is_empty() && self.unstaged.is_empty() && self.untracked.is_empty() && self.conflicted.is_empty()
    }
    pub fn change_count(&self) -> usize {
        let mut paths: Vec<&str> = self.staged.iter().chain(&self.unstaged).chain(&self.untracked).map(|c| c.path.as_str()).collect();
        paths.extend(self.conflicted.iter().map(|c| c.path.as_str()));
        paths.sort_unstable();
        paths.dedup();
        paths.len()
    }
}

fn conflict_description(code: &str) -> &'static str {
    match code {
        "DD" => "deleted by both",
        "AU" => "added by us",
        "UD" => "deleted by them",
        "UA" => "added by them",
        "DU" => "deleted by us",
        "AA" => "added by both",
        "UU" => "modified by both",
        _ => "conflict",
    }
}

pub fn status(repo: &Repo) -> Result<Status> {
    let out = repo
        .cmd()
        .args(["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all", "--ignore-submodules=dirty"])
        .read_only()
        .quiet()
        .run()?;
    Ok(parse_status(&out.stdout))
}

/// Ignored files in the working tree; a wholly ignored folder is one entry ending in `/`.
pub fn ignored(repo: &Repo) -> Result<Vec<String>> {
    let out = repo.cmd().args(["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"]).read_only().quiet().run()?;
    let mut list: Vec<String> = out.stdout.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect();
    list.sort();
    Ok(list)
}

pub fn parse_status(raw: &[u8]) -> Status {
    let mut st = Status::default();
    let fields: Vec<&[u8]> = raw.split(|b| *b == 0).collect();
    let mut i = 0;
    while i < fields.len() {
        let f = String::from_utf8_lossy(fields[i]).into_owned();
        i += 1;
        if f.is_empty() {
            continue;
        }
        if let Some(h) = f.strip_prefix("# ") {
            if let Some(v) = h.strip_prefix("branch.oid ") {
                st.oid = (v != "(initial)").then(|| v.to_string());
            } else if let Some(v) = h.strip_prefix("branch.head ") {
                st.branch = (v != "(detached)").then(|| v.to_string());
            } else if let Some(v) = h.strip_prefix("branch.upstream ") {
                st.upstream = Some(v.to_string());
            } else if let Some(v) = h.strip_prefix("branch.ab ") {
                for p in v.split_whitespace() {
                    if let Some(n) = p.strip_prefix('+') {
                        st.ahead = n.parse().unwrap_or(0);
                    } else if let Some(n) = p.strip_prefix('-') {
                        st.behind = n.parse().unwrap_or(0);
                    }
                }
            }
            continue;
        }
        let kind = f.as_bytes()[0];
        match kind {
            b'1' | b'2' => {
                // 1 XY sub mH mI mW hH hI path   |  2 XY sub mH mI mW hH hI Xscore path \0 origPath
                let parts: Vec<&str> = f.splitn(if kind == b'1' { 9 } else { 10 }, ' ').collect();
                let n = parts.len();
                if n < 9 {
                    continue;
                }
                let xy: Vec<char> = parts[1].chars().collect();
                let submodule = parts[2].starts_with('S');
                let path = parts[n - 1].to_string();
                let orig = if kind == b'2' {
                    let o = fields.get(i).map(|b| String::from_utf8_lossy(b).into_owned());
                    i += 1;
                    o
                } else {
                    None
                };
                let (x, y) = (xy.first().copied().unwrap_or('.'), xy.get(1).copied().unwrap_or('.'));
                if x != '.' {
                    st.staged.push(FileChange { path: path.clone(), orig_path: orig.clone(), status: x, submodule });
                }
                if y != '.' {
                    // The worktree side of a rename is reported against the index path.
                    st.unstaged.push(FileChange { path, orig_path: None, status: y, submodule });
                }
            }
            b'u' => {
                let parts: Vec<&str> = f.splitn(11, ' ').collect();
                if parts.len() < 11 {
                    continue;
                }
                let code = parts[1].to_string();
                st.conflicted.push(ConflictEntry {
                    path: parts[10].to_string(),
                    description: conflict_description(&code).to_string(),
                    code,
                });
            }
            b'?' => {
                st.untracked.push(FileChange { path: f[2..].to_string(), orig_path: None, status: '?', submodule: false });
            }
            _ => {}
        }
    }
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_v2() {
        let raw = b"# branch.oid 1234\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0\
1 M. N... 100644 100644 100644 aaa bbb src/a b.rs\0\
1 .M N... 100644 100644 100644 aaa aaa [x]/y.lua\0\
2 R. N... 100644 100644 100644 aaa aaa R100 new name.txt\0old name.txt\0\
u UU N... 100644 100644 100644 100644 h1 h2 h3 conf.txt\0\
? untracked [1].txt\0";
        let st = parse_status(raw);
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert_eq!((st.ahead, st.behind), (2, 1));
        assert_eq!(st.staged.len(), 2);
        assert_eq!(st.staged[0].path, "src/a b.rs");
        assert_eq!(st.staged[1].status, 'R');
        assert_eq!(st.staged[1].orig_path.as_deref(), Some("old name.txt"));
        assert_eq!(st.unstaged[0].path, "[x]/y.lua");
        assert_eq!(st.conflicted[0].path, "conf.txt");
        assert_eq!(st.conflicted[0].code, "UU");
        assert_eq!(st.untracked[0].path, "untracked [1].txt");
        assert_eq!(st.change_count(), 5);
    }
}
