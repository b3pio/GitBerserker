mod common;

use berserker_core::config::{self, ConfigScope};
use berserker_core::git::{set_op_sink, Overrides};
use berserker_core::Git;
use common::TestRepo;
use std::path::Path;
use std::sync::{Arc, Mutex};

static LOGGED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A Git whose global and system config are a throwaway file, so writes at global scope never reach
/// the real `~/.gitconfig`.
fn isolated(global: &Path) -> Arc<Git> {
    let git = Git::locate(None).expect("git on PATH");
    git.set_overrides(Overrides {
        config: Vec::new(),
        env: vec![("GIT_CONFIG_GLOBAL".into(), global.display().to_string()), ("GIT_CONFIG_NOSYSTEM".into(), "1".into())],
    });
    Arc::new(git)
}

fn pairs(entries: &[berserker_core::config::ConfigEntry]) -> Vec<(&str, &str)> {
    entries.iter().map(|e| (e.scope.as_str(), e.value.as_str())).collect()
}

#[test]
fn values_come_back_with_the_scope_that_set_them_and_writes_go_where_asked() {
    let t = TestRepo::new("cfg-scopes");
    let global = t.dir.with_extension("global.cfg");
    let git = isolated(&global);
    let cwd = t.dir_path();

    config::set(&git, cwd, ConfigScope::Global, "gbtest.Name", "from global").unwrap();
    config::set(&git, cwd, ConfigScope::Local, "gbtest.Name", "from local [x] with spaces").unwrap();

    let key = "GbTest.name".to_string();
    let got = config::get(&git, cwd, std::slice::from_ref(&key)).unwrap();
    let entries = &got[&key];
    assert_eq!(pairs(entries), vec![("global", "from global"), ("local", "from local [x] with spaces")]);
    assert!(entries[0].origin.ends_with(global.file_name().unwrap().to_str().unwrap()), "global origin was {}", entries[0].origin);
    assert!(entries[1].origin.ends_with("config") && entries[1].origin.contains(".git"), "local origin was {}", entries[1].origin);
    assert!(std::fs::read_to_string(&global).unwrap().contains("from global"));
    assert!(!t.read(".git/config").contains("from global"));

    config::unset(&git, cwd, ConfigScope::Local, "gbtest.name").unwrap();
    config::unset(&git, cwd, ConfigScope::Local, "gbtest.name").expect("removing what is not there is fine");
    let after = config::get(&git, cwd, std::slice::from_ref(&key)).unwrap();
    assert_eq!(pairs(&after[&key]), vec![("global", "from global")]);

    assert!(config::set(&git, cwd, ConfigScope::Local, "-c.evil", "x").is_err());
    let _ = std::fs::remove_file(global);
}

#[test]
fn a_repeated_value_is_replaced_not_appended() {
    let t = TestRepo::new("cfg-replace");
    let global = t.dir.with_extension("global.cfg");
    let git = isolated(&global);
    t.git(&["config", "--add", "gbtest.multi", "one"]);
    t.git(&["config", "--add", "gbtest.multi", "two"]);
    config::set(&git, t.dir_path(), ConfigScope::Local, "gbtest.multi", "only").unwrap();
    let key = "gbtest.multi".to_string();
    let got = config::get(&git, t.dir_path(), std::slice::from_ref(&key)).unwrap();
    assert_eq!(pairs(&got[&key]), vec![("local", "only")]);
    let _ = std::fs::remove_file(global);
}

#[test]
fn listing_ignores_the_fixed_output_keys_but_shows_what_the_settings_added() {
    let t = TestRepo::new("cfg-list");
    let global = t.dir.with_extension("global.cfg");
    let git = isolated(&global);
    git.set_overrides(Overrides { config: vec![("gbtest.fromsettings".into(), "yes".into())], env: git.overrides().env });
    let all = config::list(&git, t.dir_path()).unwrap();
    assert!(!all.iter().any(|e| e.key == "core.quotepath"), "the fixed -c keys must not look like user config");
    let injected = all.iter().find(|e| e.key == "gbtest.fromsettings").expect("settings override is part of what git sees");
    assert_eq!((injected.scope.as_str(), injected.origin.as_str()), ("command", ""));
    let _ = std::fs::remove_file(global);
}

#[test]
fn settings_overrides_reach_git_and_per_command_config_beats_them() {
    let t = TestRepo::new("overrides");
    let git = Git::locate(None).expect("git on PATH");
    git.set_overrides(Overrides {
        config: vec![("gbtest.key".into(), "from settings".into()), ("color.ui".into(), "always".into())],
        env: vec![("GIT_AUTHOR_NAME".into(), "Env Author".into()), ("GIT_AUTHOR_EMAIL".into(), "env@example.com".into())],
    });
    let dir = t.dir_path();
    let one = |cmd: berserker_core::git::Cmd| cmd.run().unwrap().line();

    assert_eq!(one(git.command(dir).args(["config", "--get", "gbtest.key"])), "from settings");
    assert_eq!(one(git.command(dir).config("gbtest.key", "from command").args(["config", "--get", "gbtest.key"])), "from command");
    assert!(one(git.command(dir).args(["var", "GIT_AUTHOR_IDENT"])).starts_with("Env Author <env@example.com>"));

    assert_eq!(one(git.command(dir).args(["config", "--get", "color.ui"])), "false", "output-shape keys stay fixed");
    assert_eq!(one(git.command(dir).plain().args(["config", "--get", "color.ui"])), "always");

    git.set_overrides(Overrides::default());
    let out = git.command(dir).args(["config", "--get", "gbtest.key"]).ok_codes(&[0, 1]).run().unwrap();
    assert_eq!(out.code, 1, "clearing the overrides takes effect for the next command");
}

#[test]
fn the_command_log_shows_per_command_config_only() {
    set_op_sink(|rec| LOGGED.lock().unwrap().push(rec.args));
    let t = TestRepo::new("log-config");
    let git = Git::locate(None).expect("git on PATH");
    git.set_overrides(Overrides { config: vec![("gbtest.hidden".into(), "1".into())], env: Vec::new() });
    git.command(t.dir_path()).config("gbtest.shown", "1").args(["config", "--get", "gbtest.shown"]).run().unwrap();
    let lines = LOGGED.lock().unwrap().clone();
    let line = lines.iter().find(|l| l.contains("gbtest.shown")).expect("the command was logged");
    assert!(line.starts_with("-c gbtest.shown=1 config --get"), "{line}");
    assert!(!lines.iter().any(|l| l.contains("gbtest.hidden")));
}
