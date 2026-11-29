//! GPG and SSH keys for commit signing and SSH remotes, through the user's own `gpg` and `ssh-keygen`.
//! Passphrases are asked for by gpg's pinentry; nothing here stores one.

use crate::bail;
use crate::error::{Error, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GpgKey {
    /// Long key id, what `user.signingKey` takes.
    pub id: String,
    pub fingerprint: String,
    /// First user id, e.g. `Name <email>`.
    pub uid: String,
    /// Unix seconds.
    pub created: Option<i64>,
    pub expires: Option<i64>,
}

fn run(program: &Path, args: &[&str], what: &str) -> Result<String> {
    let mut c = Command::new(program);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    crate::host_env::apply(&mut c);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    let out = c.output().map_err(|e| Error::msg(format!("could not start {what} ({}): {e}", program.display())))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        bail!("{what} failed: {}", if err.is_empty() { format!("exit code {:?}", out.status.code()) } else { err });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn gpg(program: &str) -> PathBuf {
    PathBuf::from(if program.trim().is_empty() { "gpg" } else { program.trim() })
}

/// The program git itself signs with when `gpg.program` is unset: Git for Windows ships its own gpg in
/// `usr/bin`, beside `cmd/git.exe` (or two levels up from `mingw64/bin/git.exe`). Falls back to PATH.
pub fn find_gpg(git_exe: Option<&Path>) -> String {
    let dir = git_exe.and_then(Path::parent);
    let candidates = [dir.and_then(Path::parent), dir.and_then(Path::parent).and_then(Path::parent)];
    candidates
        .into_iter()
        .flatten()
        .map(|root| root.join("usr").join("bin").join("gpg.exe"))
        .find(|p| p.is_file())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "gpg".into())
}

/// Reads `gpg --list-secret-keys --with-colons`: `sec` starts a key, `fpr` and the first `uid` belong to it.
pub fn parse_secret_keys(text: &str) -> Vec<GpgKey> {
    let mut keys: Vec<GpgKey> = Vec::new();
    let mut in_primary = false;
    for line in text.lines() {
        let f: Vec<&str> = line.split(':').collect();
        match f.first().copied() {
            Some("sec") => {
                let num = |i: usize| f.get(i).and_then(|v| v.parse::<i64>().ok());
                keys.push(GpgKey { id: f.get(4).unwrap_or(&"").to_string(), fingerprint: String::new(), uid: String::new(), created: num(5), expires: num(6) });
                in_primary = true;
            }
            Some("ssb") => in_primary = false,
            Some("fpr") if in_primary => {
                if let Some(k) = keys.last_mut().filter(|k| k.fingerprint.is_empty()) {
                    k.fingerprint = f.get(9).unwrap_or(&"").to_string();
                }
            }
            Some("uid") => {
                if let Some(k) = keys.last_mut().filter(|k| k.uid.is_empty()) {
                    k.uid = f.get(9).unwrap_or(&"").replace("\\x3a", ":");
                }
            }
            _ => {}
        }
    }
    keys
}

pub fn gpg_keys(program: &str) -> Result<Vec<GpgKey>> {
    Ok(parse_secret_keys(&run(&gpg(program), &["--batch", "--list-secret-keys", "--with-colons"], "gpg")?))
}

pub fn gpg_public_key(program: &str, key: &str) -> Result<String> {
    if key.trim().is_empty() || key.starts_with('-') {
        bail!("pick a key first");
    }
    let text = run(&gpg(program), &["--batch", "--armor", "--export", key.trim()], "gpg")?;
    if text.trim().is_empty() {
        bail!("gpg has no public key for {key}");
    }
    Ok(text)
}

/// A 4096-bit RSA signing key that expires in two years. gpg's pinentry asks for its passphrase.
pub fn gpg_generate(program: &str, name: &str, email: &str) -> Result<GpgKey> {
    let (name, email) = (name.trim(), email.trim());
    if name.is_empty() || email.is_empty() || !email.contains('@') {
        bail!("the profile needs an author name and email first");
    }
    if [name, email].iter().any(|s| s.contains(['<', '>', '\n', '\r'])) {
        bail!("the name and email cannot contain < > or line breaks");
    }
    let uid = format!("{name} <{email}>");
    let before: Vec<String> = gpg_keys(program).unwrap_or_default().into_iter().map(|k| k.fingerprint).collect();
    run(&gpg(program), &["--quick-generate-key", &uid, "rsa4096", "sign", "2y"], "gpg")?;
    gpg_keys(program)?.into_iter().find(|k| !before.contains(&k.fingerprint)).ok_or_else(|| Error::msg("gpg made no new key"))
}

/// `ssh-keygen` from the git installation, then Windows' own OpenSSH, then PATH.
pub fn find_ssh_keygen(git_exe: Option<&Path>) -> PathBuf {
    let beside_git = git_exe.and_then(|g| Some(g.parent()?.parent()?.join("usr").join("bin").join("ssh-keygen.exe"))).filter(|p| p.is_file());
    let windows = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join(r"System32\OpenSSH\ssh-keygen.exe")).filter(|p| p.is_file());
    beside_git.or(windows).unwrap_or_else(|| PathBuf::from("ssh-keygen"))
}

