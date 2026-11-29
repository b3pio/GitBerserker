mod common;

use berserker_core::lfs::{self, FetchOptions, PruneOptions, TrackOptions};
use berserker_core::{undo, CancelToken};
use common::TestRepo;

/// None (and a note) when `git lfs` is not installed, so the suite still passes on such machines.
fn lfs_repo(name: &str) -> Option<TestRepo> {
    let t = TestRepo::new(name);
    if !lfs::info(&t.repo).unwrap().installed {
        eprintln!("skipping {name}: git lfs is not installed");
        return None;
    }
    Some(t)
}

fn undo_last(t: &TestRepo) {
    let id = undo::state(&t.repo).unwrap().undo_id.expect("something to undo");
    undo::undo(&t.repo, &id).unwrap();
}

fn tracked(t: &TestRepo) -> Vec<String> {
    let mut v: Vec<String> = lfs::patterns(&t.repo).unwrap().into_iter().filter(|p| !p.excluded).map(|p| p.pattern).collect();
    v.sort();
    v
}

fn lfs_commit(t: &TestRepo) -> String {
    lfs::install(&t.repo).unwrap();
    lfs::track(&t.repo, &["*.bin".into()], &TrackOptions::default()).unwrap();
    t.write("big.bin", &"x".repeat(100));
    t.commit_all("add big.bin")
}

#[test]
fn install_sets_up_the_hooks_for_this_repository() {
    let Some(t) = lfs_repo("lfs-install") else { return };
    let before = lfs::info(&t.repo).unwrap();
    assert!(before.installed && !before.hooks);
    assert!(before.version.as_deref().unwrap().starts_with(|c: char| c.is_ascii_digit()), "{:?}", before.version);
    lfs::install(&t.repo).unwrap();
    let after = lfs::info(&t.repo).unwrap();
    assert!(after.hooks && after.filter);
    assert!(t.git_ok(&["config", "--local", "--get", "filter.lfs.clean"]));
}

#[test]
fn tracking_patterns_round_trip_and_undo() {
    let Some(t) = lfs_repo("lfs-patterns") else { return };
    lfs::install(&t.repo).unwrap();
    assert!(tracked(&t).is_empty());
    lfs::track(&t.repo, &["*.bin".into(), "assets/*.png".into()], &TrackOptions::default()).unwrap();
    lfs::track(&t.repo, &["*.psd".into()], &TrackOptions { lockable: true, ..Default::default() }).unwrap();
    lfs::track(&t.repo, &["my [1].dat".into()], &TrackOptions { literal: true, ..Default::default() }).unwrap();
    assert_eq!(tracked(&t), vec!["*.bin", "*.psd", "assets/*.png", "my[[:space:]]\\[1\\].dat"]);
    let attrs = t.read(".gitattributes");
    assert!(attrs.contains("*.psd filter=lfs diff=lfs merge=lfs -text lockable"), "{attrs}");
    let psd = lfs::patterns(&t.repo).unwrap().into_iter().find(|p| p.pattern == "*.psd").unwrap();
    assert!(psd.lockable && psd.source == ".gitattributes");

    lfs::untrack(&t.repo, "*.bin", ".gitattributes").unwrap();
    assert!(!tracked(&t).contains(&"*.bin".to_string()));
    let before_weird = t.read(".gitattributes");
    lfs::untrack(&t.repo, "my[[:space:]]\\[1\\].dat", ".gitattributes").unwrap();
    assert!(!t.read(".gitattributes").contains("my[[:space:]]"), "git lfs cannot untrack this form, the file is edited");
    assert_eq!(tracked(&t), vec!["*.psd", "assets/*.png"]);

    undo_last(&t);
    assert_eq!(t.read(".gitattributes"), before_weird);
    assert!(lfs::untrack(&t.repo, "nothing", ".gitattributes").is_err());
    assert!(lfs::track(&t.repo, &["  ".into()], &TrackOptions::default()).is_err());
}

#[test]
fn nested_attribute_files_are_listed_and_edited_in_place() {
    let Some(t) = lfs_repo("lfs-nested") else { return };
    lfs::install(&t.repo).unwrap();
    t.write("sub/.gitattributes", "*.zip filter=lfs diff=lfs merge=lfs -text\n*.txt text\n");
    let p = lfs::patterns(&t.repo).unwrap();
    assert_eq!((p[0].pattern.as_str(), p[0].source.as_str()), ("sub/*.zip", "sub/.gitattributes"));
    lfs::untrack(&t.repo, "sub/*.zip", "sub/.gitattributes").unwrap();
    assert_eq!(t.read("sub/.gitattributes"), "*.txt text\n");
    assert!(lfs::patterns(&t.repo).unwrap().is_empty());
}

