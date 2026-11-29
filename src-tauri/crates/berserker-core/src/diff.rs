use crate::encoding::TextEncoding;
use crate::error::Result;
use crate::repo::Repo;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    /// ' ', '+', '-' or '\\' (no newline marker).
    pub kind: char,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    /// Fingerprint of the raw hunk; partial staging refuses to act if it no longer matches.
    pub id: String,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub section: String,
    pub lines: Vec<DiffLine>,
    #[serde(skip)]
    pub raw_lines: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    /// A D M R C T.
    pub status: char,
    pub old_mode: Option<String>,
    pub new_mode: Option<String>,
    pub similarity: Option<u32>,
    pub binary: bool,
    pub submodule: bool,
    pub additions: u32,
    pub deletions: u32,
    pub truncated: bool,
    pub hunks: Vec<Hunk>,
    #[serde(skip)]
    pub raw_header: Vec<Vec<u8>>,
}

impl FileDiff {
    fn new() -> Self {
        FileDiff {
            path: String::new(),
            old_path: None,
            new_path: None,
            status: 'M',
            old_mode: None,
            new_mode: None,
            similarity: None,
            binary: false,
            submodule: false,
            additions: 0,
            deletions: 0,
            truncated: false,
            hunks: Vec::new(),
            raw_header: Vec::new(),
        }
    }
}

