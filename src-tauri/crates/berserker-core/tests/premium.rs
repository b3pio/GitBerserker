mod common;

use common::TestRepo;
use berserker_core::compose::{self, ComposePlan, PlanCommit};
use berserker_core::conflict::{self, Chunk, WholeFileChoice};
use berserker_core::ops::{self, CheckoutTarget, FfMode};
use berserker_core::rebase_i::{self, Action, Step};
use berserker_core::{history, patch, predict, status, undo, worktree};

fn undo_last(t: &TestRepo) {
    let id = undo::state(&t.repo).unwrap().undo_id.expect("undo available");
    undo::undo(&t.repo, &id).unwrap();
}

fn conflicted_repo(name: &str) -> TestRepo {
    let t = TestRepo::new(name);
    t.write("f.txt", "1\n2\n3\n4\n5\n6\n7\n8\n9\n");
    t.commit_all("base");
    ops::create_branch(&t.repo, "theirs", "HEAD", true).unwrap();
    t.write("f.txt", "1\nT2\n3\n4\n5\n6\n7\nT8\n9\n");
    t.commit_all("their change");
    ops::checkout(&t.repo, &CheckoutTarget::Branch { name: "main".into() }).unwrap();
    t.write("f.txt", "1\nO2\n3\n4\n5\n6\n7\n8\n9\n");
    t.commit_all("our change");
    let out = ops::merge(&t.repo, "theirs", FfMode::Auto).unwrap();
    assert!(out.conflicts);
    t
}

#[test]
fn conflict_chunks_and_text_resolution() {
    let t = conflicted_repo("conflict-text");
    let st = status::status(&t.repo).unwrap();
    let c = &st.conflicted[0];
    let cf = conflict::load(&t.repo, &c.path, &c.code).unwrap();
    assert!(!cf.whole_file_only);
    assert_eq!(cf.conflict_count, 1, "line 8 merges cleanly, line 2 conflicts");
    assert_eq!(cf.ours_label, "main");
    assert_eq!(cf.theirs_label, "theirs");
    let conflict = cf.chunks.iter().find_map(|c| match c {
        Chunk::Conflict { ours, theirs, base, .. } => Some((ours.clone(), base.clone(), theirs.clone())),
        _ => None,
    });
    assert_eq!(conflict, Some((vec!["O2".into()], vec!["2".into()], vec!["T2".into()])));
    let text = conflict::render(&cf.chunks, &["both".into()]).unwrap();
    conflict::resolve_with_text(&t.repo, "f.txt", &text, &cf.eol, cf.final_newline).unwrap();
    assert_eq!(t.read("f.txt"), "1\nO2\nT2\n3\n4\n5\n6\n7\nT8\n9\n");
    assert!(status::status(&t.repo).unwrap().conflicted.is_empty());
    ops::commit(&t.repo, &ops::CommitOptions { message: "merge theirs".into(), ..Default::default() }).unwrap();
    assert_eq!(t.git(&["rev-list", "--parents", "-n1", "HEAD"]).split_whitespace().count(), 3, "merge commit has two parents");
}

#[test]
fn conflict_whole_file_choice() {
    let t = conflicted_repo("conflict-whole");
    conflict::resolve_whole(&t.repo, "f.txt", WholeFileChoice::Theirs).unwrap();
    assert_eq!(t.read("f.txt"), "1\nT2\n3\n4\n5\n6\n7\nT8\n9\n");
    assert!(status::status(&t.repo).unwrap().conflicted.is_empty());
}

#[test]
fn crlf_conflict_keeps_line_endings() {
    let t = TestRepo::new("conflict-crlf");
    t.write("w.txt", "a\r\nb\r\nc\r\n");
    t.commit_all("base");
    ops::create_branch(&t.repo, "x", "HEAD", true).unwrap();
    t.write("w.txt", "a\r\nX\r\nc\r\n");
    t.commit_all("x");
    ops::checkout(&t.repo, &CheckoutTarget::Branch { name: "main".into() }).unwrap();
    t.write("w.txt", "a\r\nY\r\nc\r\n");
    t.commit_all("y");
    assert!(ops::merge(&t.repo, "x", FfMode::Auto).unwrap().conflicts);
    let cf = conflict::load(&t.repo, "w.txt", "UU").unwrap();
    assert_eq!(cf.eol, "crlf");
    let text = conflict::render(&cf.chunks, &["ours".into()]).unwrap();
    assert!(!text.contains('\r'), "the editor sees plain lines");
    conflict::resolve_with_text(&t.repo, "w.txt", &text, &cf.eol, cf.final_newline).unwrap();
    assert_eq!(t.read("w.txt"), "a\r\nY\r\nc\r\n");
}

