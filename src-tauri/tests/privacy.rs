//! Fails the build when GitBerserker gains a way to reach the network that nobody signed off on.
//!
//! Allowed: git itself (fetch, pull, push, clone, LFS, started by the user), the hosting integrations
//! (`integrations.rs`, only on user actions), the update check against GitBerserker's GitHub releases
//! (`updater.rs`, which the user turns on or off), the coding agent the user chose when they press an
//! agent button (their own CLI, or Ollama at the address in the settings, this computer by default), and
//! the web browser for links they click. Everything else is a test failure here.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("repository root").to_path_buf()
}

fn walk(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if !["node_modules", "target", "dist", ".git", "gen", "icons"].contains(&name.as_str()) {
                walk(&p, exts, out);
            }
        } else if exts.iter().any(|x| name.ends_with(x)) {
            out.push(p);
        }
    }
}

fn files(dir: &str, exts: &[&str]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk(&root().join(dir), exts, &mut out);
    assert!(!out.is_empty(), "no {exts:?} files under {dir}");
    out
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The code that ships: a Rust file without its `#[cfg(test)]` module.
fn shipped(text: &str) -> &str {
    text.split("#[cfg(test)]").next().unwrap_or(text)
}

fn rel(p: &Path) -> String {
    p.strip_prefix(root()).unwrap_or(p).to_string_lossy().replace('\\', "/")
}

/// Dependency names of the `[dependencies]` and `[build-dependencies]` tables of a Cargo.toml.
fn cargo_deps(path: &str) -> Vec<String> {
    let text = read(&root().join(path));
    let mut deps = Vec::new();
    let mut inside = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.ends_with("dependencies]");
            continue;
        }
        if inside {
            if let Some((name, _)) = line.split_once('=') {
                let name = name.trim();
                if !name.is_empty() && !name.starts_with('#') {
                    deps.push(name.to_string());
                }
            }
        }
    }
    deps
}

const FORBIDDEN_CRATES: &[&str] = &[
    "reqwest", "hyper", "isahc", "curl", "surf", "attohttpc", "tungstenite", "tokio-tungstenite", "websocket", "sentry", "opentelemetry", "posthog", "segment", "mixpanel", "aptabase",
    "tauri-plugin-http", "tauri-plugin-updater", "tauri-plugin-websocket", "tauri-plugin-upload", "tauri-plugin-analytics", "tauri-plugin-aptabase",
];

#[test]
fn only_known_crates_can_reach_the_network() {
    for manifest in ["src-tauri/Cargo.toml", "src-tauri/crates/berserker-core/Cargo.toml"] {
        for dep in cargo_deps(manifest) {
            assert!(!FORBIDDEN_CRATES.iter().any(|f| dep == *f || dep.starts_with(&format!("{f}-"))), "{manifest} depends on {dep}, which can reach the network or report usage");
        }
    }
    let core = cargo_deps("src-tauri/crates/berserker-core/Cargo.toml");
    assert!(!core.iter().any(|d| d == "ureq" || d == "keyring"), "the engine must not talk to services: {core:?}");
}

#[test]
fn http_requests_come_only_from_the_integrations_and_the_updater() {
    let mut rust = files("src-tauri/src", &[".rs"]);
    rust.extend(files("src-tauri/crates/berserker-core/src", &[".rs"]));
    for f in rust {
        let name = rel(&f);
        let text = read(&f);
        let code = shipped(&text);
        if code.contains("ureq") {
            assert!(
                ["src-tauri/src/integrations.rs", "src-tauri/src/updater.rs", "src-tauri/src/agent.rs"].iter().any(|ok| name.ends_with(ok)),
                "{name} uses the HTTP client; requests belong in integrations.rs (services), updater.rs (updates) or agent.rs (Ollama)"
            );
        }
        for word in ["std::net", "TcpStream", "TcpListener", "UdpSocket", "Invoke-WebRequest", "bitsadmin", "\"curl\"", "\"wget\""] {
            assert!(!code.contains(word), "{name} contains {word}");
        }
        if name.ends_with("src-tauri/src/agent.rs") {
            assert_ollama_stays_local(code);
            continue;
        }
        if code.contains("http://") || code.contains("https://") {
            assert!(
                ["src-tauri/src/integrations.rs", "src-tauri/crates/berserker-core/src/hosting.rs"].iter().any(|ok| name.ends_with(ok)),
                "{name} has a web address; only the hosting code may build them"
            );
        }
    }
}