pub fn fingerprint(parts: &[&[u8]]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for p in parts {
        for b in p.iter().chain(b"\n") {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    format!("{h:016x}")
}

/// Undo git's C-style path quoting (`"a\"b\303\251"` → bytes).
pub fn unquote(raw: &[u8]) -> Vec<u8> {
    if raw.len() < 2 || raw[0] != b'"' || raw[raw.len() - 1] != b'"' {
        return raw.to_vec();
    }
    let s = &raw[1..raw.len() - 1];
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'\\' && i + 1 < s.len() {
            let c = s[i + 1];
            match c {
                b'0'..=b'7' if i + 4 <= s.len() && s[i + 1..i + 4].iter().all(|d| (b'0'..=b'7').contains(d)) => {
                    let v = s[i + 1..i + 4].iter().fold(0u32, |acc, d| acc * 8 + (d - b'0') as u32);
                    out.push(v as u8);
                    i += 4;
                    continue;
                }
                b'n' => out.push(b'\n'),
                b't' => out.push(b'\t'),
                b'r' => out.push(b'\r'),
                b'a' => out.push(7),
                b'b' => out.push(8),
                b'f' => out.push(12),
                b'v' => out.push(11),
                other => out.push(other),
            }
            i += 2;
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

fn path_of(raw: &[u8]) -> Option<String> {
    let raw = strip_cr(raw);
    let raw = raw.strip_suffix(b"\t").unwrap_or(raw);
    if raw == b"/dev/null" {
        return None;
    }
    let p = unquote(raw);
    let p = p.strip_prefix(b"a/").or_else(|| p.strip_prefix(b"b/")).map(<[u8]>::to_vec).unwrap_or(p);
    Some(String::from_utf8_lossy(&p).into_owned())
}

fn plain_path(raw: &[u8]) -> String {
    String::from_utf8_lossy(&unquote(strip_cr(raw))).into_owned()
}

fn strip_cr(b: &[u8]) -> &[u8] {
    b.strip_suffix(b"\r").unwrap_or(b)
}

/// Paths from `diff --git a/X b/Y` when no other header names them (mode-only or binary changes).
fn paths_from_git_line(rest: &[u8]) -> (Option<String>, Option<String>) {
    if rest.first() == Some(&b'"') {
        // Quoted: "a/x" "b/y" (either may be unquoted).
        let mut parts = Vec::new();
        let mut i = 0;
        while i < rest.len() {
            if rest[i] == b'"' {
                let mut j = i + 1;
                while j < rest.len() && !(rest[j] == b'"' && rest[j - 1] != b'\\') {
                    j += 1;
                }
                parts.push(&rest[i..(j + 1).min(rest.len())]);
                i = j + 2;
            } else {
                let j = rest[i..].iter().position(|b| *b == b' ').map(|p| i + p).unwrap_or(rest.len());
                parts.push(&rest[i..j]);
                i = j + 1;
            }
        }
        return (parts.first().and_then(|p| path_of(p)), parts.get(1).and_then(|p| path_of(p)));
    }
    let n = rest.len();
    if n >= 5 && (n - 5) % 2 == 0 {
        let half = (n - 5) / 2;
        let a = &rest[..2 + half];
        let b = &rest[2 + half + 1..];
        if a.starts_with(b"a/") && b.starts_with(b"b/") && a[2..] == b[2..] {
            let p = String::from_utf8_lossy(&a[2..]).into_owned();
            return (Some(p.clone()), Some(p));
        }
    }
    (None, None)
}

fn parse_range(s: &str) -> (u32, u32) {
    match s.split_once(',') {
        Some((a, b)) => (a.parse().unwrap_or(0), b.parse().unwrap_or(0)),
        None => (s.parse().unwrap_or(0), 1),
    }
}

pub struct ParseOptions {
    pub max_lines: usize,
    /// Of the file contents; paths and headers are always UTF-8.
    pub encoding: TextEncoding,
}

impl Default for ParseOptions {
    fn default() -> Self {
        ParseOptions { max_lines: 60_000, encoding: TextEncoding::Utf8 }
    }
}

pub fn parse(raw: &[u8], opts: &ParseOptions) -> Vec<FileDiff> {
    let enc = opts.encoding.settle(raw);
    let mut files: Vec<FileDiff> = Vec::new();
    let mut lines: Vec<&[u8]> = raw.split(|b| *b == b'\n').collect();
    if lines.last().map_or(false, |l| l.is_empty()) {
        lines.pop();
    }
    let mut cur: Option<FileDiff> = None;
    let mut in_hunk = false;
    let mut in_binary_patch = false;
    let (mut old_left, mut new_left) = (0u32, 0u32);
    let (mut old_no, mut new_no) = (0u32, 0u32);
    let mut total_lines = 0usize;

    let finish = |f: Option<FileDiff>, files: &mut Vec<FileDiff>| {
        if let Some(mut f) = f {
            if f.path.is_empty() {
                f.path = f.new_path.clone().or_else(|| f.old_path.clone()).unwrap_or_default();
            }
            files.push(f);
        }
    };

    for line in lines {
        if line.starts_with(b"diff --git ") {
            finish(cur.take(), &mut files);
            let mut f = FileDiff::new();
            let (a, b) = paths_from_git_line(strip_cr(&line[11..]));
            f.old_path = a;
            f.new_path = b;
            f.raw_header.push(line.to_vec());
            cur = Some(f);
            in_hunk = false;
            in_binary_patch = false;
            continue;
        }
        let Some(f) = cur.as_mut() else { continue };
        if in_binary_patch {
            continue;
        }
        if in_hunk {
            let first = line.first().copied();
            let counts_left = old_left > 0 || new_left > 0;
            match first {
                Some(b'\\') => {
                    if let Some(h) = f.hunks.last_mut() {
                        h.raw_lines.push(line.to_vec());
                        h.lines.push(DiffLine { kind: '\\', old_no: None, new_no: None, text: String::from_utf8_lossy(&line[1..]).trim().to_string() });
                    }
                    continue;
                }
                Some(b' ') | Some(b'+') | Some(b'-') | None if counts_left => {
                    let kind = match first {
                        Some(b'+') => '+',
                        Some(b'-') => '-',
                        _ => ' ',
                    };
                    let body = if line.is_empty() { &line[..] } else { &line[1..] };
                    let (o, n) = match kind {
                        '+' => {
                            new_left = new_left.saturating_sub(1);
                            new_no += 1;
                            f.additions += 1;
                            (None, Some(new_no))
                        }
                        '-' => {
                            old_left = old_left.saturating_sub(1);
                            old_no += 1;
                            f.deletions += 1;
                            (Some(old_no), None)
                        }
                        _ => {
                            old_left = old_left.saturating_sub(1);
                            new_left = new_left.saturating_sub(1);
                            old_no += 1;
                            new_no += 1;
                            (Some(old_no), Some(new_no))
                        }
                    };
                    total_lines += 1;
                    if let Some(h) = f.hunks.last_mut() {
                        h.raw_lines.push(if line.is_empty() { b" ".to_vec() } else { line.to_vec() });
                        if total_lines <= opts.max_lines {
                            h.lines.push(DiffLine { kind, old_no: o, new_no: n, text: enc.decode(strip_cr(body)) });
                        } else {
                            f.truncated = true;
                        }
                    }
                    continue;
                }
                _ => {
                    in_hunk = false;
                }
            }
        }
        if line.starts_with(b"@@ ") {
            let text = enc.decode(line);
            let inner = text.trim_start_matches("@@ ");
            let (ranges, section) = match inner.split_once(" @@") {
                Some((r, s)) => (r.to_string(), s.trim().to_string()),
                None => (inner.to_string(), String::new()),
            };
            let mut it = ranges.split_whitespace();
            let (os, ol) = parse_range(it.next().unwrap_or("-0").trim_start_matches('-'));
            let (ns, nl) = parse_range(it.next().unwrap_or("+0").trim_start_matches('+'));
            old_left = ol;
            new_left = nl;
            old_no = if ol == 0 { os } else { os.saturating_sub(1) };
            new_no = if nl == 0 { ns } else { ns.saturating_sub(1) };
            f.hunks.push(Hunk {
                id: String::new(),
                old_start: os,
                old_lines: ol,
                new_start: ns,
                new_lines: nl,
                section,
                lines: Vec::new(),
                raw_lines: vec![line.to_vec()],
            });
            in_hunk = true;
            continue;
        }
        // Header lines.
        f.raw_header.push(line.to_vec());
        let l = strip_cr(line);
        if let Some(v) = l.strip_prefix(b"old mode ") {
            f.old_mode = Some(String::from_utf8_lossy(v).into_owned());
        } else if let Some(v) = l.strip_prefix(b"new mode ") {
            f.new_mode = Some(String::from_utf8_lossy(v).into_owned());
            let kind = |m: &Option<String>| m.as_deref().map(|m| m.get(..2).unwrap_or(m).to_string());
            if kind(&f.old_mode) != kind(&f.new_mode) {
                f.status = 'T';
            }
        } else if let Some(v) = l.strip_prefix(b"new file mode ") {
            f.status = 'A';
            f.new_mode = Some(String::from_utf8_lossy(v).into_owned());
            f.old_path = None;
        } else if let Some(v) = l.strip_prefix(b"deleted file mode ") {
            f.status = 'D';
            f.old_mode = Some(String::from_utf8_lossy(v).into_owned());
            f.new_path = None;
        } else if let Some(v) = l.strip_prefix(b"similarity index ") {
            f.similarity = String::from_utf8_lossy(v).trim_end_matches('%').parse().ok();
        } else if let Some(v) = l.strip_prefix(b"rename from ") {
            f.status = 'R';
            f.old_path = Some(plain_path(v));
        } else if let Some(v) = l.strip_prefix(b"rename to ") {
            f.status = 'R';
            f.new_path = Some(plain_path(v));
        } else if let Some(v) = l.strip_prefix(b"copy from ") {
            f.status = 'C';
            f.old_path = Some(plain_path(v));
        } else if let Some(v) = l.strip_prefix(b"copy to ") {
            f.status = 'C';
            f.new_path = Some(plain_path(v));
        } else if let Some(v) = l.strip_prefix(b"index ") {
            if String::from_utf8_lossy(v).ends_with(" 160000") {
                f.submodule = true;
            }
        } else if let Some(v) = l.strip_prefix(b"--- ") {
            if f.status != 'A' {
                f.old_path = path_of(v).or(f.old_path.take());
            }
        } else if let Some(v) = l.strip_prefix(b"+++ ") {
            if f.status != 'D' {
                f.new_path = path_of(v).or(f.new_path.take());
            }
        } else if l.starts_with(b"Binary files ") {
            f.binary = true;
        } else if l == b"GIT binary patch" {
            f.binary = true;
            in_binary_patch = true;
        }
    }
    finish(cur.take(), &mut files);
    for f in &mut files {
        if f.submodule || f.new_mode.as_deref() == Some("160000") || f.old_mode.as_deref() == Some("160000") {
            f.submodule = true;
        }
        f.path = f.new_path.clone().or_else(|| f.old_path.clone()).unwrap_or_default();
        for h in &mut f.hunks {
            let parts: Vec<&[u8]> = h.raw_lines.iter().map(Vec::as_slice).collect();
            h.id = fingerprint(&parts);
        }
    }
    files
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: char,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
    pub binary: bool,
}

/// `--name-status -z` and `--numstat -z` outputs combined.
pub fn parse_name_status(raw: &[u8]) -> Vec<ChangedFile> {
    let f: Vec<&[u8]> = raw.split(|b| *b == 0).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < f.len() {
        let code = String::from_utf8_lossy(f[i]).trim().to_string();
        i += 1;
        if code.is_empty() {
            continue;
        }
        let letter = code.chars().next().unwrap_or('M');
        if letter == 'R' || letter == 'C' {
            let old = f.get(i).map(|b| String::from_utf8_lossy(b).into_owned());
            let new = f.get(i + 1).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
            i += 2;
            out.push(ChangedFile { path: new, old_path: old, status: letter, additions: None, deletions: None, binary: false });
        } else {
            let p = f.get(i).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
            i += 1;
            out.push(ChangedFile { path: p, old_path: None, status: letter, additions: None, deletions: None, binary: false });
        }
    }
    out
}

pub fn merge_numstat(files: &mut [ChangedFile], raw: &[u8]) {
    let f: Vec<&[u8]> = raw.split(|b| *b == 0).collect();
    let mut i = 0;
    while i < f.len() {
        let rec = String::from_utf8_lossy(f[i]).into_owned();
        i += 1;
        if rec.trim().is_empty() {
            continue;
        }
        let mut parts = rec.splitn(3, '\t');
        let add = parts.next().unwrap_or("");
        let del = parts.next().unwrap_or("");
        let path_part = parts.next().unwrap_or("");
        let path = if path_part.is_empty() {
            // Rename: the next two fields are old and new paths.
            let new = f.get(i + 1).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
            i += 2;
            new
        } else {
            path_part.to_string()
        };
        if let Some(cf) = files.iter_mut().find(|c| c.path == path) {
            cf.binary = add == "-" && del == "-";
            cf.additions = add.parse().ok();
            cf.deletions = del.parse().ok();
        }
    }
}

const DIFF_FLAGS: [&str; 3] = ["--no-color", "--no-ext-diff", "--no-textconv"];

/// How a diff is shown. Staging always works on the exact diff, so these never reach `stage`.
#[derive(Debug, Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ViewOptions {
    pub context: u32,
    /// `-w`: changes that only touch whitespace disappear.
    pub ignore_whitespace: bool,
    #[serde(skip)]
    pub encoding: TextEncoding,
}

impl ViewOptions {
    fn parse_options(&self) -> ParseOptions {
        ParseOptions { encoding: self.encoding, ..Default::default() }
    }
}

fn view_args(o: &ViewOptions) -> Vec<String> {
    let mut v = vec![format!("-U{}", o.context)];
    if o.ignore_whitespace {
        v.push("-w".into());
    }
    v
}

pub fn commit_file_diff_view(repo: &Repo, sha: &str, path: &str, old_path: Option<&str>, o: &ViewOptions) -> Result<Option<FileDiff>> {
    let mut cmd = repo.cmd().args(["show", "--format=", "-M", "--diff-merges=first-parent", "-p"]).args(DIFF_FLAGS).args(view_args(o)).args(["--end-of-options", sha, "--"]);
    if let Some(p) = old_path {
        cmd = cmd.arg(p);
    }
    let out = cmd.arg(path).read_only().quiet().run()?;
    Ok(parse(&out.stdout, &o.parse_options()).into_iter().find(|f| f.path == path || f.old_path.as_deref() == Some(path)))
}

pub fn wip_file_diff_view(repo: &Repo, path: &str, old_path: Option<&str>, staged: bool, untracked: bool, o: &ViewOptions) -> Result<Option<FileDiff>> {
    wip_diff(repo, path, old_path, staged, untracked, &view_args(o), &o.parse_options())
}

pub fn range_file_diff_view(repo: &Repo, from: &str, to: &str, path: &str, old_path: Option<&str>, o: &ViewOptions) -> Result<Option<FileDiff>> {
    let mut cmd = repo.cmd().args(["diff", "-M", "-p"]).args(DIFF_FLAGS).args(view_args(o)).args(["--end-of-options", from, to, "--"]);
    if let Some(p) = old_path {
        cmd = cmd.arg(p);
    }
    let out = cmd.arg(path).read_only().quiet().run()?;
    Ok(parse(&out.stdout, &o.parse_options()).into_iter().find(|f| f.path == path || f.old_path.as_deref() == Some(path)))
}

/// Files changed by a commit (first-parent diff for merges, empty tree for roots).
pub fn commit_files(repo: &Repo, sha: &str) -> Result<Vec<ChangedFile>> {
    let base = ["show", "--format=", "-M", "--diff-merges=first-parent", "-z"];
    let ns = repo.cmd().args(base).arg("--name-status").args(DIFF_FLAGS).args(["--end-of-options", sha]).read_only().quiet().run()?;
    let mut files = parse_name_status(&ns.stdout);
    let num = repo.cmd().args(base).arg("--numstat").args(DIFF_FLAGS).args(["--end-of-options", sha]).read_only().quiet().run()?;
    merge_numstat(&mut files, &num.stdout);
    Ok(files)
}

pub fn commit_file_diff(repo: &Repo, sha: &str, path: &str, old_path: Option<&str>, context: u32) -> Result<Option<FileDiff>> {
    let mut cmd = repo
        .cmd()
        .args(["show", "--format=", "-M", "--diff-merges=first-parent", "-p"])
        .args(DIFF_FLAGS)
        .arg(format!("-U{context}"))
        .args(["--end-of-options", sha, "--"]);
    if let Some(o) = old_path {
        cmd = cmd.arg(o);
    }
    let out = cmd.arg(path).read_only().quiet().run()?;
    Ok(parse(&out.stdout, &ParseOptions::default()).into_iter().find(|f| f.path == path || f.old_path.as_deref() == Some(path)))
}

/// Diff between two revisions (either may be a tree).
pub fn range_files(repo: &Repo, from: &str, to: &str) -> Result<Vec<ChangedFile>> {
    let ns = repo.cmd().args(["diff", "-M", "-z", "--name-status"]).args(DIFF_FLAGS).args(["--end-of-options", from, to]).read_only().quiet().run()?;
    let mut files = parse_name_status(&ns.stdout);
    let num = repo.cmd().args(["diff", "-M", "-z", "--numstat"]).args(DIFF_FLAGS).args(["--end-of-options", from, to]).read_only().quiet().run()?;
    merge_numstat(&mut files, &num.stdout);
    Ok(files)
}

pub fn range_file_diff(repo: &Repo, from: &str, to: &str, path: &str, old_path: Option<&str>, context: u32) -> Result<Option<FileDiff>> {
    let mut cmd = repo.cmd().args(["diff", "-M", "-p"]).args(DIFF_FLAGS).arg(format!("-U{context}")).args(["--end-of-options", from, to, "--"]);
    if let Some(o) = old_path {
        cmd = cmd.arg(o);
    }
    let out = cmd.arg(path).read_only().quiet().run()?;
    Ok(parse(&out.stdout, &ParseOptions::default()).into_iter().find(|f| f.path == path || f.old_path.as_deref() == Some(path)))
}

/// Working-tree diff for one file. `staged` = index vs HEAD, otherwise worktree vs index.
pub fn wip_file_diff(repo: &Repo, path: &str, old_path: Option<&str>, staged: bool, untracked: bool, context: u32) -> Result<Option<FileDiff>> {
    wip_diff(repo, path, old_path, staged, untracked, &[format!("-U{context}")], &ParseOptions::default())
}

fn wip_diff(repo: &Repo, path: &str, old_path: Option<&str>, staged: bool, untracked: bool, view: &[String], opts: &ParseOptions) -> Result<Option<FileDiff>> {
    if untracked {
        let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let out = repo
            .cmd()
            .args(["diff", "--no-index", "-p"])
            .args(DIFF_FLAGS)
            .args(view)
            .args(["--", null, path])
            .ok_codes(&[0, 1])
            .read_only()
            .quiet()
            .run()?;
        let mut files = parse(&out.stdout, opts);
        if let Some(f) = files.first_mut() {
            f.status = 'A';
            f.path = path.to_string();
            f.new_path = Some(path.to_string());
            f.old_path = None;
        }
        return Ok(files.into_iter().next());
    }
    let mut cmd = repo.cmd().arg("diff");
    if staged {
        cmd = cmd.args(["--cached", "-M"]);
    }
    cmd = cmd.arg("-p").args(DIFF_FLAGS).args(view).arg("--");
    if let Some(o) = old_path {
        cmd = cmd.arg(o);
    }
    let out = cmd.arg(path).read_only().quiet().run()?;
    Ok(parse(&out.stdout, opts).into_iter().find(|f| f.path == path || f.old_path.as_deref() == Some(path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &[&str] = &[
        "diff --git a/src/a b.rs b/src/a b.rs",
        "index 111..222 100644",
        "--- a/src/a b.rs",
        "+++ b/src/a b.rs",
        "@@ -1,3 +1,4 @@ fn main",
        " one",
        "-two",
        "+TWO",
        "+extra",
        " three",
        "diff --git a/old.txt b/new.txt",
        "similarity index 90%",
        "rename from old.txt",
        "rename to new.txt",
        "index 333..444 100644",
        "--- a/old.txt",
        "+++ b/new.txt",
        "@@ -5 +5 @@",
        "-x",
        "\\ No newline at end of file",
        "+y",
        "\\ No newline at end of file",
        "diff --git a/img.png b/img.png",
        "new file mode 100644",
        "index 0000000..555",
        "Binary files /dev/null and b/img.png differ",
        "diff --git \"a/caf\\303\\251 [1].txt\" \"b/caf\\303\\251 [1].txt\"",
        "deleted file mode 100644",
        "index 666..0000000",
        "--- \"a/caf\\303\\251 [1].txt\"",
        "+++ /dev/null",
        "@@ -1 +0,0 @@",
        "-bye",
    ];

    #[test]
    fn parses_mixed_diff() {
        let raw = SAMPLE.join("\n") + "\n";
        let files = parse(raw.as_bytes(), &ParseOptions::default());
        assert_eq!(files.len(), 4);
        let a = &files[0];
        assert_eq!(a.path, "src/a b.rs");
        assert_eq!((a.additions, a.deletions), (2, 1));
        assert_eq!(a.hunks[0].section, "fn main");
        let l = &a.hunks[0].lines;
        assert_eq!(l[1].kind, '-');
        assert_eq!(l[1].old_no, Some(2));
        assert_eq!(l[3].new_no, Some(3));
        assert_eq!(l[4].old_no, Some(3));
        assert_eq!(l[4].new_no, Some(4));
        let r = &files[1];
        assert_eq!(r.status, 'R');
        assert_eq!(r.old_path.as_deref(), Some("old.txt"));
        assert_eq!(r.path, "new.txt");
        assert_eq!(r.hunks[0].lines.iter().filter(|l| l.kind == '\\').count(), 2);
        let b = &files[2];
        assert!(b.binary);
        assert_eq!(b.status, 'A');
        assert_eq!(b.path, "img.png");
        let d = &files[3];
        assert_eq!(d.status, 'D');
        assert_eq!(d.path, "café [1].txt");
        assert_eq!(d.deletions, 1);
        assert_ne!(files[0].hunks[0].id, files[1].hunks[0].id);
    }

    #[test]
    fn symmetric_git_line() {
        let (a, b) = paths_from_git_line(b"a/x y z b/x y z");
        assert_eq!(a.as_deref(), Some("x y z"));
        assert_eq!(b.as_deref(), Some("x y z"));
    }

    #[test]
    fn name_status_and_numstat() {
        let ns = b"M\0a.txt\0R087\0old\0new\0A\0bin.png\0";
        let mut files = parse_name_status(ns);
        assert_eq!(files.len(), 3);
        assert_eq!(files[1].old_path.as_deref(), Some("old"));
        merge_numstat(&mut files, b"3\t1\ta.txt\x001\t1\t\0old\0new\0-\t-\tbin.png\0");
        assert_eq!(files[0].additions, Some(3));
        assert_eq!(files[1].deletions, Some(1));
        assert!(files[2].binary);
    }
}
