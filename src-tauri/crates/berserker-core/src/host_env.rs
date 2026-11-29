//! Inside an AppImage, its launcher points GTK, GIO and other search paths at the copies bundled in the
//! image. Programs GitBerserker starts (git, gpg, editors, terminals, shells) get the user's own
//! environment back.

use std::ffi::OsString;

/// What to change for a program about to start: a variable to drop (`None`), or a path list without the
/// image's entries. Empty outside an AppImage.
pub fn fixes() -> Vec<(OsString, Option<OsString>)> {
    #[cfg(unix)]
    if let Some(appdir) = std::env::var_os("APPDIR").filter(|d| !d.is_empty()) {
        return fixes_for(&appdir, std::env::vars_os());
    }
    Vec::new()
}

#[cfg(unix)]
fn fixes_for(appdir: &std::ffi::OsStr, vars: impl Iterator<Item = (OsString, OsString)>) -> Vec<(OsString, Option<OsString>)> {
    use std::os::unix::ffi::OsStrExt;
    let dir = std::path::Path::new(appdir);
    let needle = appdir.as_bytes();
    vars.filter_map(|(k, v)| {
        if ["APPDIR", "APPIMAGE", "ARGV0", "OWD"].iter().any(|n| k == *n) {
            return Some((k, None));
        }
        if !v.as_bytes().windows(needle.len()).any(|w| w == needle) {
            return None;
        }
        let kept: Vec<_> = std::env::split_paths(&v).filter(|p| !p.starts_with(dir)).collect();
        let joined = if kept.is_empty() { None } else { std::env::join_paths(kept).ok() };
        Some((k, joined))
    })
    .collect()
}

/// Applies [`fixes`] to a command.
pub fn apply(c: &mut std::process::Command) -> &mut std::process::Command {
    for (k, v) in fixes() {
        match v {
            Some(v) => c.env(k, v),
            None => c.env_remove(k),
        };
    }
    c
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_image_paths_are_taken_out_and_the_rest_stays() {
        let vars = [
            ("APPIMAGE", "/home/u/GitBerserker.AppImage"),
            ("XDG_DATA_DIRS", "/tmp/.mount_ab/usr/share:/usr/local/share:/usr/share"),
            ("GTK_PATH", "/tmp/.mount_ab/usr/lib/gtk-3.0"),
            ("HOME", "/home/u"),
        ]
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let mut out = fixes_for("/tmp/.mount_ab".as_ref(), vars.into_iter());
        out.sort();
        assert_eq!(
            out,
            vec![
                (OsString::from("APPIMAGE"), None),
                (OsString::from("GTK_PATH"), None),
                (OsString::from("XDG_DATA_DIRS"), Some(OsString::from("/usr/local/share:/usr/share"))),
            ]
        );
    }
}
