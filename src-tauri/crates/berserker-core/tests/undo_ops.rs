mod common;

use common::TestRepo;
use berserker_core::ops::{self, CheckoutTarget, CommitOptions, FfMode, ResetMode, StashOptions};
use berserker_core::{diff, status, undo};

fn undo_last(t: &TestRepo) {
    let st = undo::state(&t.repo).unwrap();
    let id = st.undo_id.expect("something to undo");
    undo::undo(&t.repo, &id).unwrap();
}

fn redo_last(t: &TestRepo) {
    let st = undo::state(&t.repo).unwrap();
    let id = st.redo_id.expect("something to redo");
    undo::undo(&t.repo, &id).unwrap();
}

fn base(name: &str) -> TestRepo {
    let t = TestRepo::new(name);
    t.write("f.txt", "1\n");
    t.commit_all("base");
    t
}

#[test]
fn undo_commit_keeps_changes_staged_and_redo_restores() {
    let t = base("undo-commit");
    let before = t.head();
    t.write("f.txt", "2\n");
    t.git(&["add", "f.txt"]);
    let sha = ops::commit(&t.repo, &CommitOptions { message: "second\n\nbody".into(), ..Default::default() }).unwrap();
    assert_ne!(sha, before);
    undo_last(&t);
    assert_eq!(t.head(), before);
    assert_eq!(t.staged("f.txt"), "2\n", "changes come back staged");
    let st = undo::state(&t.repo).unwrap();
    assert_eq!(st.redo.as_deref(), Some("Commit \"second\""));
    redo_last(&t);
    assert_eq!(t.head(), sha);
    assert!(undo::state(&t.repo).unwrap().redo.is_none());
}

#[test]
fn undo_branch_operations() {
    let t = base("undo-branches");
    ops::create_branch(&t.repo, "feat/x", "HEAD", false).unwrap();
    assert!(t.git_ok(&["rev-parse", "--verify", "refs/heads/feat/x"]));
    undo_last(&t);
    assert!(!t.git_ok(&["rev-parse", "--verify", "refs/heads/feat/x"]));

    ops::create_branch(&t.repo, "keep", "HEAD", false).unwrap();
    ops::rename_branch(&t.repo, "keep", "kept").unwrap();
    undo_last(&t);
    assert!(t.git_ok(&["rev-parse", "--verify", "refs/heads/keep"]));
    assert!(!t.git_ok(&["rev-parse", "--verify", "refs/heads/kept"]));

    ops::delete_branch(&t.repo, "keep", true).unwrap();
    undo_last(&t);
    assert!(t.git_ok(&["rev-parse", "--verify", "refs/heads/keep"]));

    assert!(ops::create_branch(&t.repo, "bad..name", "HEAD", false).is_err());
}

#[test]
fn undo_checkout_and_ff_merge() {
    let t = base("undo-checkout");
    ops::create_branch(&t.repo, "side", "HEAD", true).unwrap();
    t.write("s.txt", "s\n");
    let side_tip = t.commit_all("side work");
    ops::checkout(&t.repo, &CheckoutTarget::Branch { name: "main".into() }).unwrap();
    let main_before = t.head();
    let out = ops::merge(&t.repo, "side", FfMode::Auto).unwrap();
    assert!(!out.conflicts);
    assert_eq!(t.head(), side_tip);
    undo_last(&t);
    assert_eq!(t.head(), main_before);
    assert!(!t.exists("s.txt"));
    undo_last(&t); // the checkout of main
    assert_eq!(t.git(&["symbolic-ref", "--short", "HEAD"]).trim(), "side");
}

#[test]
fn undo_hard_reset_restores_work() {
    let t = base("undo-reset");
    t.write("f.txt", "2\n");
    let second = t.commit_all("second");
    t.write("f.txt", "dirty\n");
    t.write("new.txt", "staged new\n");
    t.git(&["add", "new.txt"]);
    ops::reset(&t.repo, "HEAD~1", ResetMode::Hard).unwrap();
    assert_eq!(t.read("f.txt"), "1\n");
    assert!(!t.exists("new.txt"));
    undo_last(&t);
    assert_eq!(t.head(), second);
    assert_eq!(t.read("f.txt"), "dirty\n");
    assert_eq!(t.read("new.txt"), "staged new\n");
    assert_eq!(t.staged("new.txt"), "staged new\n");
}

#[test]
fn undo_discard_of_files_and_untracked() {
    let t = base("undo-discard");
    t.write("f.txt", "changed\n");
    t.write("[u] untracked.txt", "precious\n");
    ops::discard(&t.repo, &["f.txt".into()], &["[u] untracked.txt".into()]).unwrap();
    assert_eq!(t.read("f.txt"), "1\n");
    assert!(!t.exists("[u] untracked.txt"));
    undo_last(&t);
    assert_eq!(t.read("f.txt"), "changed\n");
    assert_eq!(t.read("[u] untracked.txt"), "precious\n");
    assert!(status::status(&t.repo).unwrap().untracked.iter().any(|f| f.path == "[u] untracked.txt"), "still untracked");
}

#[test]
fn undo_hard_reset_brings_back_an_untracked_file_it_overwrote() {
    let t = base("undo-reset-untracked");
    t.write("config.local", "committed\n");
    let older = t.commit_all("track config.local");
    t.git(&["rm", "-q", "config.local"]);
    let newer = t.commit_all("stop tracking it");
    t.write("config.local", "mine\n");
    ops::reset(&t.repo, &older, ResetMode::Hard).unwrap();
    assert_eq!(t.read("config.local"), "committed\n");
    undo_last(&t);
    assert_eq!(t.head(), newer);
    assert_eq!(t.read("config.local"), "mine\n");
    assert!(status::status(&t.repo).unwrap().untracked.iter().any(|f| f.path == "config.local"), "untracked again");
}

