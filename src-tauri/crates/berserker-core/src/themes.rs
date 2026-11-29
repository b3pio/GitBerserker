//! Theme catalogue: the two themes we ship and the `.jsonc` files in `<config>/themes`. Themes get there through
//! "Import themes...": theme files are copied as they are, and an `.asar` archive gives up every theme file in
//! it. An archive's `base.jsonc` and its `dark`/`light` default themes are kept in `themes/base` as the layers
//! partial themes are resolved over.

use crate::asar::Asar;
use crate::error::{Error, Result};
use crate::theme_file::{self, Layers, Scheme, Section, ThemeDoc};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const DEFAULT_THEME: &str = "berserker-dark";

/// Same as `identifier` in tauri.conf.json: the CLI has to find the app's config folder without Tauri.
const BUNDLE_ID: &str = "com.gitberserker.desktop";
const MAX_THEME_BYTES: u64 = 2 * 1024 * 1024;

const BERSERKER_DARK: &str = include_str!("builtin_themes/berserker-dark.jsonc");
const BERSERKER_LIGHT: &str = include_str!("builtin_themes/berserker-light.jsonc");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    Builtin,
    /// A file in the themes folder.
    Imported,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeInfo {
    pub id: String,
    pub name: String,
    pub scheme: Scheme,
    pub source: Source,
    /// The file in the themes folder.
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedTheme {
    pub id: String,
    pub name: String,
    pub scheme: Scheme,
    pub source: Source,
    /// CSS custom properties (`--app-bg`, `--lane-3`, `--background`, ...) with CSS colour values.
    pub vars: BTreeMap<String, String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ThemeEnv {
    pub config_dir: PathBuf,
}

impl ThemeEnv {
    pub fn new(config_dir: &Path) -> ThemeEnv {
        ThemeEnv { config_dir: config_dir.to_path_buf() }
    }

    pub fn themes_dir(&self) -> PathBuf {
        self.config_dir.join("themes")
    }

    /// Base values and scheme defaults that partial themes are resolved over. Each archive's set sits in a folder
    /// of its own below this one; the files directly in it are the one shared set earlier versions kept.
    fn layers_dir(&self) -> PathBuf {
        self.themes_dir().join("base")
    }

    /// Which archive's layer set each imported theme file uses.
    fn sources_file(&self) -> PathBuf {
        self.layers_dir().join("sources.json")
    }

    /// The layer set of the last archive imported that had one: what a theme imported on its own uses.
    fn latest_file(&self) -> PathBuf {
        self.layers_dir().join("latest")
    }
}

fn is_set_id(set: &str) -> bool {
    !set.is_empty() && set.chars().all(|c| c.is_ascii_hexdigit())
}

fn latest_set(env: &ThemeEnv) -> Option<String> {
    let set = std::fs::read_to_string(env.latest_file()).ok()?.trim().to_string();
    (is_set_id(&set) && env.layers_dir().join(&set).is_dir()).then_some(set)
}

type Sources = BTreeMap<String, String>;

fn read_sources(env: &ThemeEnv) -> Sources {
    std::fs::read(env.sources_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_sources(env: &ThemeEnv, sources: &Sources) -> Result<()> {
    std::fs::create_dir_all(env.layers_dir())?;
    std::fs::write(env.sources_file(), serde_json::to_vec_pretty(sources)?)?;
    Ok(())
}

/// The layer folder of a theme file: its archive's, else the shared one.
fn layer_dir_of(env: &ThemeEnv, file: &str) -> PathBuf {
    match read_sources(env).get(file) {
        Some(set) if is_set_id(set) => env.layers_dir().join(set),
        _ => env.layers_dir(),
    }
}

/// FNV-1a: a stable name for a layer set, so the same archive imported again lands in the same folder.
fn layer_set_id(parts: &[&str]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts {
        for b in p.bytes().chain([0]) {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{h:016x}")
}

/// The folder the app itself uses, for callers that do not run inside Tauri (the `berserk` CLI).
pub fn default_config_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("GITBERSERKER_CONFIG_DIR") {
        return Some(PathBuf::from(d));
    }
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?
    };
    Some(base.join(BUNDLE_ID))
}

// ---------------------------------------------------------------- catalogue

fn builtin() -> &'static [(&'static str, ThemeDoc)] {
    static DOCS: OnceLock<Vec<(&'static str, ThemeDoc)>> = OnceLock::new();
    DOCS.get_or_init(|| {
        vec![
            ("berserker-dark", theme_file::parse_theme(BERSERKER_DARK).expect("shipped dark theme parses")),
            ("berserker-light", theme_file::parse_theme(BERSERKER_LIGHT).expect("shipped light theme parses")),
        ]
    })
}

fn info(id: impl Into<String>, doc: &ThemeDoc, source: Source, path: Option<String>) -> ThemeInfo {
    ThemeInfo { id: id.into(), name: doc.name.clone(), scheme: doc.scheme, source, path }
}

fn is_external_theme(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.ends_with(".json") || l.ends_with(".jsonc")
}

fn read_theme_text(path: &Path) -> Result<String> {
    if std::fs::metadata(path)?.len() > MAX_THEME_BYTES {
        return Err(Error::msg(format!("{} is too large for a theme", path.display())));
    }
    Ok(std::fs::read_to_string(path)?)
}

/// The usable theme files in a folder, by name.
fn scan_dir(dir: &Path) -> Vec<(String, PathBuf, ThemeDoc)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(String, PathBuf, ThemeDoc)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !is_external_theme(&name) || !e.path().is_file() {
                return None;
            }
            let doc = theme_file::parse_theme(&read_theme_text(&e.path()).ok()?).ok()?;
            Some((name, e.path(), doc))
        })
        .collect();
    found.sort_by(|a, b| a.2.name.cmp(&b.2.name).then_with(|| a.0.cmp(&b.0)));
    found
}