#[test]
fn interactive_rebase_reorder_reword_squash_drop() {
    let t = TestRepo::new("rebase-i");
    t.write("base.txt", "b\n");
    let base = t.commit_all("base");
    for (f, m) in [("a.txt", "add a"), ("b.txt", "add b"), ("c.txt", "add c"), ("d.txt", "add d")] {
        t.write(f, m);
        t.commit_all(m);
    }
    let plan = rebase_i::plan(&t.repo, Some(&base)).unwrap();
    let shas: Vec<String> = plan.commits.iter().map(|c| c.commit.sha.clone()).collect();
    assert_eq!(plan.commits[0].commit.subject, "add a");
    // New order: d (reworded), a, b squashed into a with a new message, c dropped.
    let steps = vec![
        Step { action: Action::Reword, sha: shas[3].clone(), message: Some("D first [reworded]".into()) },
        Step { action: Action::Pick, sha: shas[0].clone(), message: Some("A and B together".into()) },
        Step { action: Action::Squash, sha: shas[1].clone(), message: None },
        Step { action: Action::Drop, sha: shas[2].clone(), message: None },
    ];
    let out = rebase_i::run(&t.repo, Some(&base), &steps).unwrap();
    assert!(!out.conflicts, "{}", out.message);
    let log = t.git(&["log", "--format=%s", &format!("{base}..HEAD")]);
    assert_eq!(log.lines().collect::<Vec<_>>(), vec!["A and B together", "D first [reworded]"]);
    assert!(!t.exists("c.txt"));
    assert!(t.exists("a.txt") && t.exists("b.txt") && t.exists("d.txt"));
    undo_last(&t);
    assert_eq!(t.git(&["log", "--format=%s", "-1"]).trim(), "add d");
    assert!(t.exists("c.txt"));
}

#[test]
fn interactive_rebase_that_stops_for_editing_says_so() {
    let t = TestRepo::new("rebase-i-edit");
    t.write("base.txt", "b\n");
    let base = t.commit_all("base");
    t.write("a.txt", "a\n");
    t.commit_all("add a");
    t.write("b.txt", "b\n");
    t.commit_all("add b");
    let plan = rebase_i::plan(&t.repo, Some(&base)).unwrap();
    let steps = vec![
        Step { action: Action::Edit, sha: plan.commits[0].commit.sha.clone(), message: None },
        Step { action: Action::Pick, sha: plan.commits[1].commit.sha.clone(), message: None },
    ];
    let out = rebase_i::run(&t.repo, Some(&base), &steps).unwrap();
    assert!(!out.conflicts);
    assert_eq!(out.message, "Rebase stopped for editing");
    assert!(matches!(t.repo.state(), berserker_core::repo::RepoState::Rebasing { .. }));
    ops::sequencer(&t.repo, ops::Sequencer::Rebase, ops::SequencerAction::Continue).unwrap();
    assert_eq!(t.repo.state(), berserker_core::repo::RepoState::Clean);
}

#[test]
fn symlink_conflicts_are_whole_file_only_and_never_written_through() {
    let t = TestRepo::new("conflict-symlink");
    t.write("shared.txt", "precious\n");
    t.write("link", "shared.txt");
    t.commit_all("base");
    let blob = |s: &str| t.repo.cmd().args(["hash-object", "-w", "--stdin"]).stdin(s.as_bytes().to_vec()).run().unwrap().line();
    let (b, o, th) = (blob("shared.txt"), blob("ours.txt"), blob("theirs.txt"));
    let info = format!("0 {}\tlink\n120000 {b} 1\tlink\n120000 {o} 2\tlink\n120000 {th} 3\tlink\n", "0".repeat(40));
    t.repo.cmd().args(["update-index", "--index-info"]).stdin(info.into_bytes()).run().unwrap();
    let cf = conflict::load(&t.repo, "link", "UU").unwrap();
    assert!(cf.whole_file_only);
    assert_eq!(cf.reason.as_deref(), Some("symbolic link"));
    assert!(conflict::resolve_with_text(&t.repo, "link", "merged", "lf", false).is_err());
    assert!(conflict::check_writable(&t.repo, "link").is_err(), "the merge tool path is refused too");
    assert_eq!(t.read("link"), "shared.txt");
    assert_eq!(t.read("shared.txt"), "precious\n");
}