/// Makes an ed25519 key pair at `path` and `path.pub`. Refuses to overwrite.
pub fn ssh_keygen(git_exe: Option<&Path>, path: &Path, comment: &str, passphrase: &str) -> Result<String> {
    if path.exists() || path.with_extension("pub").exists() || PathBuf::from(format!("{}.pub", path.display())).exists() {
        bail!("{} already exists; choose another file name", path.display());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let p = path.to_string_lossy().into_owned();
    run(&find_ssh_keygen(git_exe), &["-q", "-t", "ed25519", "-C", comment.trim(), "-N", passphrase, "-f", &p], "ssh-keygen")?;
    ssh_public_key(path)
}

/// The public half: `key.pub` beside a private key, or the file itself when it is the public key.
pub fn ssh_public_key(path: &Path) -> Result<String> {
    let candidates = [PathBuf::from(format!("{}.pub", path.display())), path.to_path_buf()];
    for c in candidates {
        if let Ok(t) = std::fs::read_to_string(&c) {
            let t = t.trim();
            if t.starts_with("ssh-") || t.starts_with("ecdsa-") || t.starts_with("sk-") {
                return Ok(t.to_string());
            }
        }
    }
    bail!("no public key found for {}", path.display())
}

/// `~/x` and `~\x` under the user's home folder; anything else as given.
pub fn expand_home(p: &str) -> PathBuf {
    let p = p.trim();
    match (p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")), std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(p),
    }
}

/// `GIT_SSH_COMMAND` that makes git's ssh use one key and nothing else. Git runs it through sh, hence the
/// single quotes.
pub fn ssh_command_for_key(key: &Path) -> String {
    let p = key.to_string_lossy().replace('\\', "/").replace('\'', r"'\''");
    format!("ssh -i '{p}' -o IdentitiesOnly=yes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_key_listing() {
        let text = "sec:u:4096:1:ABCDEF0123456789:1700000000:1763072000::u:::scESC:::+:::23::0:\nfpr:::::::::0123456789ABCDEF0123456789ABCDEF01234567:\ngrp:::::::::AAAA:\nuid:u::::1700000000::HASH::Rune Dev <dev@fixture.local>::::::::::0:\nssb:u:4096:1:1111222233334444:1700000000::::::e:::+:::23:\nfpr:::::::::FFFF222233334444555566667777888899990000:\nsec:u:255:22:9999888877776666:1600000000:::u:::scESC:::+:::ed25519:::0:\nfpr:::::::::AAAA888877776666555544443333222211110000:\nuid:u::::1600000000::H2::Other\\x3a Name <o@x.test>::::::::::0:\n";
        let k = parse_secret_keys(text);
        assert_eq!(k.len(), 2);
        assert_eq!((k[0].id.as_str(), k[0].fingerprint.as_str(), k[0].uid.as_str()), ("ABCDEF0123456789", "0123456789ABCDEF0123456789ABCDEF01234567", "Rune Dev <dev@fixture.local>"));
        assert_eq!((k[0].created, k[0].expires), (Some(1700000000), Some(1763072000)));
        assert_eq!(k[1].expires, None);
        assert_eq!(k[1].uid, "Other: Name <o@x.test>", "the subkey fingerprint is not taken and colons are unescaped");
        assert!(parse_secret_keys("").is_empty());
    }

    #[test]
    fn ssh_command_quotes_for_sh() {
        assert_eq!(ssh_command_for_key(Path::new(r"D:\keys\.ssh\id [work]")), "ssh -i 'D:/keys/.ssh/id [work]' -o IdentitiesOnly=yes");
        assert_eq!(ssh_command_for_key(Path::new("/k/it's")), r"ssh -i '/k/it'\''s' -o IdentitiesOnly=yes");
    }

    #[test]
    fn public_key_beside_the_private_one() {
        let dir = std::env::temp_dir().join(format!("gb ssh test [x] {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = dir.join("id_test");
        std::fs::write(&key, "-----BEGIN OPENSSH PRIVATE KEY-----\n").unwrap();
        std::fs::write(dir.join("id_test.pub"), "ssh-ed25519 AAAAC3Nza me@x\n").unwrap();
        assert_eq!(ssh_public_key(&key).unwrap(), "ssh-ed25519 AAAAC3Nza me@x");
        assert!(ssh_public_key(&dir.join("missing")).is_err());
        assert!(ssh_keygen(None, &key, "c", "").unwrap_err().to_string().contains("already exists"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