/// Shipped themes first, then the themes folder by name.
pub fn list(env: &ThemeEnv) -> Vec<ThemeInfo> {
    let mut out: Vec<ThemeInfo> = builtin().iter().map(|(id, doc)| info(*id, doc, Source::Builtin, None)).collect();
    out.extend(scan_dir(&env.themes_dir()).into_iter().map(|(name, path, doc)| info(format!("imported:{name}"), &doc, Source::Imported, Some(path.display().to_string()))));
    out
}

fn load(env: &ThemeEnv, id: &str) -> Result<(ThemeInfo, ThemeDoc)> {
    if let Some((bid, doc)) = builtin().iter().find(|(b, _)| *b == id) {
        return Ok((info(*bid, doc, Source::Builtin, None), doc.clone()));
    }
    let name = id.strip_prefix("imported:").ok_or_else(|| Error::msg(format!("unknown theme {id}")))?;
    if name.contains(['/', '\\', ':']) || name.starts_with('.') || !is_external_theme(name) {
        return Err(Error::msg(format!("{id} is not a theme file name")));
    }
    let path = env.themes_dir().join(name);
    let doc = theme_file::parse_theme(&read_theme_text(&path)?).map_err(|e| Error::msg(format!("{name}: {e}")))?;
    Ok((info(id, &doc, Source::Imported, Some(path.display().to_string())), doc))
}

/// Stand-in for a default theme when no import kept one: our theme of the scheme with the parts that would
/// override a user's standard keys (the `berserker` section and the two extra lanes) removed.
fn fallback_defaults(scheme: Scheme) -> Option<ThemeDoc> {
    let mut doc = builtin().iter().find(|(_, d)| d.scheme == scheme)?.1.clone();
    doc.sections.remove("berserker");
    if let Some(root) = doc.sections.get_mut("root") {
        root.remove("graph-color-10");
        root.remove("graph-color-11");
    }
    Some(doc)
}

/// What a partial theme is resolved over: the base values and default theme of the scheme its import kept,
/// else our own theme of the scheme.
fn layers_for(env: &ThemeEnv, file: &str, scheme: Scheme) -> (Option<Section>, Option<ThemeDoc>) {
    let dir = layer_dir_of(env, file);
    let base = read_theme_text(&dir.join("base.jsonc")).ok().and_then(|t| theme_file::parse_base(&t).ok());
    let defaults = read_theme_text(&dir.join(format!("{}.jsonc", scheme.as_str())))
        .ok()
        .and_then(|t| theme_file::parse_theme(&t).ok())
        .or_else(|| fallback_defaults(scheme));
    (base, defaults)
}

/// Every section of a theme with all values evaluated. Shipped themes are self-contained; every other theme
/// is layered over the base values and the default theme of its scheme.
pub fn resolve_sections(env: &ThemeEnv, id: &str) -> Result<(ThemeInfo, theme_file::Resolved)> {
    let (info, doc) = load(env, id)?;
    let res = if info.source == Source::Builtin {
        theme_file::resolve(&doc, &Layers { base: None, defaults: None })
    } else {
        let (base, defaults) = layers_for(env, id.strip_prefix("imported:").unwrap_or(id), doc.scheme);
        theme_file::resolve(&doc, &Layers { base: base.as_ref(), defaults: defaults.as_ref() })
    };
    Ok((info, res))
}

/// Resolves a theme to the CSS variables the UI applies.
pub fn resolve(env: &ThemeEnv, id: &str) -> Result<ResolvedTheme> {
    let (info, res) = resolve_sections(env, id)?;
    Ok(ResolvedTheme { id: info.id, name: info.name, scheme: info.scheme, source: info.source, vars: theme_file::css_vars(&res), warnings: res.warnings })
}

/// A file name stem that is safe on every system.
fn clean_stem(stem: &str) -> String {
    let clean: String = stem.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ' | '.' | '(' | ')') { c } else { '_' }).collect();
    let clean = clean.trim().trim_matches('.').to_string();
    if clean.is_empty() { "theme".to_string() } else { clean }
}

// ---------------------------------------------------------------- importing