#[test]
fn compose_splits_work_into_commits_and_undo() {
    let t = TestRepo::new("compose");
    let body: String = (1..=30).map(|i| format!("line {i}\n")).collect();
    t.write("[src]/big.txt", &body);
    t.write("other.txt", "keep\n");
    t.write("gone.txt", "bye\n");
    let base = t.commit_all("base");
    // Two separate hunks in big.txt, one modified file, one deleted, one untracked new file.
    let changed = body.replace("line 2\n", "line 2 changed\n").replace("line 28\n", "line 28 changed\nline 28b\n");
    t.write("[src]/big.txt", &changed);
    t.write("other.txt", "keep\nmore\n");
    std::fs::remove_file(t.path("gone.txt")).unwrap();
    t.write("new [1].txt", "fresh\n");
    let snap = compose::snapshot(&t.repo, true).unwrap();
    assert_eq!(snap.units.len(), 5, "{:#?}", snap.units.iter().map(|u| (&u.path, u.status, u.whole_file)).collect::<Vec<_>>());
    let idx = |path: &str, contains: &str| {
        snap.units.iter().find(|u| u.path == path && (contains.is_empty() || u.lines.iter().any(|l| l.text.contains(contains)))).unwrap().index
    };
    let plan = ComposePlan {
        token: snap.token.clone(),
        commits: vec![
            PlanCommit { message: "Change line 2".into(), units: vec![idx("[src]/big.txt", "line 2 changed")] },
            PlanCommit { message: "Tidy files".into(), units: vec![idx("gone.txt", ""), idx("new [1].txt", "")] },
        ],
    };
    let res = compose::apply(&t.repo, &plan).unwrap();
    assert_eq!(res.commits.len(), 2);
    assert_eq!(res.leftover_units, 2);
    assert_eq!(t.git(&["log", "--format=%s", &format!("{base}..HEAD")]).lines().collect::<Vec<_>>(), vec!["Tidy files", "Change line 2"]);
    // Commit 1 holds only the first hunk.
    let first = t.git(&["show", &format!("{}:[src]/big.txt", res.commits[0])]);
    assert!(first.contains("line 2 changed") && !first.contains("line 28b"));
    // Working tree untouched; leftovers still uncommitted.
    assert_eq!(t.read("[src]/big.txt"), changed);
    let st = status::status(&t.repo).unwrap();
    let dirty: Vec<&str> = st.unstaged.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(dirty, vec!["[src]/big.txt", "other.txt"]);
    assert!(st.untracked.is_empty());
    // A stale plan is refused.
    assert!(compose::apply(&t.repo, &plan).is_err());
    undo_last(&t);
    assert_eq!(t.head(), base);
    assert_eq!(t.read("[src]/big.txt"), changed);
}

#[test]
fn compose_rejects_bad_plans() {
    let t = TestRepo::new("compose-bad");
    t.write("a.txt", "1\n");
    t.commit_all("base");
    t.write("a.txt", "2\n");
    let snap = compose::snapshot(&t.repo, false).unwrap();
    let dup = ComposePlan { token: snap.token.clone(), commits: vec![PlanCommit { message: "x".into(), units: vec![0, 0] }] };
    assert!(compose::validate(&snap, &dup).is_err());
    let empty_msg = ComposePlan { token: snap.token.clone(), commits: vec![PlanCommit { message: " ".into(), units: vec![0] }] };
    assert!(compose::validate(&snap, &empty_msg).is_err());
    let range = ComposePlan { token: snap.token.clone(), commits: vec![PlanCommit { message: "x".into(), units: vec![7] }] };
    assert!(compose::validate(&snap, &range).is_err());
}

