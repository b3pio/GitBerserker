//! Updates from the public GitHub releases of GitBerserker (one request to GitHub's API, no token
//! needed), another GitHub repository the user names (a fork, with their GitHub connection's token for a
//! private one), or a folder that `scripts/release.ps1` fills. The download is checked against its
//! digest, and a release that gives none is not installed. On Windows the installer runs in update mode and starts GitBerserker again; an AppImage
//! replaces itself and starts again; a .deb or .rpm opens in the system's software installer.

use crate::commands::{blocking, st};
use crate::state::{ApiError, ApiResult};
use berserker_core::hosting::{self, Provider};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// Where updates come from when the setting is blank.
pub const DEFAULT_SOURCE: &str = "b3pio/GitBerserker";
/// A fork's build can name its own source (`owner/name` or a folder); the setting still wins.
const BUILD_SOURCE: Option<&str> = option_env!("GITBERSERKER_UPDATE_SOURCE");
const MAX_INSTALLER: u64 = 300 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    None,
    Folder(PathBuf),
    Github { host: String, owner: String, name: String },
}

fn plain_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// `owner/name`, a GitHub address of the repository, or an absolute folder.
pub fn parse_source(s: &str) -> Source {
    let t = s.trim();
    if t.is_empty() {
        return Source::None;
    }
    let bytes = t.as_bytes();
    if (bytes.len() > 2 && bytes[1] == b':') || t.starts_with("\\\\") || t.starts_with('/') {
        return Source::Folder(PathBuf::from(t));
    }
    if let Some(r) = hosting::parse_remote(t, &[]) {
        if r.provider == Provider::Github {
            return Source::Github { host: r.host, owner: r.owner, name: r.name };
        }
    }
    match t.split_once('/') {
        Some((owner, name)) if plain_name(owner) && plain_name(name.trim_end_matches(".git")) => Source::Github { host: "github.com".into(), owner: owner.into(), name: name.trim_end_matches(".git").into() },
        _ => Source::None,
    }
}

/// The setting, else the build's source, else the project's own releases.
pub fn effective_source(setting: &str, build: Option<&str>) -> String {
    [Some(setting), build].into_iter().flatten().map(str::trim).find(|s| !s.is_empty()).unwrap_or(DEFAULT_SOURCE).to_string()
}

fn configured(app: &AppHandle) -> (String, bool) {
    let state = st(app);
    let s = state.settings.read().unwrap();
    (effective_source(&s.update.source, BUILD_SOURCE), s.update.check)
}

fn version_key(v: &str) -> [u64; 3] {
    let mut out = [0; 3];
    for (i, part) in v.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next().unwrap_or("").split('.').take(3).enumerate() {
        out[i] = part.parse().unwrap_or(0);
    }
    out
}

pub fn newer(candidate: &str, current: &str) -> bool {
    version_key(candidate) > version_key(current)
}

/// What this copy of GitBerserker updates with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Package {
    Setup,
    AppImage,
    Deb,
    Rpm,
}

impl Package {
    pub fn current() -> Package {
        if cfg!(windows) {
            Package::Setup
        } else if std::env::var_os("APPIMAGE").is_some() {
            Package::AppImage
        } else if Path::new("/etc/debian_version").exists() {
            Package::Deb
        } else {
            Package::Rpm
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Package::Setup => "setup",
            Package::AppImage => "appimage",
            Package::Deb => "deb",
            Package::Rpm => "rpm",
        }
    }

    fn describe(self) -> &'static str {
        match self {
            Package::Setup => "Windows setup program",
            Package::AppImage => "AppImage",
            Package::Deb => ".deb package",
            Package::Rpm => ".rpm package",
        }
    }

    /// How the build names it in a release (lowercase), then any file of its kind.
    fn names(self) -> [&'static str; 2] {
        match self {
            Package::Setup => ["_x64-setup.exe", "-setup.exe"],
            Package::AppImage => ["_amd64.appimage", ".appimage"],
            Package::Deb => ["_amd64.deb", ".deb"],
            Package::Rpm => [".x86_64.rpm", ".rpm"],
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Package::Setup => ".exe",
            Package::AppImage => ".appimage",
            Package::Deb => ".deb",
            Package::Rpm => ".rpm",
        }
    }
}