/// Copies a `.jsonc` theme file into `<config>/themes`; importing the same file name again replaces it. It is
/// resolved over the layers of the last archive imported, as the app it came from would.
pub fn import(env: &ThemeEnv, src: &Path) -> Result<ThemeInfo> {
    let text = read_theme_text(src)?;
    let doc = theme_file::parse_theme(&text).map_err(|e| Error::msg(format!("{} is not a usable theme: {e}", src.display())))?;
    let dir = env.themes_dir();
    std::fs::create_dir_all(&dir)?;
    let name = format!("{}.jsonc", clean_stem(&src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()));
    let dest = dir.join(&name);
    std::fs::write(&dest, text)?;
    let mut sources = read_sources(env);
    let changed = match latest_set(env) {
        Some(set) => sources.insert(name.clone(), set.clone()).as_ref() != Some(&set),
        None => sources.remove(&name).is_some(),
    };
    if changed {
        write_sources(env, &sources)?;
    }
    Ok(info(format!("imported:{name}"), &doc, Source::Imported, Some(dest.display().to_string())))
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub imported: Vec<ThemeInfo>,
    /// One line per picked file that gave no theme.
    pub errors: Vec<String>,
}

/// Imports what the user picked: theme files as they are, `.asar` archives for the theme files inside them.
pub fn import_paths(env: &ThemeEnv, paths: &[PathBuf]) -> ImportReport {
    let mut report = ImportReport::default();
    for p in paths {
        let is_archive = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("asar"));
        let done = if is_archive { import_archive(env, p) } else { import(env, p).map(|t| vec![t]) };
        match done {
            Ok(themes) => report.imported.extend(themes),
            Err(e) => report.errors.push(e.to_string()),
        }
    }
    report
}

/// `.json`, `.jsonc` and `.jsonc-default` (the extension some apps give their stock themes).
fn theme_stem(name: &str) -> Option<&str> {
    [".jsonc-default", ".jsonc", ".json"].iter().find_map(|ext| name.strip_suffix(ext))
}

struct Found {
    stem: String,
    text: String,
    doc: ThemeDoc,
}

pub fn import_archive(env: &ThemeEnv, path: &Path) -> Result<Vec<ThemeInfo>> {
    let asar = Asar::open(path)?;
    let (mut base, mut found) = (None, Vec::new());
    for (entry, size) in asar.list() {
        if size > MAX_THEME_BYTES || entry.split('/').any(|p| p == "node_modules") {
            continue;
        }
        let file = entry.rsplit('/').next().unwrap_or(&entry);
        let Some(stem) = theme_stem(file) else { continue };
        let Ok(text) = asar.read_string(&entry) else { continue };
        match theme_file::parse_theme(&text) {
            Ok(doc) => found.push(Found { stem: stem.to_string(), text, doc }),
            Err(_) if file == "base.jsonc" && base.is_none() && theme_file::parse_base(&text).is_ok() => base = Some(text),
            Err(_) => {}
        }
    }
    if found.is_empty() {
        return Err(Error::msg(format!("{} holds no theme files", path.display())));
    }
    import_found(env, base.as_deref(), &found)
}

/// The archive's layers go in a folder of their own, so importing another archive never changes how the themes
/// of an earlier one look. They are written once every theme is in place. An archive without layers is
/// treated like single theme files: its new themes use the last archive's layers.
fn import_found(env: &ThemeEnv, base: Option<&str>, found: &[Found]) -> Result<Vec<ThemeInfo>> {
    let dir = env.themes_dir();
    std::fs::create_dir_all(&dir)?;
    let defaults: Vec<&Found> = found.iter().filter(|f| f.stem == f.doc.scheme.as_str()).collect();
    let prefixes = name_prefixes(defaults.iter().map(|f| &f.doc));
    let mut out = Vec::new();
    for f in found {
        let short = short_name(&prefixes, &f.doc.name);
        let text = short.and_then(|s| with_name(&f.text, &f.doc.name, s)).unwrap_or_else(|| f.text.clone());
        let doc = theme_file::parse_theme(&text)?;
        let file = place(&dir, &doc.name, &text)?;
        out.push((file, doc));
    }
    let mut parts: Vec<&str> = vec![base.unwrap_or("")];
    for scheme in [Scheme::Dark, Scheme::Light] {
        parts.push(defaults.iter().find(|f| f.stem == scheme.as_str()).map_or("", |f| f.text.as_str()));
    }
    let has_layers = base.is_some() || !defaults.is_empty();
    let set = if has_layers {
        let set = layer_set_id(&parts);
        let layers = env.layers_dir().join(&set);
        std::fs::create_dir_all(&layers)?;
        if let Some(base) = base {
            std::fs::write(layers.join("base.jsonc"), base)?;
        }
        for f in &defaults {
            std::fs::write(layers.join(format!("{}.jsonc", f.stem)), &f.text)?;
        }
        std::fs::write(env.latest_file(), &set)?;
        Some(set)
    } else {
        latest_set(env)
    };
    if let Some(set) = set {
        let mut sources = read_sources(env);
        for (file, _) in &out {
            if has_layers {
                sources.insert(file.clone(), set.clone());
            } else {
                // A reused identical file keeps the layers it was imported with.
                sources.entry(file.clone()).or_insert_with(|| set.clone());
            }
        }
        write_sources(env, &sources)?;
    }
    Ok(out.into_iter().map(|(file, doc)| info(format!("imported:{file}"), &doc, Source::Imported, Some(dir.join(&file).display().to_string()))).collect())
}