#[test]
fn predicts_conflicts_with_other_branches() {
    let t = TestRepo::new("predict");
    t.write("shared.txt", "a\nb\nc\n");
    t.write("solo.txt", "s\n");
    t.commit_all("base");
    ops::create_branch(&t.repo, "teammate", "HEAD", true).unwrap();
    t.write("shared.txt", "a\nTEAM\nc\n");
    t.write("solo.txt", "s\nteam\n");
    t.commit_all("teammate work");
    ops::checkout(&t.repo, &CheckoutTarget::Branch { name: "main".into() }).unwrap();
    // Uncommitted edit that will clash.
    t.write("shared.txt", "a\nMINE\nc\n");
    let report = predict::predict(&t.repo, &predict::PredictOptions { targets: vec!["teammate".into()], ..Default::default() }).unwrap();
    assert!(report.includes_wip);
    let p = &report.predictions[0];
    assert_eq!(p.conflicts, vec!["shared.txt".to_string()]);
    assert!(p.overlaps.is_empty());
    assert_eq!(p.author, "Test User");
    // Without the uncommitted edit there is nothing to clash with.
    let clean = predict::predict(&t.repo, &predict::PredictOptions { include_wip: false, targets: vec!["teammate".into()], ..Default::default() }).unwrap();
    assert!(clean.predictions[0].conflicts.is_empty());
}