/// Where the installer of a release is, and the digest it must have.
#[derive(Debug, Clone, PartialEq)]
enum Installer {
    File { path: PathBuf, sha256: String },
    /// GitHub's API address of the asset; its digest when GitHub reports one.
    Asset { url: String, name: String, sha256: Option<String> },
}

#[derive(Debug, Clone)]
struct Release {
    version: String,
    date: String,
    notes: String,
    installer: Installer,
}

#[derive(Deserialize)]
struct LatestJson {
    version: String,
    #[serde(default)]
    date: String,
    #[serde(default)]
    notes: String,
    installer: String,
    sha256: String,
}

fn folder_release(dir: &Path, pkg: Package) -> ApiResult<Release> {
    let text = std::fs::read_to_string(dir.join("latest.json")).map_err(|e| ApiError::msg(format!("no release in {}: {e}", dir.display())))?;
    let l: LatestJson = serde_json::from_str(&text).map_err(|e| ApiError::msg(format!("latest.json: {e}")))?;
    if l.installer.contains(['/', '\\']) {
        return Err(ApiError::msg("latest.json names an installer outside its folder"));
    }
    if !l.installer.to_ascii_lowercase().ends_with(pkg.extension()) {
        return Err(ApiError::msg(format!("latest.json names no {}", pkg.describe())));
    }
    Ok(Release { version: l.version, date: l.date, notes: l.notes, installer: Installer::File { path: dir.join(&l.installer), sha256: l.sha256 } })
}

/// GitHub's latest release: the tag is the version, the file for this kind of install is the installer.
fn github_release(v: &Value, pkg: Package) -> ApiResult<Release> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let assets = v.get("assets").and_then(Value::as_array).cloned().unwrap_or_default();
    let name_of = |a: &Value| a.get("name").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    let asset = pkg.names().iter().find_map(|end| assets.iter().find(|a| name_of(a).ends_with(end))).ok_or_else(|| ApiError::msg(format!("release {} has no {} attached", s("tag_name"), pkg.describe())))?;
    let digest = asset.get("digest").and_then(Value::as_str).and_then(|d| d.strip_prefix("sha256:")).map(str::to_string);
    Ok(Release {
        version: s("tag_name").trim_start_matches(['v', 'V']).to_string(),
        date: s("published_at"),
        notes: s("body"),
        installer: Installer::Asset { url: asset.get("url").and_then(Value::as_str).unwrap_or("").to_string(), name: asset.get("name").and_then(Value::as_str).unwrap_or("").to_string(), sha256: digest },
    })
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(120))).http_status_as_error(false).build().into()
}