/// Writes a theme as `<name>.jsonc` in the themes folder, named after the theme. A file that already holds the
/// same text is reused and one that holds something else is kept, with the copy numbered instead.
fn place(dir: &Path, name: &str, text: &str) -> Result<String> {
    let stem = clean_stem(name);
    for n in 1..100 {
        let file = if n == 1 { format!("{stem}.jsonc") } else { format!("{stem} {n}.jsonc") };
        let dest = dir.join(&file);
        if !dest.exists() {
            std::fs::write(&dest, text)?;
            return Ok(file);
        }
        if std::fs::read_to_string(&dest).is_ok_and(|t| t == text) {
            return Ok(file);
        }
    }
    Err(Error::msg(format!("no free file name for the theme {name}")))
}

/// What an app puts before the scheme in its default themes' names ("Acme " in "Acme Dark"). Its other themes
/// repeat it ("Acme Midnight"), so it is dropped and the picker shows each theme's own name.
fn name_prefixes<'a>(defaults: impl Iterator<Item = &'a ThemeDoc>) -> Vec<String> {
    let mut out: Vec<String> = defaults
        .filter_map(|d| {
            let scheme = d.scheme.as_str();
            let cut = d.name.len().checked_sub(scheme.len()).filter(|&i| d.name.is_char_boundary(i))?;
            let (head, tail) = d.name.split_at(cut);
            (tail.eq_ignore_ascii_case(scheme) && head.ends_with(' ') && !head.trim().is_empty()).then(|| head.to_string())
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

fn short_name<'a>(prefixes: &[String], name: &'a str) -> Option<&'a str> {
    prefixes.iter().find_map(|p| name.strip_prefix(p.as_str())).map(str::trim).filter(|s| !s.is_empty())
}

/// The theme's text with its `meta.name` changed, or None when the name is not written plainly.
fn with_name(text: &str, old: &str, new: &str) -> Option<String> {
    let meta = text.find("\"meta\"")?;
    let (from, to) = (serde_json::to_string(old).ok()?, serde_json::to_string(new).ok()?);
    let at = meta + text[meta..].find(&from)?;
    let out = format!("{}{to}{}", &text[..at], &text[at + from.len()..]);
    (theme_file::parse_theme(&out).ok()?.name == new).then_some(out)
}

// ---------------------------------------------------------------- upgrades

/// Old theme ids and the ids their files have now.
pub type Renamed = BTreeMap<String, String>;

/// Earlier versions copied an app's themes in under that app's name ("Acme Midnight.jsonc"). Each such file is
/// renamed to the theme's own name ("Midnight.jsonc") and its `meta.name` follows; a file whose new name is
/// taken is left as it is. Finds nothing to do once done, so it runs on every start. A file that cannot be
/// renamed now (held open by another program) is skipped and tried again next start; the files renamed before
/// it are still reported, so saved settings follow them.
pub fn tidy_theme_names(env: &ThemeEnv) -> Result<Renamed> {
    let layers = env.layers_dir();
    let defaults: Vec<ThemeDoc> = [Scheme::Dark, Scheme::Light]
        .iter()
        .filter_map(|s| read_theme_text(&layers.join(format!("{}.jsonc", s.as_str()))).ok().and_then(|t| theme_file::parse_theme(&t).ok()))
        .collect();
    let prefixes = name_prefixes(defaults.iter());
    let mut renamed = Renamed::new();
    let dir = env.themes_dir();
    for (file, path, doc) in scan_dir(&dir) {
        let Some(short) = short_name(&prefixes, &doc.name) else { continue };
        let Ok(text) = read_theme_text(&path) else { continue };
        let new_text = with_name(&text, &doc.name, short);
        let new_file = prefixes.iter().find_map(|p| file.strip_prefix(p.as_str())).map(str::trim_start).filter(|f| theme_stem(f).is_some_and(|s| !s.trim().is_empty()));
        match new_file {
            Some(new_file) => {
                let dest = dir.join(new_file);
                if dest.exists() || std::fs::rename(&path, &dest).is_err() {
                    continue;
                }
                renamed.insert(format!("imported:{file}"), format!("imported:{new_file}"));
                // A failed write leaves the old meta.name, which the next start fixes in place.
                if let Some(t) = new_text {
                    let _ = std::fs::write(&dest, t);
                }
            }
            None => {
                if let Some(t) = new_text {
                    let _ = std::fs::write(&path, t);
                }
            }
        }
    }
    if !renamed.is_empty() {
        let mut sources = read_sources(env);
        let before = sources.len();
        for (old, new) in &renamed {
            if let Some(set) = sources.remove(old.trim_start_matches("imported:")) {
                sources.insert(new.trim_start_matches("imported:").to_string(), set);
            }
        }
        if before > 0 {
            let _ = write_sources(env, &sources);
        }
    }
    Ok(renamed)
}

fn loose(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The id a saved theme setting should hold now, when it differs: a renamed file's new id, or for an id of a
/// kind this version no longer reads (`<source>:<theme>`), the copy of that theme in the themes folder, else
/// the default theme.
pub fn follow_id(env: &ThemeEnv, id: &str, renamed: &Renamed) -> Option<String> {
    if let Some(new) = renamed.get(id) {
        return Some(new.clone());
    }
    if id.starts_with("imported:") || builtin().iter().any(|(b, _)| *b == id) {
        return None;
    }
    let wanted = id.split_once(':').map(|(_, t)| loose(theme_stem(t).unwrap_or(t))).filter(|w| !w.is_empty());
    let copy = wanted.and_then(|w| {
        scan_dir(&env.themes_dir()).into_iter().find(|(file, _, doc)| loose(&doc.name) == w || theme_stem(file).is_some_and(|s| loose(s) == w)).map(|(file, _, _)| format!("imported:{file}"))
    });
    Some(copy.unwrap_or_else(|| DEFAULT_THEME.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme_file::{contrast, Rgba};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("gb tests [x]").join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn shipped_dark_theme_is_the_house_palette() {
        let t = resolve(&ThemeEnv::new(&scratch("t-none")), "berserker-dark").unwrap();
        assert!(t.warnings.is_empty(), "{:?}", t.warnings);
        assert_eq!((t.name.as_str(), t.scheme, t.source), ("Berserker Dark", Scheme::Dark, Source::Builtin));
        for (k, want) in [
            ("--app-bg", "#131518"),
            ("--panel-bg", "#191c20"),
            ("--panel-bg-2", "#1f2328"),
            ("--panel-bg-3", "#262b31"),
            ("--text", "#e7e9ec"),
            ("--text-muted", "#9ba3ad"),
            ("--border", "rgba(255,255,255,0.08)"),
            ("--accent", "#d4a24c"),
            ("--add", "#6cc48a"),
            ("--del", "#e0625a"),
            ("--mod", "#6fa8dc"),
            ("--conflict", "#e59a4b"),
            ("--primary", "#d4a24c"),
            ("--background", "#131518"),
        ] {
            assert_eq!(t.vars[k], want, "{k}");
        }
        let accent = Rgba::parse(&t.vars["--accent"]).unwrap();
        let lanes: Vec<String> = (0..12).map(|i| t.vars[&format!("--lane-{i}")].clone()).collect();
        let mut unique = lanes.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 12, "twelve different lane colours");
        assert!(!lanes.contains(&t.vars["--accent"]));
        let panel = Rgba::parse(&t.vars["--panel-bg"]).unwrap();
        for l in &lanes {
            assert!(contrast(Rgba::parse(l).unwrap(), panel) >= 4.0, "{l} is readable on the panel");
        }
        assert!(contrast(accent, panel) >= 6.0);
    }

    #[test]
    fn serialised_shape_is_what_the_ui_expects() {
        let t = resolve(&ThemeEnv::new(&scratch("t-shape")), "berserker-dark").unwrap();
        let v = serde_json::to_value(&t).unwrap();
        assert_eq!((v["scheme"].as_str(), v["source"].as_str()), (Some("dark"), Some("builtin")));
        assert!(v["vars"]["--app-bg"].is_string() && v["warnings"].is_array());
        assert_eq!(serde_json::to_value(Source::Imported).unwrap(), "imported");
        let info = serde_json::to_value(&list(&ThemeEnv::new(&scratch("t-shape")))[1]).unwrap();
        assert_eq!(info, serde_json::json!({ "id": "berserker-light", "name": "Berserker Light", "scheme": "light", "source": "builtin", "path": null }));
        let report = serde_json::to_value(ImportReport::default()).unwrap();
        assert_eq!(report, serde_json::json!({ "imported": [], "errors": [] }));
    }

    #[test]
    fn shipped_light_theme_is_the_house_palette() {
        let t = resolve(&ThemeEnv::new(&scratch("t-none2")), "berserker-light").unwrap();
        assert!(t.warnings.is_empty(), "{:?}", t.warnings);
        assert_eq!(t.scheme, Scheme::Light);
        for (k, want) in [
            ("--app-bg", "#f3f5f7"),
            ("--panel-bg", "#ffffff"),
            ("--panel-bg-2", "#eef1f4"),
            ("--panel-bg-3", "#e4e8ec"),
            ("--text", "#1d232b"),
            ("--text-muted", "#5b6672"),
            ("--accent", "#9a6b18"),
            ("--accent-ink", "#ffffff"),
            ("--add", "#2e8b57"),
            ("--del", "#c0392b"),
            ("--mod", "#2f6fb1"),
            ("--conflict", "#b9661e"),
        ] {
            assert_eq!(t.vars[k], want, "{k}");
        }
        let bg = Rgba::parse(&t.vars["--panel-bg"]).unwrap();
        for i in 0..12 {
            let c = &t.vars[&format!("--lane-{i}")];
            assert!(contrast(Rgba::parse(c).unwrap(), bg) >= 3.0, "lane {i} {c} reads on white");
        }
    }

    #[test]
    fn imports_lists_and_resolves_user_themes() {
        let dir = scratch("t-import");
        let env = ThemeEnv::new(&dir.join("config [x]"));
        let src = dir.join("my theme!.json");
        std::fs::write(&src, "{ // partial light theme\n \"meta\": { \"name\": \"Paper\", \"scheme\": \"light\" },\n \"themeValues\": { \"root\": { \"app__bg0\": \"#FAF6EE\", }, },\n}\n").unwrap();
        assert!(list(&env).iter().all(|t| t.source == Source::Builtin));
        let imported = import(&env, &src).unwrap();
        assert_eq!((imported.id.as_str(), imported.name.as_str(), imported.source), ("imported:my theme_.jsonc", "Paper", Source::Imported));
        assert!(env.themes_dir().join("my theme_.jsonc").is_file());
        let all = list(&env);
        assert_eq!(all.len(), 3);
        assert_eq!(all[2].id, imported.id);
        let t = resolve(&env, &imported.id).unwrap();
        assert_eq!(t.vars["--app-bg"], "#faf6ee");
        assert_eq!(t.vars["--panel-bg"], "#ffffff", "missing values come from the default theme of the scheme");
        assert_eq!(t.vars["--accent"], "#9a6b18");

        let junk = dir.join("junk.json");
        std::fs::write(&junk, "{ \"meta\": { \"name\": \"x\", \"scheme\": \"purple\" } }").unwrap();
        assert!(import(&env, &junk).is_err());
        std::fs::write(&junk, "not json").unwrap();
        assert!(import(&env, &junk).is_err());
        let report = import_paths(&env, &[src.clone(), junk.clone(), dir.join("missing.asar")]);
        assert_eq!((report.imported.len(), report.errors.len()), (1, 2), "{:?}", report.errors);
        assert!(resolve(&env, "imported:../settings.json").is_err());
        assert!(resolve(&env, "imported:D:other.jsonc").is_err() && resolve(&env, "imported:settings.txt").is_err());
        assert!(resolve(&env, "imported:nope.jsonc").is_err());
        assert!(resolve(&env, "other-app:dark").is_err(), "themes are only read from the themes folder");
        assert!(resolve(&env, "whatever").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    const ACME_DARK: &str = r##"{ "meta": { "name": "Acme Dark", "scheme": "dark" }, "themeValues": { "root": { "app__bg0": "#101010", "panel__bg0": "lighten(@app__bg0, 5%)" } } }"##;
    const ACME_LIGHT: &str = r##"{ "meta": { "name": "Acme Light", "scheme": "light" }, "themeValues": { "root": { "app__bg0": "#fcfcfc" } } }"##;
    const NIGHT: &str = r##"{
      // a partial theme
      "meta": { "name": "Acme Night", "scheme": "dark" },
      "themeValues": { "root": { "app__bg0": "#000000", "text-accent": "#FF0000" } }
    }"##;

    #[test]
    fn an_archive_gives_up_its_themes_and_layers() {
        let dir = scratch("t-asar");
        let env = ThemeEnv::new(&dir.join("config"));
        let archive = dir.join("themes [x].asar");
        std::fs::write(
            &archive,
            crate::asar::pack(&[
                ("static/bases/base.jsonc", r##"{ "text-normal": "#ABCDEF" }"##),
                ("static/stock/dark.jsonc-default", ACME_DARK),
                ("static/stock/light.jsonc-default", ACME_LIGHT),
                ("static/extra/night.jsonc", NIGHT),
                ("static/extra/broken.jsonc", "{"),
                ("package.json", r#"{ "name": "acme" }"#),
                ("node_modules/x/theme.json", &NIGHT.replace("Acme Night", "Vendored")),
            ]),
        )
        .unwrap();
        std::fs::create_dir_all(env.themes_dir()).unwrap();
        std::fs::write(env.themes_dir().join("Dark.jsonc"), "my own notes").unwrap();

        let report = import_paths(&env, &[archive.clone()]);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let mut got: Vec<(String, String)> = report.imported.iter().map(|t| (t.id.clone(), t.name.clone())).collect();
        got.sort();
        assert_eq!(got, [("imported:Dark 2.jsonc".to_string(), "Dark".to_string()), ("imported:Light.jsonc".into(), "Light".into()), ("imported:Night.jsonc".into(), "Night".into())]);
        assert_eq!(std::fs::read_to_string(env.themes_dir().join("Dark.jsonc")).unwrap(), "my own notes", "a file of the user's is never overwritten");
        assert!(std::fs::read_to_string(env.themes_dir().join("Night.jsonc")).unwrap().contains("// a partial theme"), "comments survive the rename");
        let set = layer_dir_of(&env, "Night.jsonc");
        assert_ne!(set, env.layers_dir());
        for f in ["base.jsonc", "dark.jsonc", "light.jsonc"] {
            assert!(set.join(f).is_file(), "{f}");
        }

        let t = resolve(&env, "imported:Night.jsonc").unwrap();
        assert_eq!(t.vars["--app-bg"], "#000000");
        assert_eq!(t.vars["--panel-bg"], "#0d0d0d", "the kept default theme is re-evaluated against the theme's own values");
        assert_eq!(t.vars["--text"], "#abcdef", "the kept base fills what neither defines");
        assert_eq!(t.vars["--accent"], "#ff0000");

        let again = import_paths(&env, &[archive]);
        assert!(again.imported.iter().any(|t| t.id == "imported:Night.jsonc"), "an identical copy is reused");
        assert_eq!(list(&env).len(), 5, "two shipped and three imported; the user's own file is not a theme");

        std::fs::write(&dir.join("empty.asar"), crate::asar::pack(&[("readme.txt", "hi")])).unwrap();
        assert!(import_archive(&env, &dir.join("empty.asar")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_archive_leaves_the_first_ones_themes_alone() {
        let dir = scratch("t-asar-two");
        let env = ThemeEnv::new(&dir.join("config"));
        let (a, b) = (dir.join("a.asar"), dir.join("b.asar"));
        std::fs::write(&a, crate::asar::pack(&[("base.jsonc", r##"{ "text-normal": "#ABCDEF" }"##), ("dark.jsonc", ACME_DARK), ("night.jsonc", NIGHT)])).unwrap();
        let beta_dark = r##"{ "meta": { "name": "Beta Dark", "scheme": "dark" }, "themeValues": { "root": { "app__bg0": "#202020", "panel__bg0": "lighten(@app__bg0, 20%)" } } }"##;
        let dusk = r##"{ "meta": { "name": "Beta Dusk", "scheme": "dark" }, "themeValues": { "root": { "app__bg0": "#111111" } } }"##;
        std::fs::write(&b, crate::asar::pack(&[("dark.jsonc", beta_dark), ("dusk.jsonc", dusk)])).unwrap();

        assert!(import_paths(&env, &[a.clone()]).errors.is_empty());
        let night = resolve(&env, "imported:Night.jsonc").unwrap().vars;
        assert!(import_paths(&env, &[b]).errors.is_empty());
        assert_eq!(resolve(&env, "imported:Night.jsonc").unwrap().vars, night, "Night still resolves over its own archive's layers");
        let d = resolve(&env, "imported:Dusk.jsonc").unwrap().vars;
        assert_ne!(d["--text"], "#abcdef", "the first archive's base is not mixed under the second's defaults");
        assert_ne!(d["--panel-bg"], night["--panel-bg"]);
        assert!(import_paths(&env, &[a]).errors.is_empty());
        assert_eq!(resolve(&env, "imported:Night.jsonc").unwrap().vars, night, "importing it again reuses its layer set");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn themes_imported_after_an_archive_resolve_over_its_layers() {
        let dir = scratch("t-asar-then-file");
        let env = ThemeEnv::new(&dir.join("config"));
        let a = dir.join("a.asar");
        std::fs::write(&a, crate::asar::pack(&[("base.jsonc", r##"{ "text-normal": "#ABCDEF" }"##), ("dark.jsonc", ACME_DARK)])).unwrap();
        let single = dir.join("night.jsonc");
        std::fs::write(&single, NIGHT).unwrap();
        let bare = dir.join("bare.asar");
        std::fs::write(&bare, crate::asar::pack(&[("dusk.jsonc", r##"{ "meta": { "name": "Dusk", "scheme": "dark" }, "themeValues": { "root": { "app__bg0": "#000000" } } }"##)])).unwrap();

        assert!(import_paths(&env, &[a, single, bare]).errors.is_empty());
        for id in ["imported:night.jsonc", "imported:Dusk.jsonc"] {
            let t = resolve(&env, id).unwrap();
            assert_eq!(t.vars["--text"], "#abcdef", "{id} takes the archive's base");
            assert_eq!(t.vars["--panel-bg"], "#0d0d0d", "{id} takes the archive's default theme");
        }

        let fresh = ThemeEnv::new(&dir.join("fresh"));
        let t = resolve(&fresh, &import(&fresh, &dir.join("night.jsonc")).unwrap().id).unwrap();
        assert_ne!(t.vars["--text"], "#abcdef", "with no archive imported our own theme fills in");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_cannot_be_renamed_does_not_lose_the_other_renames() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("t-tidy-held");
        let env = ThemeEnv::new(&dir.join("config"));
        let (themes, layers) = (env.themes_dir(), env.layers_dir());
        std::fs::create_dir_all(&layers).unwrap();
        std::fs::write(layers.join("dark.jsonc"), ACME_DARK).unwrap();
        std::fs::write(themes.join("Acme Night.jsonc"), NIGHT).unwrap();
        std::fs::write(themes.join("Acme Taken.jsonc"), NIGHT.replace("Acme Night", "Acme Taken")).unwrap();
        // Readable, but not deletable or renamable while open (no FILE_SHARE_DELETE).
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(themes.join("Acme Taken.jsonc")).unwrap();
        let renamed = tidy_theme_names(&env).unwrap();
        assert_eq!(renamed.get("imported:Acme Night.jsonc").map(String::as_str), Some("imported:Night.jsonc"));
        assert!(themes.join("Acme Taken.jsonc").is_file());
        drop(held);
        let later = tidy_theme_names(&env).unwrap();
        assert_eq!(later.get("imported:Acme Taken.jsonc").map(String::as_str), Some("imported:Taken.jsonc"), "tried again on the next start");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_copies_lose_the_app_prefix_once() {
        let dir = scratch("t-tidy");
        let env = ThemeEnv::new(&dir.join("config"));
        let (themes, layers) = (env.themes_dir(), env.layers_dir());
        std::fs::create_dir_all(&layers).unwrap();
        std::fs::write(layers.join("dark.jsonc"), ACME_DARK).unwrap();
        std::fs::write(themes.join("Acme Dark.jsonc"), ACME_DARK).unwrap();
        std::fs::write(themes.join("Acme Night.jsonc"), NIGHT).unwrap();
        std::fs::write(themes.join("Acme Taken.jsonc"), NIGHT.replace("Acme Night", "Acme Taken")).unwrap();
        std::fs::write(themes.join("Taken.jsonc"), NIGHT.replace("Acme Night", "Mine")).unwrap();
        std::fs::write(themes.join("renamed by hand.jsonc"), NIGHT.replace("Acme Night", "Acme Dusk")).unwrap();

        let renamed = tidy_theme_names(&env).unwrap();
        assert_eq!(
            renamed,
            Renamed::from([("imported:Acme Dark.jsonc".into(), "imported:Dark.jsonc".into()), ("imported:Acme Night.jsonc".into(), "imported:Night.jsonc".into())])
        );
        let mut names: Vec<(String, String)> = list(&env).into_iter().filter(|t| t.source == Source::Imported).map(|t| (t.id, t.name)).collect();
        names.sort();
        assert_eq!(
            names,
            [
                ("imported:Acme Taken.jsonc".to_string(), "Acme Taken".to_string()),
                ("imported:Dark.jsonc".into(), "Dark".into()),
                ("imported:Night.jsonc".into(), "Night".into()),
                ("imported:Taken.jsonc".into(), "Mine".into()),
                ("imported:renamed by hand.jsonc".into(), "Dusk".into()),
            ]
        );
        assert!(std::fs::read_to_string(themes.join("Night.jsonc")).unwrap().contains("// a partial theme"));
        assert!(tidy_theme_names(&env).unwrap().is_empty(), "nothing left to do");

        let fresh = ThemeEnv::new(&dir.join("fresh"));
        assert!(tidy_theme_names(&fresh).unwrap().is_empty(), "no layers, no prefix");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_ids_follow_their_themes() {
        let dir = scratch("t-follow");
        let env = ThemeEnv::new(&dir.join("config"));
        std::fs::create_dir_all(env.themes_dir()).unwrap();
        std::fs::write(env.themes_dir().join("Dark.jsonc"), ACME_DARK.replace("Acme Dark", "Dark")).unwrap();
        std::fs::write(env.themes_dir().join("Night.jsonc"), NIGHT.replace("Acme Night", "Night")).unwrap();
        let renamed = Renamed::from([("imported:Acme Night.jsonc".to_string(), "imported:Night.jsonc".to_string())]);
        assert_eq!(follow_id(&env, "imported:Acme Night.jsonc", &renamed).as_deref(), Some("imported:Night.jsonc"));
        assert_eq!(follow_id(&env, "berserker-light", &renamed), None);
        assert_eq!(follow_id(&env, "imported:Night.jsonc", &renamed), None);
        assert_eq!(follow_id(&env, "other-app:dark", &renamed).as_deref(), Some("imported:Dark.jsonc"));
        assert_eq!(follow_id(&env, "other-app-custom:Night.jsonc", &renamed).as_deref(), Some("imported:Night.jsonc"));
        assert_eq!(follow_id(&env, "other-app:gone", &renamed).as_deref(), Some(DEFAULT_THEME));
        assert_eq!(follow_id(&env, "nonsense", &renamed).as_deref(), Some(DEFAULT_THEME));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_stems_and_prefixes() {
        assert_eq!(theme_stem("dark.jsonc-default"), Some("dark"));
        assert_eq!(theme_stem("celestial-dark.jsonc"), Some("celestial-dark"));
        assert_eq!(theme_stem("base.md"), None);
        let doc = |name: &str, scheme: &str| theme_file::parse_theme(&format!(r#"{{ "meta": {{ "name": "{name}", "scheme": "{scheme}" }}, "themeValues": {{}} }}"#)).unwrap();
        let docs = [doc("Acme Dark", "dark"), doc("Acme Light", "light"), doc("Dark", "dark"), doc("Midnight", "dark"), doc("Ünï Dark", "dark")];
        assert_eq!(name_prefixes(docs.iter()), ["Acme ", "Ünï "]);
        let p = name_prefixes(docs.iter());
        assert_eq!(short_name(&p, "Acme Celestial Dark"), Some("Celestial Dark"));
        assert_eq!(short_name(&p, "Acme "), None);
        assert_eq!(short_name(&p, "Other"), None);
        assert_eq!(with_name(NIGHT, "Acme Night", "Night").map(|t| theme_file::parse_theme(&t).unwrap().name).as_deref(), Some("Night"));
        assert_eq!(with_name(r#"{ "meta": { "name": "x", "scheme": "dark" }, "themeValues": {} }"#, "y", "z"), None);
    }
}