/// The agent code talks HTTP only to Ollama: its one built-in address is this computer, its requests go
/// through one client that follows no redirects and no proxy, and only to the base address it is given.
fn assert_ollama_stays_local(code: &str) {
    let addresses: Vec<&str> = code.match_indices("http://").chain(code.match_indices("https://")).map(|(i, _)| code[i..].split('"').next().unwrap_or("")).collect();
    assert_eq!(addresses, ["http://127.0.0.1:11434"], "agent.rs may only name Ollama on this computer");
    assert_eq!(code.matches("ureq::Agent::config_builder()").count(), 1, "agent.rs builds one HTTP client");
    assert!(code.contains(".max_redirects(0).proxy(None)"), "the Ollama client follows no redirects and uses no proxy");
    for call in code.match_indices(".get(&format!(\"").chain(code.match_indices(".post(&")).map(|(i, _)| code[i..].chars().take(30).collect::<String>()) {
        assert!(call.contains("{base}") || call.contains("&url"), "an agent request not built from the Ollama address: {call}");
    }
}

/// `fetch(` as a call of its own, not `api.fetch(` (our git fetch).
fn calls_browser_fetch(code: &str) -> bool {
    code.match_indices("fetch(").any(|(i, _)| {
        let before = code[..i].chars().next_back();
        !matches!(before, Some(c) if c == '.' || c == '_' || c.is_alphanumeric())
    }) || code.contains("window.fetch") || code.contains("globalThis.fetch") || code.contains("self.fetch")
}

#[test]
fn the_interface_makes_no_requests_of_its_own() {
    let allowed_urls = [
        // Token pages the user opens in the browser.
        "src/components/preferences/integrations-panel.tsx",
        // Placeholders that show what a remote address looks like.
        "src/components/dialogs/clone-dialog.tsx",
        "src/components/dialogs/remotes-dialog.tsx",
        "src/components/dialogs/repo-tools-dialogs.tsx",
    ];
    for f in files("src", &[".ts", ".tsx"]) {
        let name = rel(&f);
        let code = read(&f);
        assert!(!calls_browser_fetch(&code), "{name} calls fetch(); the interface asks the backend instead");
        for word in ["XMLHttpRequest", "new WebSocket", "EventSource", "sendBeacon", "navigator.serviceWorker", "importScripts"] {
            assert!(!code.contains(word), "{name} contains {word}");
        }
        if code.contains("http://") || code.contains("https://") {
            assert!(allowed_urls.contains(&name.as_str()), "{name} has a web address; add it to the allow-list here only if the user opens it themselves");
        }
    }
    let html = read(&root().join("index.html"));
    assert!(!html.contains("http://") && !html.contains("https://"), "index.html loads something from the web");
}

#[test]
fn no_trackers_or_network_plugins_in_the_interface() {
    let pkg: serde_json::Value = serde_json::from_str(&read(&root().join("package.json"))).expect("package.json");
    let names: Vec<String> = ["dependencies", "devDependencies"].iter().filter_map(|k| pkg.get(*k)?.as_object()).flat_map(|o| o.keys().cloned()).collect();
    let forbidden = [
        "sentry", "posthog", "mixpanel", "segment", "amplitude", "analytics", "gtag", "datadog", "bugsnag", "logrocket", "hotjar", "axios", "node-fetch", "socket.io", "@tauri-apps/plugin-http",
        "@tauri-apps/plugin-updater", "@tauri-apps/plugin-websocket", "@tauri-apps/plugin-upload",
    ];
    for n in &names {
        assert!(!forbidden.iter().any(|f| n.contains(f)), "package.json depends on {n}");
    }
}

#[test]
fn the_window_can_only_talk_to_the_app() {
    let conf: serde_json::Value = serde_json::from_str(&read(&root().join("src-tauri/tauri.conf.json"))).expect("tauri.conf.json");
    let csp = &conf["app"]["security"]["csp"];
    assert_eq!(csp["connect-src"], "ipc: http://ipc.localhost", "the page may only reach the app itself");
    assert_eq!(csp["default-src"], "'self'");
    assert!(conf.pointer("/plugins/updater").is_none(), "no updater");
    assert_ne!(conf.pointer("/bundle/createUpdaterArtifacts"), Some(&serde_json::Value::Bool(true)), "no updater artifacts");
}