#[test]
fn undo_mixed_reset_of_a_commit_that_added_a_file() {
    let t = base("undo-reset-mixed");
    t.write("added.txt", "new file\n");
    let added = t.commit_all("add F");
    ops::reset(&t.repo, "HEAD~1", ResetMode::Mixed).unwrap();
    assert!(status::status(&t.repo).unwrap().untracked.iter().any(|f| f.path == "added.txt"));
    undo_last(&t);
    assert_eq!(t.head(), added);
    assert_eq!(t.staged("added.txt"), "new file\n");
    assert_eq!(t.read("added.txt"), "new file\n");
    assert!(t.git(&["status", "--porcelain"]).trim().is_empty());
}

#[test]
fn discard_never_deletes_a_nested_repository() {
    let t = base("discard-nested");
    let nested = TestRepo::new("discard-nested-inner");
    nested.write("tool.txt", "history\n");
    nested.commit_all("inner work");
    let tools = t.path("tools");
    std::fs::rename(nested.dir_path(), &tools).unwrap();
    t.write("junk.txt", "junk\n");
    let entry = status::status(&t.repo).unwrap().untracked.into_iter().map(|f| f.path).find(|p| p.starts_with("tools")).unwrap();

    let err = ops::discard(&t.repo, &[], &[entry.clone()]).unwrap_err();
    assert!(err.to_string().contains("tools"), "{err}");
    assert!(tools.join(".git").exists());
    assert!(undo::state(&t.repo).unwrap().undo_id.is_none(), "nothing to undo after a refused discard");

    let kept = ops::discard_all(&t.repo).unwrap();
    assert_eq!(kept, vec!["tools".to_string()]);
    assert!(tools.join(".git").exists() && tools.join("tool.txt").exists());
    assert!(!t.exists("junk.txt"));
    undo_last(&t);
    assert_eq!(t.read("junk.txt"), "junk\n");
    assert!(tools.join(".git").exists());
}

#[test]
fn undo_discard_lines() {
    let t = base("undo-lines");
    t.write("f.txt", "1\n2\n3\n");
    let d = diff::wip_file_diff(&t.repo, "f.txt", None, false, false, 3).unwrap().unwrap();
    let idx = d.hunks[0].lines.iter().position(|l| l.kind == '+' && l.text == "3").unwrap();
    ops::discard_lines(&t.repo, "f.txt", &d.hunks[0].id, Some(&[idx]), 3).unwrap();
    assert_eq!(t.read("f.txt"), "1\n2\n");
    undo_last(&t);
    assert_eq!(t.read("f.txt"), "1\n2\n3\n");
}

#[test]
fn undo_refuses_when_files_changed_again() {
    let t = base("undo-drift");
    t.write("f.txt", "changed\n");
    ops::discard(&t.repo, &["f.txt".into()], &[]).unwrap();
    t.write("f.txt", "edited after discard\n");
    let st = undo::state(&t.repo).unwrap();
    let err = undo::undo(&t.repo, &st.undo_id.unwrap()).unwrap_err();
    assert!(err.to_string().contains("changed after"), "{err}");
    assert_eq!(t.read("f.txt"), "edited after discard\n");
}

#[test]
fn undo_stash_drop_and_push() {
    let t = base("undo-stash");
    t.write("f.txt", "wip\n");
    ops::stash_push(&t.repo, &StashOptions { message: "my wip".into(), ..Default::default() }).unwrap();
    assert_eq!(t.read("f.txt"), "1\n");
    ops::stash_drop(&t.repo, "stash@{0}").unwrap();
    assert!(t.git(&["stash", "list"]).trim().is_empty());
    undo_last(&t);
    assert!(t.git(&["stash", "list"]).contains("my wip"));
    undo_last(&t); // the stash push itself
    assert_eq!(t.read("f.txt"), "wip\n");
    assert!(t.git(&["stash", "list"]).trim().is_empty());
}

#[test]
fn merge_conflict_reports_conflicts() {
    let t = base("conflict");
    ops::create_branch(&t.repo, "other", "HEAD", true).unwrap();
    t.write("f.txt", "theirs\n");
    t.commit_all("theirs");
    ops::checkout(&t.repo, &CheckoutTarget::Branch { name: "main".into() }).unwrap();
    t.write("f.txt", "ours\n");
    t.commit_all("ours");
    let out = ops::merge(&t.repo, "other", FfMode::Auto).unwrap();
    assert!(out.conflicts);
    let st = status::status(&t.repo).unwrap();
    assert_eq!(st.conflicted[0].path, "f.txt");
    assert!(matches!(t.repo.state(), berserker_core::repo::RepoState::Merging { .. }));
    ops::sequencer(&t.repo, ops::Sequencer::Merge, ops::SequencerAction::Abort).unwrap();
    assert_eq!(t.read("f.txt"), "ours\n");
}

#[test]
fn snapshots_are_pinned_against_gc() {
    let t = base("pinned");
    t.write("f.txt", "precious\n");
    ops::discard(&t.repo, &["f.txt".into()], &[]).unwrap();
    t.git(&["gc", "--prune=now", "--quiet"]);
    undo_last(&t);
    assert_eq!(t.read("f.txt"), "precious\n");
}
