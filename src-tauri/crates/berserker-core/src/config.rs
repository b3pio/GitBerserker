//! `git config` with scopes: every value together with the scope and file it comes from, and writes at
//! one chosen scope. Nothing here decides *whether* a scope may be written; callers do.

use crate::error::{Error, Result};
use crate::git::Git;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConfigScope {
    System,
    Global,
    Local,
    Worktree,
}

impl ConfigScope {
    fn flag(self) -> &'static str {
        match self {
            ConfigScope::System => "--system",
            ConfigScope::Global => "--global",
            ConfigScope::Local => "--local",
            ConfigScope::Worktree => "--worktree",
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConfigEntry {
    pub key: String,
    pub value: String,
    /// `system`, `global`, `local`, `worktree` or `command` (a `-c` override).
    pub scope: String,
    /// The config file; empty for `command`.
    pub origin: String,
}

/// Section and variable names are case-insensitive, the subsection in between is not; git prints them
/// in that normal form.
pub fn canonical_key(key: &str) -> String {
    match (key.find('.'), key.rfind('.')) {
        (Some(first), Some(last)) if first != last => format!("{}{}{}", key[..first].to_ascii_lowercase(), &key[first..=last], key[last + 1..].to_ascii_lowercase()),
        _ => key.to_ascii_lowercase(),
    }
}

fn check_key(key: &str) -> Result<()> {
    let ident = |s: &str| s.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let bad = key.contains(['\n', '\0']) || !key.contains('.') || !ident(key.split('.').next().unwrap_or("")) || !ident(key.rsplit('.').next().unwrap_or(""));
    if bad {
        return Err(Error::msg(format!("\"{key}\" is not a valid git config key")));
    }
    Ok(())
}

fn origin_path(origin: &str, cwd: &Path) -> String {
    let Some(path) = origin.strip_prefix("file:") else { return String::new() };
    let p = Path::new(path);
    let full = if p.is_absolute() { p.to_path_buf() } else { cwd.join(p) };
    crate::repo::normalize(&full.to_string_lossy()).display().to_string()
}

/// Parses `git config --list -z --show-scope --show-origin`: `scope NUL origin NUL key NL value NUL`,
/// with no newline when the entry has no value (`[core] bare`).
pub fn parse_list(raw: &[u8], cwd: &Path) -> Vec<ConfigEntry> {
    let text = String::from_utf8_lossy(raw);
    let mut out = Vec::new();
    let mut fields = text.split('\0');
    while let (Some(scope), Some(origin), Some(kv)) = (fields.next(), fields.next(), fields.next()) {
        let (key, value) = kv.split_once('\n').unwrap_or((kv, ""));
        out.push(ConfigEntry { key: key.to_string(), value: value.to_string(), scope: scope.to_string(), origin: origin_path(origin, cwd) });
    }
    out
}

/// Every entry git sees from `cwd`, lowest precedence first. Outside a repository there is no local scope.
pub fn list(git: &Git, cwd: &Path) -> Result<Vec<ConfigEntry>> {
    let out = git.command(cwd).plain().args(["config", "--list", "-z", "--show-scope", "--show-origin"]).read_only().quiet().run()?;
    Ok(parse_list(&out.stdout, cwd))
}

/// The values of `keys`, each with every scope that sets it, lowest precedence first: the last entry is the
/// one git uses, earlier ones are what it overrides.
pub fn get(git: &Git, cwd: &Path, keys: &[String]) -> Result<BTreeMap<String, Vec<ConfigEntry>>> {
    let all = list(git, cwd)?;
    Ok(keys
        .iter()
        .map(|k| {
            let canon = canonical_key(k);
            (k.clone(), all.iter().filter(|e| e.key == canon).cloned().collect())
        })
        .collect())
}

/// Replaces every value of `key` at `scope` with this one.
pub fn set(git: &Git, cwd: &Path, scope: ConfigScope, key: &str, value: &str) -> Result<()> {
    check_key(key)?;
    git.command(cwd).args(["config", scope.flag(), "--replace-all", key, value]).run()?;
    Ok(())
}

/// Removes `key` from `scope`; nothing to remove is fine.
pub fn unset(git: &Git, cwd: &Path, scope: ConfigScope, key: &str) -> Result<()> {
    check_key(key)?;
    git.command(cwd).args(["config", scope.flag(), "--unset-all", key]).ok_codes(&[0, 5]).run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_normalised_like_git_prints_them() {
        assert_eq!(canonical_key("User.Name"), "user.name");
        assert_eq!(canonical_key("Branch.Feature/X.Remote"), "branch.Feature/X.remote");
        assert_eq!(canonical_key("gitflow.prefix.versiontag"), "gitflow.prefix.versiontag");
    }

    #[test]
    fn list_output_is_parsed_with_scope_and_origin() {
        let raw = b"global\0file:/home/me/.gitconfig\0user.name\nMe\0local\0file:.git/config\0core.bare\nfalse\0local\0file:.git/config\0probe.implicit\0command\0command line:\0core.quotepath\nfalse\0";
        let entries = parse_list(raw, Path::new("C:/repo"));
        assert_eq!(entries.len(), 4);
        assert_eq!((entries[0].scope.as_str(), entries[0].key.as_str(), entries[0].value.as_str()), ("global", "user.name", "Me"));
        assert!(entries[0].origin.ends_with(".gitconfig"));
        assert!(entries[1].origin.contains(".git") && entries[1].origin.starts_with("C:"));
        assert_eq!((entries[2].key.as_str(), entries[2].value.as_str()), ("probe.implicit", ""));
        assert_eq!((entries[3].scope.as_str(), entries[3].origin.as_str()), ("command", ""));
    }

    #[test]
    fn multi_line_values_survive() {
        let entries = parse_list(b"local\0file:/r/.git/config\0alias.x\nline one\nline two\0", Path::new("/r"));
        assert_eq!(entries[0].value, "line one\nline two");
    }

    #[test]
    fn keys_that_could_be_options_or_injections_are_refused() {
        for bad in ["", "nodot", "-c.x", "a.b\nc", ".x.y", "core.", "co re.x"] {
            assert!(check_key(bad).is_err(), "{bad:?} should be refused");
        }
        for good in ["user.name", "gitflow.prefix.versiontag", "remote.origin.url", "branch.feature/x.remote", "core.sparseCheckout"] {
            assert!(check_key(good).is_ok(), "{good:?} should be accepted");
        }
    }
}
