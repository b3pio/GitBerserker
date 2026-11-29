//! Minimal reader for Electron `.asar` archives: parse the header, list entries, read one file.
//!
//! Layout: `u32 4 | u32 header-pickle size | u32 payload size | u32 json length | json | padding | file data`.
//! File offsets in the JSON are relative to the data start (`8 + header-pickle size`).

use crate::error::{Error, Result};
use serde_json::Value;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const MAX_HEADER: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsarEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

pub struct Asar {
    path: PathBuf,
    root: Value,
    data_start: u64,
}

impl Asar {
    pub fn open(path: &Path) -> Result<Asar> {
        let mut f = File::open(path)?;
        let mut head = [0u8; 16];
        f.read_exact(&mut head).map_err(|_| Error::msg(format!("{} is too short to be an asar archive", path.display())))?;
        let word = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]) as u64;
        let (pickle, json_len) = (word(4), word(12));
        if word(0) != 4 || pickle > MAX_HEADER || json_len + 8 > pickle {
            return Err(Error::msg(format!("{} is not an asar archive", path.display())));
        }
        let mut json = vec![0u8; json_len as usize];
        f.read_exact(&mut json).map_err(|_| Error::msg(format!("{} has a truncated asar header", path.display())))?;
        let root: Value = serde_json::from_slice(&json)?;
        if !root.get("files").is_some_and(Value::is_object) {
            return Err(Error::msg("asar header has no file table"));
        }
        Ok(Asar { path: path.to_path_buf(), root, data_start: 8 + pickle })
    }

    fn node(&self, path: &str) -> Option<&Value> {
        let mut cur = &self.root;
        for part in path.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
            if part == ".." {
                return None;
            }
            cur = cur.get("files")?.get(part)?;
        }
        Some(cur)
    }

    pub fn exists(&self, path: &str) -> bool {
        self.node(path).is_some()
    }

    /// Direct children of `dir` ("" = archive root), sorted by name.
    pub fn read_dir(&self, dir: &str) -> Result<Vec<AsarEntry>> {
        let node = self.node(dir).ok_or_else(|| Error::msg(format!("{dir} is not in the archive")))?;
        let files = node.get("files").and_then(Value::as_object).ok_or_else(|| Error::msg(format!("{dir} is not a directory")))?;
        Ok(files
            .iter()
            .map(|(name, n)| AsarEntry { name: name.clone(), is_dir: n.get("files").is_some(), size: n.get("size").and_then(Value::as_u64).unwrap_or(0) })
            .collect())
    }

    /// Every file in the archive as `(path, size)`.
    pub fn list(&self) -> Vec<(String, u64)> {
        fn walk(node: &Value, prefix: &str, out: &mut Vec<(String, u64)>) {
            let Some(files) = node.get("files").and_then(Value::as_object) else { return };
            for (name, child) in files {
                let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
                if child.get("files").is_some() {
                    walk(child, &path, out);
                } else {
                    out.push((path, child.get("size").and_then(Value::as_u64).unwrap_or(0)));
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, "", &mut out);
        out
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        let node = self.node(path).ok_or_else(|| Error::msg(format!("{path} is not in the archive")))?;
        if node.get("files").is_some() {
            return Err(Error::msg(format!("{path} is a directory")));
        }
        if node.get("link").is_some() {
            return Err(Error::msg(format!("{path} is a link")));
        }
        let size = node.get("size").and_then(Value::as_u64).ok_or_else(|| Error::msg(format!("{path} has no size")))?;
        if node.get("unpacked").and_then(Value::as_bool).unwrap_or(false) {
            let mut dir = self.path.clone().into_os_string();
            dir.push(".unpacked");
            let rel: PathBuf = path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
            return Ok(std::fs::read(PathBuf::from(dir).join(rel))?);
        }
        let offset = match node.get("offset") {
            Some(Value::String(s)) => s.parse::<u64>().ok(),
            Some(Value::Number(n)) => n.as_u64(),
            _ => None,
        }
        .ok_or_else(|| Error::msg(format!("{path} has no offset")))?;
        let mut f = File::open(&self.path)?;
        let start = self.data_start + offset;
        let len = f.metadata()?.len();
        if start.checked_add(size).is_none_or(|end| end > len) {
            return Err(Error::msg(format!("{path} extends past the end of the archive")));
        }
        f.seek(SeekFrom::Start(start))?;
        let mut buf = vec![0u8; size as usize];
        f.read_exact(&mut buf)?;
        Ok(buf)
    }

    pub fn read_string(&self, path: &str) -> Result<String> {
        String::from_utf8(self.read(path)?).map_err(|_| Error::msg(format!("{path} is not valid UTF-8")))
    }
}

/// Packs `(path, contents)` pairs the way `asar pack` lays them out.
#[cfg(test)]
pub(crate) fn pack(files: &[(&str, &str)]) -> Vec<u8> {
    let mut root = serde_json::json!({ "files": {} });
    let mut data: Vec<u8> = Vec::new();
    for (path, body) in files {
        let parts: Vec<&str> = path.split('/').collect();
        let (name, dirs) = parts.split_last().unwrap();
        let mut node = &mut root;
        for dir in dirs {
            node = node["files"].as_object_mut().unwrap().entry(dir.to_string()).or_insert_with(|| serde_json::json!({ "files": {} }));
        }
        node["files"][*name] = serde_json::json!({ "size": body.len(), "offset": data.len().to_string() });
        data.extend_from_slice(body.as_bytes());
    }
    let json = root.to_string();
    let padded = json.len().div_ceil(4) * 4;
    let payload = 4 + padded;
    let mut bytes = Vec::new();
    for w in [4u32, (4 + payload) as u32, payload as u32, json.len() as u32] {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    bytes.extend_from_slice(json.as_bytes());
    bytes.resize(16 + padded, 0);
    bytes.extend_from_slice(&data);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds an archive the way `asar pack` lays it out; `unpacked.txt` lives beside it in `<name>.unpacked`.
    fn build(dir: &Path) -> PathBuf {
        let json = r#"{"files":{"a":{"files":{"x.txt":{"size":5,"offset":"0"},"b":{"files":{"y.txt":{"size":6,"offset":"5"}}}}},"z.txt":{"size":3,"offset":"11"},"unpacked.txt":{"size":4,"unpacked":true}}}"#;
        let padded = json.len().div_ceil(4) * 4;
        let payload = 4 + padded;
        let mut bytes = Vec::new();
        for w in [4u32, (4 + payload) as u32, payload as u32, json.len() as u32] {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        bytes.extend_from_slice(json.as_bytes());
        bytes.resize(16 + padded, 0);
        bytes.extend_from_slice(b"helloworld!zzz");
        std::fs::create_dir_all(dir).unwrap();
        let archive = dir.join("test [x].asar");
        std::fs::write(&archive, bytes).unwrap();
        let unpacked = dir.join("test [x].asar.unpacked");
        std::fs::create_dir_all(&unpacked).unwrap();
        std::fs::write(unpacked.join("unpacked.txt"), "disk").unwrap();
        archive
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("gb tests [x]").join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn reads_listed_and_nested_entries() {
        let dir = scratch("asar");
        let asar = Asar::open(&build(&dir)).unwrap();
        assert_eq!(asar.read_string("a/x.txt").unwrap(), "hello");
        assert_eq!(asar.read_string("/a/b/y.txt").unwrap(), "world!");
        assert_eq!(asar.read("z.txt").unwrap(), b"zzz");
        assert_eq!(asar.read_string("unpacked.txt").unwrap(), "disk");
        let mut all = asar.list();
        all.sort();
        assert_eq!(all, vec![("a/b/y.txt".to_string(), 6), ("a/x.txt".to_string(), 5), ("unpacked.txt".to_string(), 4), ("z.txt".to_string(), 3)]);
        let top: Vec<_> = asar.read_dir("").unwrap().into_iter().map(|e| (e.name, e.is_dir)).collect();
        assert_eq!(top, vec![("a".to_string(), true), ("unpacked.txt".to_string(), false), ("z.txt".to_string(), false)]);
        assert!(asar.read("a").is_err(), "directories are not files");
        assert!(asar.read("a/../z.txt").is_err(), "no path traversal");
        assert!(asar.read("missing.txt").is_err());
        assert!(asar.exists("a/b") && !asar.exists("a/c"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_non_archives_and_truncation() {
        let dir = scratch("asar-bad");
        std::fs::create_dir_all(&dir).unwrap();
        let junk = dir.join("junk.asar");
        std::fs::write(&junk, b"this is not an archive at all").unwrap();
        assert!(Asar::open(&junk).is_err());
        let good = build(&dir);
        let bytes = std::fs::read(&good).unwrap();
        std::fs::write(&good, &bytes[..bytes.len() - 6]).unwrap();
        let asar = Asar::open(&good).unwrap();
        assert!(asar.read("z.txt").is_err(), "entry runs past the truncated end");
        assert_eq!(asar.read_string("a/x.txt").unwrap(), "hello");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
