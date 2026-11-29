mod common;

use berserker_core::submodule::{self, SubmoduleState, UpdateOptions};
use berserker_core::{undo, CancelToken};
use common::TestRepo;

/// Git refuses local-path submodule clones unless the file transport is allowed; tests opt in for their
/// own processes only, the app never does.
fn allow_file_transport() {
    std::env::set_var("GIT_CONFIG_COUNT", "1");
    std::env::set_var("GIT_CONFIG_KEY_0", "protocol.file.allow");
    std::env::set_var("GIT_CONFIG_VALUE_0", "always");
}

fn library(name: &str) -> TestRepo {
    let lib = TestRepo::new(name);
    lib.write("lib.lua", "return 1\n");
    lib.commit_all("lib 1");
    lib
}

fn url(t: &TestRepo) -> String {
    t.dir_path().to_string_lossy().replace('\\', "/")
}

fn with_submodule(name: &str) -> (TestRepo, TestRepo) {
    allow_file_transport();
    let lib = library(&format!("{name}-lib"));
    let t = TestRepo::new(name);
    t.write("README.md", "super\n");
    t.commit_all("init");
    let mut lines = Vec::new();
    submodule::add(&t.repo, &url(&lib), "vendor/my lib", None, &CancelToken::new(), &mut |p| lines.push(p.text)).unwrap();
    t.commit_all("add submodule");
    (t, lib)
}

#[test]
fn add_lists_the_submodule_as_current() {
    let (t, lib) = with_submodule("sm-add");
    let list = submodule::list(&t.repo).unwrap();
    assert_eq!(list.len(), 1);
    let s = &list[0];
    assert_eq!((s.name.as_str(), s.path.as_str(), s.state), ("vendor/my lib", "vendor/my lib", SubmoduleState::Current));
    assert_eq!(s.url.as_deref(), Some(url(&lib).as_str()));
    assert_eq!(s.recorded.as_deref(), Some(lib.head().as_str()));
    assert_eq!(s.checked_out, s.recorded);
    assert!(!s.dirty);
    assert!(t.exists("vendor/my lib/lib.lua"));

    assert!(submodule::add(&t.repo, "", "x", None, &CancelToken::new(), &mut |_| {}).is_err());
    assert!(submodule::add(&t.repo, &url(&lib), "../outside", None, &CancelToken::new(), &mut |_| {}).is_err());
    assert!(submodule::add(&t.repo, "--upload-pack=evil", "x", None, &CancelToken::new(), &mut |_| {}).is_err());
}

#[test]
fn moved_dirty_deinit_and_update() {
    let (t, lib) = with_submodule("sm-states");
    let first = lib.head();
    lib.write("lib.lua", "return 2\n");
    let second = lib.commit_all("lib 2");

    let inner = t.path("vendor/my lib");
    let g = common::git();
    g.command(&inner).args(["fetch", "-q", "origin"]).run().unwrap();
    g.command(&inner).args(["checkout", "-q", &second]).run().unwrap();
    let s = &submodule::list(&t.repo).unwrap()[0];
    assert_eq!(s.state, SubmoduleState::Moved);
    assert_eq!((s.recorded.as_deref(), s.checked_out.as_deref()), (Some(first.as_str()), Some(second.as_str())));

    t.write("vendor/my lib/lib.lua", "local edit\n");
    assert!(submodule::list(&t.repo).unwrap()[0].dirty);
    assert!(submodule::deinit(&t.repo, &["vendor/my lib".into()], false).is_err(), "local changes block a plain deinit");
    submodule::deinit(&t.repo, &["vendor/my lib".into()], true).unwrap();
    let s = &submodule::list(&t.repo).unwrap()[0];
    assert_eq!(s.state, SubmoduleState::Uninitialized);
    assert!(!t.exists("vendor/my lib/lib.lua"));

    submodule::update(&t.repo, &[], &UpdateOptions::default(), &CancelToken::new(), &mut |_| {}).unwrap();
    let s = &submodule::list(&t.repo).unwrap()[0];
    assert_eq!(s.state, SubmoduleState::Current);
    assert_eq!(s.checked_out.as_deref(), Some(first.as_str()), "update goes back to the recorded commit");
    assert_eq!(t.read("vendor/my lib/lib.lua").trim_end(), "return 1", "the clone uses the global autocrlf, so line endings vary");

    submodule::update(&t.repo, &["vendor/my lib".into()], &UpdateOptions { remote: true, ..Default::default() }, &CancelToken::new(), &mut |_| {}).unwrap();
    assert_eq!(submodule::list(&t.repo).unwrap()[0].checked_out.as_deref(), Some(second.as_str()), "--remote follows the branch");
}

#[test]
fn url_and_branch_edits_are_undoable() {
    let (t, lib) = with_submodule("sm-url");
    let before = t.read(".gitmodules");
    let other = library("sm-url-other");
    submodule::set_url(&t.repo, "vendor/my lib", &url(&other)).unwrap();
    assert!(t.read(".gitmodules").contains(&url(&other)));
    assert_eq!(t.git(&["config", "--get", "submodule.vendor/my lib.url"]).trim(), url(&other), "set-url syncs the local config");

    submodule::set_branch(&t.repo, "vendor/my lib", Some("main")).unwrap();
    assert_eq!(submodule::list(&t.repo).unwrap()[0].branch.as_deref(), Some("main"));
    submodule::set_branch(&t.repo, "vendor/my lib", None).unwrap();
    assert_eq!(submodule::list(&t.repo).unwrap()[0].branch, None);

    for _ in 0..3 {
        let id = undo::state(&t.repo).unwrap().undo_id.expect("something to undo");
        undo::undo(&t.repo, &id).unwrap();
    }
    assert_eq!(t.read(".gitmodules"), before);
    submodule::sync(&t.repo, &[], true).unwrap();
    assert_eq!(t.git(&["config", "--get", "submodule.vendor/my lib.url"]).trim(), url(&lib), "sync copies the restored URL back");
    assert!(submodule::set_url(&t.repo, "vendor/my lib", " ").is_err());
}

#[test]
fn init_only_registers() {
    allow_file_transport();
    let (t, _lib) = with_submodule("sm-init-src");
    let clone = TestRepo::new("sm-init");
    let g = common::git();
    g.command(clone.dir_path()).args(["pull", "-q", &url(&t), "main"]).run().unwrap();
    let s = &submodule::list(&clone.repo).unwrap()[0];
    assert_eq!(s.state, SubmoduleState::Uninitialized);
    assert!(s.recorded.is_some() && s.checked_out.is_none());
    submodule::init(&clone.repo, &[]).unwrap();
    assert!(clone.git_ok(&["config", "--get", "submodule.vendor/my lib.url"]));
    assert!(!clone.exists("vendor/my lib/lib.lua"), "init does not clone");
}
