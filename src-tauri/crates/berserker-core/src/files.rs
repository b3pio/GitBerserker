//! File contents for viewers and the in-app editor: a file at a revision or in the index, and the working
//! tree file itself, which the editor may write (undoably) but only inside the repository.

use crate::bail;
use crate::encoding::{self, TextEncoding};
use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::undo::{self, WipScope};
use serde::Serialize;
use std::path::{Component, Path, PathBuf};

/// Viewers refuse anything bigger; an image diff of a 200 MB texture helps nobody.
pub const MAX_BYTES: u64 = 25 * 1024 * 1024;

/// Where to read a file from.
pub enum At<'a> {
    Worktree,
    Index,
    Rev(&'a str),
}

impl<'a> At<'a> {
    pub fn parse(s: &'a str) -> At<'a> {
        match s {
            "worktree" => At::Worktree,
            "index" => At::Index,
            rev => At::Rev(rev),
        }
    }
}

/// `rel` as a path inside the working tree, refusing anything that would leave it.
pub fn inside(repo: &Repo, rel: &str) -> Result<PathBuf> {
    let p = Path::new(rel);
    if rel.is_empty() || p.is_absolute() || p.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
        bail!("{rel} is not a path inside the repository");
    }
    let full = repo.workdir.join(p);
    if full.components().any(|c| c.as_os_str() == ".git") {
        bail!("files inside .git cannot be opened here");
    }
    Ok(full)
}

/// The raw bytes, or None when the file does not exist there.
pub fn bytes(repo: &Repo, at: At, path: &str) -> Result<Option<Vec<u8>>> {
    match at {
        At::Worktree => {
            let full = inside(repo, path)?;
            match std::fs::metadata(&full) {
                Ok(m) if m.len() > MAX_BYTES => bail!("{path} is larger than {} MB", MAX_BYTES / 1024 / 1024),
                Ok(m) if m.is_file() => Ok(Some(std::fs::read(full)?)),
                _ => Ok(None),
            }
        }
        At::Index | At::Rev(_) => {
            let spec = match at {
                At::Index => format!(":{path}"),
                At::Rev(rev) => format!("{rev}:{path}"),
                At::Worktree => unreachable!(),
            };
            let size = repo.cmd().args(["cat-file", "-s", &spec]).ok_codes(&[0, 128]).read_only().quiet().run()?;
            if size.code != 0 {
                return Ok(None);
            }
            if size.line().parse::<u64>().unwrap_or(0) > MAX_BYTES {
                bail!("{path} is larger than {} MB", MAX_BYTES / 1024 / 1024);
            }
            Ok(Some(repo.cmd().args(["cat-file", "blob", &spec]).read_only().quiet().run()?.stdout))
        }
    }
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            out.push(if i <= chunk.len() { T[(n >> shift & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextFile {
    pub text: String,
    /// The file used CRLF line endings; `text` has LF.
    pub crlf: bool,
    /// Not text in its encoding (or contains NUL): shown read-only.
    pub binary: bool,
    pub exists: bool,
    /// What it was read as; saving writes it back the same way.
    pub encoding: String,
    pub bom: bool,
}

/// Reads a working-tree file as `enc` (a byte-order mark wins over the setting).
pub fn read_text(repo: &Repo, path: &str, enc: TextEncoding) -> Result<TextFile> {
    let Some(raw) = bytes(repo, At::Worktree, path)? else {
        return Ok(TextFile { text: String::new(), crlf: false, binary: false, exists: false, encoding: enc.settle(b"").name().into(), bom: false });
    };
    let (enc, body, has_bom) = match encoding::bom(&raw) {
        Some((e, len)) => (e, &raw[len..], true),
        None => (enc.settle(&raw), &raw[..], false),
    };
    let binary = |enc: TextEncoding| TextFile { text: String::new(), crlf: false, binary: true, exists: true, encoding: enc.name().into(), bom: has_bom };
    if !enc.is_utf16() && body.contains(&0) {
        return Ok(binary(enc));
    }
    let text = match enc {
        TextEncoding::Named(_) => enc.decode(body),
        _ => match std::str::from_utf8(body) {
            Ok(t) => t.to_string(),
            Err(_) => return Ok(binary(enc)),
        },
    };
    let crlf = text.contains("\r\n");
    Ok(TextFile { text: if crlf { text.replace("\r\n", "\n") } else { text }, crlf, binary: false, exists: true, encoding: enc.name().into(), bom: has_bom })
}

/// Writes the editor's text (LF) with the chosen line endings and encoding. Undo restores the previous content.
pub fn write_text(repo: &Repo, path: &str, text: &str, crlf: bool, enc: TextEncoding, bom: bool) -> Result<()> {
    let full = inside(repo, path)?;
    if full.is_dir() {
        bail!("{path} is a folder");
    }
    let body = if crlf { text.replace("\r\n", "\n").replace('\n', "\r\n") } else { text.replace("\r\n", "\n") };
    let enc = if enc == TextEncoding::Guess { TextEncoding::Utf8 } else { enc };
    let mut out = if bom { encoding::bom_bytes(enc).to_vec() } else { Vec::new() };
    out.extend(enc.encode(&body)?);
    let rel = path.replace('\\', "/");
    undo::journaled(repo, "edit", &format!("Edit {rel}"), WipScope::Paths(vec![rel.clone()]), || {
        if let Some(dir) = full.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&full, &out).map_err(|e| Error::msg(format!("{rel} could not be saved: {e}")))
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_rfc_examples() {
        for (input, out) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(input.as_bytes()), out, "{input}");
        }
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
    }
}