/// An installer can take many minutes on a slow link, so the download has no overall limit; it fails when
/// it cannot connect, gets no answer, or stops receiving (see copy_watched).
fn download_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_resolve(Some(Duration::from_secs(30)))
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_send_request(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        // Only so a read that never returns ends its thread at last; at this size that is about 40 KB/s.
        .timeout_recv_body(Some(Duration::from_secs(2 * 60 * 60)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// How long a download may receive nothing before it counts as stalled.
const STALL: Duration = Duration::from_secs(60);

/// Copies `reader` into `file` on its own thread, since a read that never returns cannot be interrupted,
/// and gives up when no byte has arrived for `stall`.
fn copy_watched(mut reader: impl Read + Send + 'static, mut file: std::fs::File, stall: Duration) -> std::io::Result<u64> {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::Arc;
    let received = Arc::new(AtomicU64::new(0));
    let abandoned = Arc::new(AtomicBool::new(false));
    let (tx, rx) = std::sync::mpsc::channel();
    let (count, quit) = (received.clone(), abandoned.clone());
    std::thread::spawn(move || {
        let mut buf = vec![0u8; 1 << 16];
        let mut total = 0u64;
        let result = loop {
            if quit.load(Ordering::Relaxed) {
                break Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
            }
            match reader.read(&mut buf) {
                Ok(0) => break file.flush().map(|_| total),
                Ok(n) => {
                    if let Err(e) = file.write_all(&buf[..n]) {
                        break Err(e);
                    }
                    total += n as u64;
                    count.store(total, Ordering::Relaxed);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => break Err(e),
            }
        };
        let _ = tx.send(result);
    });
    let tick = (stall / 4).min(Duration::from_millis(500));
    let (mut seen, mut since) = (0u64, std::time::Instant::now());
    loop {
        match rx.recv_timeout(tick) {
            Ok(result) => return result,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Err(std::io::Error::other("the download stopped")),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                let now = received.load(Ordering::Relaxed);
                if now != seen {
                    (seen, since) = (now, std::time::Instant::now());
                } else if since.elapsed() >= stall {
                    abandoned.store(true, Ordering::Relaxed);
                    return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, format!("nothing arrived for {} seconds", stall.as_secs())));
                }
            }
        }
    }
}

/// The token of the GitHub connection on that host, when there is one (only a private repository needs it).
fn token(app: &AppHandle, host: &str) -> Option<String> {
    let profile = st(app).settings.read().unwrap().profile().id.clone();
    crate::integrations::current_token(&profile, Provider::Github, host)
}

fn github_get_once(http: &ureq::Agent, url: &str, token: Option<&str>, accept: &str) -> ApiResult<ureq::http::Response<ureq::Body>> {
    let mut req = http.get(url).header("User-Agent", "GitBerserker").header("Accept", accept).header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(t) = token {
        req = req.header("Authorization", &format!("Bearer {t}"));
    }
    req.call().map_err(|e| ApiError::msg(format!("GitHub: {e}")))
}

/// Asks with the connection's token, and again without it when GitHub refuses the token (expired or
/// revoked), so a public repository never depends on the connection.
fn github_get(http: &ureq::Agent, url: &str, token: Option<&str>, accept: &str) -> ApiResult<ureq::http::Response<ureq::Body>> {
    let resp = github_get_once(http, url, token, accept)?;
    if token.is_some() && retry_without_token(resp.status().as_u16()) {
        return github_get_once(http, url, None, accept);
    }
    Ok(resp)
}

fn retry_without_token(status: u16) -> bool {
    status == 401
}

fn latest(app: &AppHandle, source: &Source) -> ApiResult<Option<Release>> {
    match source {
        Source::None => Ok(None),
        Source::Folder(dir) => folder_release(dir, Package::current()).map(Some),
        Source::Github { host, owner, name } => {
            let url = format!("{}/repos/{owner}/{name}/releases/latest", Provider::Github.api_root(host));
            let mut resp = github_get(&agent(), &url, token(app, host).as_deref(), "application/vnd.github+json")?;
            let status = resp.status().as_u16();
            match status {
                200 => {
                    let v: Value = resp.body_mut().read_json().map_err(|e| ApiError::msg(format!("GitHub: {e}")))?;
                    github_release(&v, Package::current()).map(Some)
                }
                404 if token(app, host).is_none() => Err(ApiError::msg(format!("{owner}/{name} has no releases, or it is private and GitHub is not connected (Preferences, Git Integrations)"))),
                404 => Err(ApiError::msg(format!("{owner}/{name} has no published release yet, or the GitHub connection cannot see it"))),
                401 => Err(ApiError::msg(format!("{owner}/{name} needs a GitHub connection that can see it (Preferences, Git Integrations)"))),
                _ => Err(ApiError::msg(format!("GitHub: HTTP {status}"))),
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub version: String,
    pub date: String,
    pub notes: String,
    pub available: bool,
    /// `github`, `folder`, or `none` when no source is set.
    pub kind: &'static str,
    pub source: String,
    /// How this copy updates: `setup`, `appimage`, `deb` or `rpm`.
    pub package: &'static str,
}

/// Whether a newer release is published. A GitHub source costs one request to GitHub; a folder, a file read.
#[tauri::command]
pub async fn update_check(app: AppHandle) -> ApiResult<UpdateInfo> {
    let current = app.package_info().version.to_string();
    let (raw, _) = configured(&app);
    let source = parse_source(&raw);
    let kind = match source {
        Source::None => "none",
        Source::Folder(_) => "folder",
        Source::Github { .. } => "github",
    };
    let app2 = app.clone();
    let release = blocking(move || latest(&app2, &source)).await?;
    let package = Package::current().word();
    Ok(match release {
        None => UpdateInfo { current, kind, source: raw, package, ..Default::default() },
        Some(r) => UpdateInfo { available: newer(&r.version, &current), current, version: r.version, date: r.date, notes: r.notes, kind, source: raw, package },
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

/// Where the download goes: an AppImage beside the running one, so putting it in place is a rename on
/// the same disk; anything else with the temp files, under its own name for the software installer.
fn destination(pkg: Package, r: &Release) -> ApiResult<PathBuf> {
    let name = match &r.installer {
        Installer::File { path, .. } => path.file_name().map(|n| n.to_string_lossy().into_owned()),
        Installer::Asset { name, .. } => Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()),
    }
    .unwrap_or_default();
    Ok(match pkg {
        Package::Setup => std::env::temp_dir().join(format!("GitBerserker-{}-setup.exe", r.version)),
        Package::AppImage => {
            let image = PathBuf::from(std::env::var_os("APPIMAGE").ok_or_else(|| ApiError::msg("GitBerserker was not started from its AppImage"))?);
            image.with_file_name(format!(".GitBerserker-{}.AppImage.part", r.version))
        }
        Package::Deb | Package::Rpm if !name.is_empty() => std::env::temp_dir().join(name),
        Package::Deb | Package::Rpm => std::env::temp_dir().join(format!("GitBerserker-{}{}", r.version, pkg.extension())),
    })
}

/// The checksum the installer must have. Nothing is installed without one.
fn expected_digest(installer: &Installer) -> ApiResult<String> {
    let (sum, name) = match installer {
        Installer::File { path, sha256 } => (Some(sha256.as_str()), path.display().to_string()),
        Installer::Asset { name, sha256, .. } => (sha256.as_deref(), name.clone()),
    };
    match sum.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => Ok(s.to_string()),
        None => Err(ApiError::msg(format!("the release gives no checksum for {name}, so it was not installed; download it from the release page instead"))),
    }
}

/// The installer, copied or downloaded and checked.
fn fetch_installer(app: &AppHandle, source: &Source, r: &Release, pkg: Package) -> ApiResult<PathBuf> {
    let expected = expected_digest(&r.installer)?;
    let to = destination(pkg, r)?;
    match &r.installer {
        Installer::File { path, .. } => {
            std::fs::copy(path, &to).map_err(|e| ApiError::msg(format!("{}: {e}", path.display())))?;
        }
        Installer::Asset { url, name, .. } => {
            let host = match source {
                Source::Github { host, .. } => host.clone(),
                _ => "github.com".into(),
            };
            // GitHub answers with a redirect to its file storage; the token is not sent there.
            let resp = github_get(&download_agent(), url, token(app, &host).as_deref(), "application/octet-stream")?;
            if resp.status().as_u16() != 200 {
                return Err(ApiError::msg(format!("GitHub: downloading {name} gave HTTP {}", resp.status().as_u16())));
            }
            let reader = resp.into_body().into_with_config().limit(MAX_INSTALLER).reader();
            let file = std::fs::File::create(&to).map_err(|e| ApiError::msg(format!("{}: {e}", to.display())))?;
            if let Err(e) = copy_watched(reader, file, STALL) {
                let _ = std::fs::remove_file(&to);
                return Err(ApiError::msg(format!("downloading {name}: {e}")));
            }
        }
    }
    let got = sha256_file(&to).map_err(|e| ApiError::msg(e.to_string()))?;
    if !got.eq_ignore_ascii_case(&expected) {
        let _ = std::fs::remove_file(&to);
        return Err(ApiError::msg("the download does not match its checksum, so it was not used"));
    }
    Ok(to)
}

/// Puts the downloaded AppImage in place of the running one and starts it once this process has ended;
/// started any earlier, it would hand itself over to this window and quit.
#[cfg(unix)]
fn swap_image(new: &Path) -> ApiResult<()> {
    use std::os::unix::fs::PermissionsExt;
    let image = PathBuf::from(std::env::var_os("APPIMAGE").ok_or_else(|| ApiError::msg("GitBerserker was not started from its AppImage"))?);
    std::fs::set_permissions(new, std::fs::Permissions::from_mode(0o755)).map_err(|e| ApiError::msg(format!("{}: {e}", new.display())))?;
    std::fs::rename(new, &image).map_err(|e| ApiError::msg(format!("{}: {e}", image.display())))?;
    let mut c = std::process::Command::new("sh");
    c.args(["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec \"$2\"", "sh"]).arg(std::process::id().to_string()).arg(&image);
    berserker_core::host_env::apply(&mut c);
    c.spawn().map_err(|e| ApiError::msg(format!("could not start the new AppImage: {e}")))?;
    Ok(())
}

#[cfg(not(unix))]
fn swap_image(_new: &Path) -> ApiResult<()> {
    Err(ApiError::msg("an AppImage only runs on Linux"))
}

/// Downloads and checks the newer release. The Windows installer and a new AppImage close GitBerserker
/// and start it again (the answer is then empty); a .deb or .rpm opens in the software installer, and the
/// answer says so.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> ApiResult<String> {
    let current = app.package_info().version.to_string();
    let (raw, _) = configured(&app);
    let source = parse_source(&raw);
    let pkg = Package::current();
    let app2 = app.clone();
    let file = blocking(move || {
        let r = latest(&app2, &source)?.ok_or_else(|| ApiError::msg("no update source is set"))?;
        if !newer(&r.version, &current) {
            return Err(ApiError::msg(format!("{current} is already the newest version")));
        }
        fetch_installer(&app2, &source, &r, pkg)
    })
    .await?;
    match pkg {
        Package::Setup => {
            std::process::Command::new(&file).args(["/P", "/UPDATE", "/R"]).spawn().map_err(|e| ApiError::msg(format!("could not start the installer: {e}")))?;
        }
        Package::AppImage => swap_image(&file)?,
        Package::Deb | Package::Rpm => {
            crate::tools::open_with_system(&file.to_string_lossy()).map_err(ApiError::msg)?;
            return Ok(format!("The {} is open in your software installer. Install it there, then start GitBerserker again.", pkg.describe()));
        }
    }
    if let Some(w) = app.get_webview_window("main") {
        crate::window_state::save(&w.as_ref().window());
    }
    app.exit(0);
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions_and_sources() {
        assert!(newer("v0.2.0", "0.1.9") && newer("0.1.10", "0.1.9") && !newer("0.1.0", "0.1.0") && !newer("0.0.9", "0.1.0"));
        assert!(newer("1.0.0", "0.9.9-beta"));
        assert_eq!(parse_source(""), Source::None);
        assert_eq!(parse_source("rune/GitBerserker"), Source::Github { host: "github.com".into(), owner: "rune".into(), name: "GitBerserker".into() });
        assert_eq!(parse_source("https://github.com/rune/GitBerserker.git"), Source::Github { host: "github.com".into(), owner: "rune".into(), name: "GitBerserker".into() });
        assert_eq!(parse_source("git@github.com:rune/GitBerserker.git"), parse_source("rune/GitBerserker"));
        assert_eq!(parse_source("C:\\builds\\releases"), Source::Folder(PathBuf::from("C:\\builds\\releases")));
        assert_eq!(parse_source("/home/rune/releases"), Source::Folder(PathBuf::from("/home/rune/releases")));
        assert_eq!(parse_source("not a source"), Source::None);
        assert_eq!(parse_source("a/b/c"), Source::None);
    }

    #[test]
    fn updates_come_from_the_project_unless_the_setting_or_build_says_otherwise() {
        assert_eq!(parse_source(DEFAULT_SOURCE), Source::Github { host: "github.com".into(), owner: "b3pio".into(), name: "GitBerserker".into() });
        assert_eq!(effective_source("", None), DEFAULT_SOURCE);
        assert_eq!(effective_source("  ", Some(" ")), DEFAULT_SOURCE);
        assert_eq!(effective_source("", Some("o/fork")), "o/fork");
        assert_eq!(effective_source(" /home/rune/releases ", Some("o/fork")), "/home/rune/releases");
        assert!(retry_without_token(401) && !retry_without_token(404) && !retry_without_token(200));
    }

    #[test]
    fn github_releases_name_their_installer() {
        let v = json!({ "tag_name": "v0.3.0", "published_at": "2026-10-20T10:00:00Z", "body": "Faster graph.",
            "assets": [
                { "name": "GitBerserker_0.3.0_x64-setup.exe.sig", "url": "https://api.github.com/repos/o/r/releases/assets/1" },
                { "name": "GitBerserker_0.3.0_x64-setup.exe", "url": "https://api.github.com/repos/o/r/releases/assets/2", "digest": "sha256:abc123" },
                { "name": "GitBerserker_0.3.0_amd64.AppImage", "url": "https://api.github.com/repos/o/r/releases/assets/3" },
                { "name": "GitBerserker_0.3.0_amd64.deb", "url": "https://api.github.com/repos/o/r/releases/assets/4" },
                { "name": "GitBerserker-0.3.0-1.x86_64.rpm", "url": "https://api.github.com/repos/o/r/releases/assets/5" }
            ] });
        let r = github_release(&v, Package::Setup).unwrap();
        assert_eq!((r.version.as_str(), r.notes.as_str()), ("0.3.0", "Faster graph."));
        assert_eq!(r.installer, Installer::Asset { url: "https://api.github.com/repos/o/r/releases/assets/2".into(), name: "GitBerserker_0.3.0_x64-setup.exe".into(), sha256: Some("abc123".into()) });
        let name = |pkg| match github_release(&v, pkg).unwrap().installer {
            Installer::Asset { name, .. } => name,
            other => panic!("{other:?}"),
        };
        assert_eq!(name(Package::AppImage), "GitBerserker_0.3.0_amd64.AppImage");
        assert_eq!(name(Package::Deb), "GitBerserker_0.3.0_amd64.deb");
        assert_eq!(name(Package::Rpm), "GitBerserker-0.3.0-1.x86_64.rpm");
        assert!(github_release(&json!({ "tag_name": "v1", "assets": [] }), Package::Setup).unwrap_err().message.contains("no Windows setup"));
        assert!(github_release(&json!({ "tag_name": "v1", "assets": [] }), Package::AppImage).unwrap_err().message.contains("no AppImage"));
    }

    #[test]
    fn an_installer_without_a_checksum_is_refused() {
        let asset = |sha256: Option<&str>| Installer::Asset { url: "u".into(), name: "GitBerserker_1.0.1_x64-setup.exe".into(), sha256: sha256.map(String::from) };
        assert_eq!(expected_digest(&asset(Some(" abc123 "))).unwrap(), "abc123");
        assert!(expected_digest(&asset(None)).unwrap_err().message.contains("no checksum for GitBerserker_1.0.1_x64-setup.exe"));
        assert!(expected_digest(&asset(Some(""))).is_err());
        assert!(expected_digest(&Installer::File { path: PathBuf::from("setup.exe"), sha256: "  ".into() }).is_err());
    }

    /// Gives its bytes, then waits `then` before the end, like a connection that goes quiet.
    struct Slow {
        data: Vec<u8>,
        then: Duration,
    }

    impl Read for Slow {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.data.is_empty() {
                std::thread::sleep(self.then);
                return Ok(0);
            }
            let n = buf.len().min(self.data.len());
            buf[..n].copy_from_slice(&self.data[..n]);
            self.data.drain(..n);
            Ok(n)
        }
    }

    #[test]
    fn a_download_fails_when_it_stalls_and_not_for_taking_long() {
        let dir = std::env::temp_dir().join(format!("gb-download-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = || std::fs::File::create(dir.join("part")).unwrap();
        let n = copy_watched(Slow { data: vec![7; 200_000], then: Duration::ZERO }, file(), Duration::from_millis(300)).unwrap();
        assert_eq!(n, 200_000);
        assert_eq!(std::fs::read(dir.join("part")).unwrap().len(), 200_000);
        let started = std::time::Instant::now();
        let e = copy_watched(Slow { data: vec![7; 10], then: Duration::from_secs(2) }, file(), Duration::from_millis(300)).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_millis(1500), "the stall is noticed without waiting for the read");
        std::thread::sleep(Duration::from_secs(2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_releases_stay_in_their_folder() {
        let dir = std::env::temp_dir().join(format!("gb-update-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("latest.json"), r#"{ "version": "0.2.0", "installer": "..\\evil.exe", "sha256": "x" }"#).unwrap();
        assert!(folder_release(&dir, Package::Setup).is_err());
        std::fs::write(dir.join("setup.exe"), b"installer bytes").unwrap();
        let sum = sha256_file(&dir.join("setup.exe")).unwrap();
        std::fs::write(dir.join("latest.json"), format!(r#"{{ "version": "0.2.0", "notes": "n", "installer": "setup.exe", "sha256": "{sum}" }}"#)).unwrap();
        assert!(folder_release(&dir, Package::AppImage).unwrap_err().message.contains("no AppImage"));
        let r = folder_release(&dir, Package::Setup).unwrap();
        assert_eq!((r.version.as_str(), r.notes.as_str()), ("0.2.0", "n"));
        assert_eq!(sum.len(), 64);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