#[test]
fn worktrees_round_trip() {
    let t = TestRepo::new("worktrees");
    t.write("f.txt", "1\n");
    t.commit_all("base");
    let wt_path = t.dir.parent().unwrap().join(format!("{} wt [2]", t.dir.file_name().unwrap().to_string_lossy()));
    let wt = wt_path.display().to_string();
    worktree::add(&t.repo, &wt, "HEAD", Some("wt-branch"), false).unwrap();
    let list = worktree::list(&t.repo).unwrap();
    assert_eq!(list.len(), 2);
    assert!(list[0].is_main && list[0].is_current);
    assert_eq!(list[1].branch.as_deref(), Some("wt-branch"));
    worktree::lock(&t.repo, &wt, Some("testing")).unwrap();
    assert_eq!(worktree::list(&t.repo).unwrap()[1].locked.as_deref(), Some("testing"));
    worktree::unlock(&t.repo, &wt).unwrap();
    worktree::remove(&t.repo, &wt, false).unwrap();
    assert_eq!(worktree::list(&t.repo).unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(wt_path);
}

#[cfg(windows)]
#[test]
fn removing_a_worktree_never_deletes_through_a_junction() {
    use std::os::windows::process::CommandExt;
    let t = TestRepo::new("worktree-junction");
    t.write(".gitignore", "node_modules\n");
    t.write("f.txt", "1\n");
    t.commit_all("base");
    let name = t.dir.file_name().unwrap().to_string_lossy().into_owned();
    let shared = t.dir.parent().unwrap().join(format!("{name} shared [3]"));
    std::fs::create_dir_all(shared.join("pkg")).unwrap();
    std::fs::write(shared.join("pkg").join("keep.txt"), "keep\n").unwrap();
    for (i, force) in [(1, false), (2, true)] {
        let wt = t.dir.parent().unwrap().join(format!("{name} wt [{i}]"));
        let wt_s = wt.display().to_string();
        worktree::add(&t.repo, &wt_s, "HEAD", None, true).unwrap();
        let ok = std::process::Command::new("cmd")
            .raw_arg(format!("/C mklink /J \"{}\" \"{}\"", wt.join("node_modules").display(), shared.display()))
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "mklink /J");
        assert_eq!(worktree::links_inside(&wt).len(), 1);
        if force {
            std::fs::write(wt.join("dirty.txt"), "x\n").unwrap();
            assert!(worktree::remove(&t.repo, &wt_s, false).is_err(), "untracked files need force");
            assert_eq!(worktree::links_inside(&wt).len(), 1, "a refused remove touches nothing");
        }
        worktree::remove(&t.repo, &wt_s, force).unwrap();
        assert!(!wt.exists());
        assert_eq!(std::fs::read_to_string(shared.join("pkg").join("keep.txt")).unwrap(), "keep\n", "the junction's target survives (force {force})");
    }
    assert_eq!(worktree::list(&t.repo).unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(shared);
}

#[cfg(windows)]
#[test]
fn a_plain_remove_still_refuses_a_worktree_with_submodules_when_it_has_links() {
    use std::os::windows::process::CommandExt;
    let sub = TestRepo::new("worktree-sub-inner");
    sub.write("s.txt", "s\n");
    sub.commit_all("sub");
    let t = TestRepo::new("worktree-sub");
    t.write(".gitignore", "node_modules\n");
    t.commit_all("base");
    let sub_path = sub.dir.display().to_string();
    t.git(&["-c", "protocol.file.allow=always", "submodule", "add", "-q", &sub_path, "sub"]);
    t.commit_all("add sub");
    let name = t.dir.file_name().unwrap().to_string_lossy().into_owned();
    let wt = t.dir.parent().unwrap().join(format!("{name} wt [1]"));
    let wt_s = wt.display().to_string();
    worktree::add(&t.repo, &wt_s, "HEAD", None, true).unwrap();
    let in_wt = |args: &[&str]| t.repo.git.command(&wt).args(args).run().unwrap();
    in_wt(&["-c", "protocol.file.allow=always", "submodule", "update", "--init", "-q"]);
    assert!(wt.join("sub").join("s.txt").exists());
    let ok = std::process::Command::new("cmd")
        .raw_arg(format!("/C mklink /J \"{}\" \"{}\"", wt.join("node_modules").display(), sub.dir.display()))
        .output()
        .unwrap()
        .status
        .success();
    assert!(ok, "mklink /J");
    let err = worktree::remove(&t.repo, &wt_s, false).unwrap_err().to_string();
    assert!(err.contains("submodules"), "{err}");
    assert!(wt.join("sub").join("s.txt").exists() && wt.join("node_modules").exists(), "a refused remove touches nothing");
    worktree::remove(&t.repo, &wt_s, true).unwrap();
    assert!(!wt.exists());
    assert!(sub.dir.join("s.txt").exists(), "the junction's target survives");
}

#[test]
fn patch_export_check_apply() {
    let src = TestRepo::new("patch-src");
    src.write("a.txt", "1\n");
    src.commit_all("base");
    src.write("a.txt", "1\n2\n");
    src.write("[n]/new.txt", "n\n");
    let p = patch::create(&src.repo, &patch::PatchSource::Wip).unwrap();

    let dst = TestRepo::new("patch-dst");
    dst.write("a.txt", "1\n");
    dst.commit_all("base");
    let check = patch::check(&dst.repo, &p).unwrap();
    assert!(check.applies_cleanly, "{}", check.message);
    assert_eq!(check.files.len(), 2);
    assert!(check.files.iter().any(|f| f.path == "[n]/new.txt" && f.status == 'A'));
    patch::apply(&dst.repo, &p, patch::ApplyMode::Worktree, false).unwrap();
    assert_eq!(dst.read("a.txt"), "1\n2\n");
    assert_eq!(dst.read("[n]/new.txt"), "n\n");

    src.commit_all("second");
    let mail = patch::create(&src.repo, &patch::PatchSource::Commit { sha: src.head() }).unwrap();
    assert!(patch::is_mailbox(&mail));
}

#[test]
fn file_history_follows_renames_and_blame() {
    let t = TestRepo::new("history");
    t.write("old.txt", "one\ntwo\nthree\nfour\n");
    t.commit_all("create");
    t.git(&["mv", "old.txt", "new [x].txt"]);
    t.commit_all("rename");
    t.write("new [x].txt", "one\nTWO\nthree\nfour\n");
    t.commit_all("edit");
    let h = history::file_history(&t.repo, "new [x].txt", 50).unwrap();
    assert_eq!(h.iter().map(|r| r.commit.subject.as_str()).collect::<Vec<_>>(), vec!["edit", "rename", "create"]);
    assert_eq!(h[2].path, "old.txt");
    let b = history::blame(&t.repo, "new [x].txt", None, berserker_core::encoding::TextEncoding::Utf8).unwrap();
    assert_eq!(b.lines.len(), 4);
    let two = &b.lines[1];
    assert_eq!(two.text, "TWO");
    assert_eq!(b.commits[&two.sha].summary, "edit");
}