#[test]
fn untrack_keeps_other_attributes_of_the_same_pattern() {
    let Some(t) = lfs_repo("lfs-untrack-other") else { return };
    lfs::install(&t.repo).unwrap();
    t.write(".gitattributes", "*.psd filter=lfs diff=lfs merge=lfs -text\n*.psd linguist-generated\n");
    lfs::untrack(&t.repo, "*.psd", ".gitattributes").unwrap();
    assert_eq!(t.read(".gitattributes"), "*.psd linguist-generated\n");
    assert!(lfs::untrack(&t.repo, "*.psd", ".gitattributes").is_err(), "no LFS line left for the pattern");
}

#[test]
fn files_report_whether_the_content_is_here() {
    let Some(t) = lfs_repo("lfs-files") else { return };
    assert!(lfs::files(&t.repo).unwrap().is_empty(), "no commits yet");
    lfs_commit(&t);
    let f = lfs::files(&t.repo).unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!((f[0].path.as_str(), f[0].size, f[0].downloaded, f[0].checked_out), ("big.bin", 100, true, true));
    assert_eq!(f[0].oid.len(), 64);

    let pointer = t.git(&["show", "HEAD:big.bin"]);
    assert!(pointer.starts_with("version https://git-lfs.github.com/spec/v1"));
    t.write("big.bin", &pointer);
    let f = lfs::files(&t.repo).unwrap();
    assert!(f[0].downloaded && !f[0].checked_out, "pointer in the working tree, content in the store");

    let oid = &f[0].oid;
    std::fs::remove_file(t.path(&format!(".git/lfs/objects/{}/{}/{oid}", &oid[0..2], &oid[2..4]))).unwrap();
    let f = lfs::files(&t.repo).unwrap();
    assert!(!f[0].downloaded && !f[0].checked_out);
}

#[test]
fn transfer_commands_report_what_git_lfs_says() {
    let Some(t) = lfs_repo("lfs-transfers") else { return };
    lfs_commit(&t);
    let cancel = CancelToken::new();
    let mut lines = Vec::new();
    let fetched = lfs::fetch(&t.repo, &FetchOptions::default(), &cancel, &mut |p| lines.push(p.text)).unwrap();
    assert!(fetched.contains("Fetching reference"), "{fetched:?} after {lines:?}");
    lfs::fetch(&t.repo, &FetchOptions { all: true, ..Default::default() }, &cancel, &mut |_| {}).unwrap();
    lfs::pull(&t.repo, &cancel, &mut |_| {}).unwrap();

    let pruned = lfs::prune(&t.repo, &PruneOptions { dry_run: true, ..Default::default() }, &cancel, &mut |_| {}).unwrap();
    // git-lfs 3.8 dropped the "prune:" prefix.
    assert!(pruned.starts_with("prune:") || pruned.contains("local object"), "{pruned}");
    lfs::prune(&t.repo, &PruneOptions::default(), &cancel, &mut |_| {}).unwrap();

    let pointer = t.git(&["show", "HEAD:big.bin"]);
    t.write("big.bin", &pointer);
    lfs::checkout(&t.repo, &cancel, &mut |_| {}).unwrap();
    assert_eq!(t.read("big.bin"), "x".repeat(100), "the pointer was replaced from the local store");
}

#[test]
fn lock_commands_surface_the_servers_error() {
    let Some(t) = lfs_repo("lfs-locks") else { return };
    lfs_commit(&t);
    assert!(lfs::locks(&t.repo).unwrap().is_empty(), "git lfs lists no locks when there is no lock server");
    let err = lfs::lock(&t.repo, "big.bin").unwrap_err();
    assert!(err.stderr().map_or(false, |s| !s.trim().is_empty()), "the message from git lfs reaches the caller: {err}");
    assert!(lfs::unlock(&t.repo, Some("big.bin"), None, false).is_err());
    assert!(lfs::unlock(&t.repo, None, Some("12"), true).is_err());
    assert!(lfs::lock(&t.repo, " ").unwrap_err().to_string().contains("file to lock"));
    assert!(lfs::unlock(&t.repo, None, None, false).unwrap_err().to_string().contains("give the lock"));
}
