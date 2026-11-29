mod common;

use common::TestRepo;
use berserker_core::stage::LineAction;
use berserker_core::{diff, graph, log, refs, stage, status};

#[test]
fn status_handles_brackets_spaces_unicode_and_renames() {
    let t = TestRepo::new("status");
    t.write("[assets]/[maps]/a b.lua", "one\n");
    t.write("café.txt", "x\n");
    t.write("old name.txt", "same content here\nline2\nline3\n");
    t.commit_all("base");
    t.write("[assets]/[maps]/a b.lua", "one\ntwo\n");
    t.git(&["mv", "old name.txt", "new name.txt"]);
    t.write("café.txt", "y\n");
    t.git(&["add", "café.txt"]);
    t.write("[new]/untracked [1].txt", "u\n");

    let st = status::status(&t.repo).unwrap();
    assert_eq!(st.branch.as_deref(), Some("main"));
    let unstaged: Vec<&str> = st.unstaged.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(unstaged, vec!["[assets]/[maps]/a b.lua"]);
    let renamed = st.staged.iter().find(|f| f.status == 'R').expect("rename staged");
    assert_eq!(renamed.path, "new name.txt");
    assert_eq!(renamed.orig_path.as_deref(), Some("old name.txt"));
    assert!(st.staged.iter().any(|f| f.path == "café.txt" && f.status == 'M'));
    assert_eq!(st.untracked[0].path, "[new]/untracked [1].txt");
}

#[test]
fn graph_of_branchy_history() {
    let t = TestRepo::new("graph");
    t.write("f", "1\n");
    let a = t.commit_all("a");
    t.git(&["switch", "-q", "-c", "feature"]);
    t.write("g", "1\n");
    t.commit_all("f1");
    t.git(&["switch", "-q", "main"]);
    t.write("f", "2\n");
    t.commit_all("b");
    t.git(&["merge", "-q", "--no-ff", "-m", "merge feature", "feature"]);
    t.write("f", "3\n");

    let (commits, more) = log::log(&t.repo, &log::LogQuery { limit: 100, include_remotes: true, include_tags: true, ..Default::default() }).unwrap();
    assert!(!more);
    assert_eq!(commits.len(), 4);
    assert_eq!(commits[0].subject, "merge feature");
    assert_eq!(commits.last().unwrap().sha, a);
    let head = t.head();
    let layout = graph::layout(&commits, &[], Some(&head));
    assert_eq!(layout.rows[0].kind, graph::NodeKind::Wip);
    assert_eq!(layout.max_width, 2);
    // The root commit gathers both lanes back into the leftmost one.
    assert_eq!(layout.rows.last().unwrap().col, 0);

    let refs = refs::list_refs(&t.repo).unwrap();
    assert!(refs.iter().any(|r| r.short == "feature" && r.kind == refs::RefKind::Local));
    assert!(refs.iter().any(|r| r.short == "main" && r.is_head));
}

#[test]
fn empty_repository_has_no_commits() {
    let t = TestRepo::new("empty");
    let (commits, more) = log::log(&t.repo, &log::LogQuery { limit: 10, ..Default::default() }).unwrap();
    assert!(commits.is_empty());
    assert!(!more);
    let head = t.repo.head().unwrap();
    assert!(head.unborn);
}

#[test]
fn commit_files_and_diffs() {
    let t = TestRepo::new("diffs");
    t.write("keep.txt", "a\nb\nc\n");
    t.write("move me.txt", "r1\nr2\nr3\nr4\nr5\n");
    std::fs::write(t.path("bin.dat"), [0u8, 1, 2, 3, 0, 255]).unwrap();
    t.commit_all("one");
    t.write("keep.txt", "a\nB\nc\n");
    t.git(&["mv", "move me.txt", "moved [x].txt"]);
    std::fs::write(t.path("bin.dat"), [9u8, 0, 9]).unwrap();
    let sha = t.commit_all("two");

    let files = diff::commit_files(&t.repo, &sha).unwrap();
    assert_eq!(files.len(), 3);
    let r = files.iter().find(|f| f.status == 'R').unwrap();
    assert_eq!(r.path, "moved [x].txt");
    assert_eq!(r.old_path.as_deref(), Some("move me.txt"));
    assert!(files.iter().find(|f| f.path == "bin.dat").unwrap().binary);
    let k = files.iter().find(|f| f.path == "keep.txt").unwrap();
    assert_eq!((k.additions, k.deletions), (Some(1), Some(1)));

    let d = diff::commit_file_diff(&t.repo, &sha, "keep.txt", None, 3).unwrap().unwrap();
    assert_eq!(d.hunks.len(), 1);
    assert_eq!(d.hunks[0].lines.iter().filter(|l| l.kind == '+').count(), 1);

    // Root commit diffs against the empty tree.
    let root = t.git(&["rev-list", "--max-parents=0", "HEAD"]).trim().to_string();
    let root_files = diff::commit_files(&t.repo, &root).unwrap();
    assert!(root_files.iter().all(|f| f.status == 'A'));

    let detail = log::commit_detail(&t.repo, &sha).unwrap();
    assert_eq!(detail.commit.subject, "two");
    assert_eq!(detail.body, "two");
}

#[test]
fn untracked_file_diff() {
    let t = TestRepo::new("untracked");
    t.write("x.txt", "base\n");
    t.commit_all("base");
    t.write("[n] new.txt", "hello\nworld\n");
    let d = diff::wip_file_diff(&t.repo, "[n] new.txt", None, false, true, 3).unwrap().expect("diff");
    assert_eq!(d.status, 'A');
    assert_eq!(d.additions, 2);
}

fn line_index(d: &diff::FileDiff, kind: char, text: &str) -> usize {
    d.hunks[0].lines.iter().position(|l| l.kind == kind && l.text == text).unwrap_or_else(|| panic!("{kind}{text} not in hunk"))
}

#[test]
fn stage_and_unstage_selected_lines() {
    let t = TestRepo::new("lines");
    t.write("[cfg] f.txt", "a\nb\nc\nd\n");
    t.commit_all("base");
    t.write("[cfg] f.txt", "a\nB\nc\nd\ne\n");
    let d = diff::wip_file_diff(&t.repo, "[cfg] f.txt", None, false, false, 3).unwrap().unwrap();
    assert_eq!(d.hunks.len(), 1);
    let add_e = line_index(&d, '+', "e");
    stage::apply_lines(&t.repo, "[cfg] f.txt", LineAction::Stage, &d.hunks[0].id, Some(&[add_e]), 3).unwrap();
    assert_eq!(t.staged("[cfg] f.txt"), "a\nb\nc\nd\ne\n", "only the added line is staged");

    // Now stage the B change too, then unstage just the "+B".
    let d = diff::wip_file_diff(&t.repo, "[cfg] f.txt", None, false, false, 3).unwrap().unwrap();
    stage::apply_lines(&t.repo, "[cfg] f.txt", LineAction::Stage, &d.hunks[0].id, None, 3).unwrap();
    assert_eq!(t.staged("[cfg] f.txt"), "a\nB\nc\nd\ne\n");
    let s = diff::wip_file_diff(&t.repo, "[cfg] f.txt", None, true, false, 3).unwrap().unwrap();
    let del_b = line_index(&s, '-', "b");
    let add_b = line_index(&s, '+', "B");
    stage::apply_lines(&t.repo, "[cfg] f.txt", LineAction::Unstage, &s.hunks[0].id, Some(&[del_b, add_b]), 3).unwrap();
    assert_eq!(t.staged("[cfg] f.txt"), "a\nb\nc\nd\ne\n");
    assert_eq!(t.read("[cfg] f.txt"), "a\nB\nc\nd\ne\n", "worktree untouched");
}

#[test]
fn stale_hunk_is_refused() {
    let t = TestRepo::new("stale");
    t.write("f.txt", "1\n2\n");
    t.commit_all("base");
    t.write("f.txt", "1\n2\n3\n");
    let d = diff::wip_file_diff(&t.repo, "f.txt", None, false, false, 3).unwrap().unwrap();
    t.write("f.txt", "1\n2\n3\n4\n");
    let err = stage::apply_lines(&t.repo, "f.txt", LineAction::Stage, &d.hunks[0].id, None, 3).unwrap_err();
    assert!(err.to_string().contains("refresh"), "{err}");
}

#[test]
fn line_ops_with_autocrlf_worktree() {
    let t = TestRepo::new("autocrlf");
    t.git(&["config", "core.autocrlf", "true"]);
    t.write("w.txt", "a\r\nb\r\nc\r\n");
    t.commit_all("base");
    t.write("w.txt", "a\r\nB\r\nc\r\nd\r\n");
    let d = diff::wip_file_diff(&t.repo, "w.txt", None, false, false, 3).unwrap().unwrap();
    let add_d = line_index(&d, '+', "d");
    // Discarding one added line must work on a CRLF working tree (git apply converts).
    berserker_core::ops::discard_lines(&t.repo, "w.txt", &d.hunks[0].id, Some(&[add_d]), 3).unwrap();
    assert_eq!(t.read("w.txt"), "a\r\nB\r\nc\r\n");
    let d = diff::wip_file_diff(&t.repo, "w.txt", None, false, false, 3).unwrap().unwrap();
    stage::apply_lines(&t.repo, "w.txt", LineAction::Stage, &d.hunks[0].id, None, 3).unwrap();
    assert_eq!(t.staged("w.txt"), "a\nB\nc\n", "index holds the clean (LF) form");
}

#[test]
fn whole_file_stage_unstage_with_literal_pathspecs() {
    let t = TestRepo::new("files");
    t.write("[a]/x.txt", "1\n");
    t.write("a/x.txt", "decoy\n");
    t.commit_all("base");
    t.write("[a]/x.txt", "2\n");
    t.write("a/x.txt", "decoy changed\n");
    // "[a]" as a glob would match "a"; literal pathspecs must touch only the bracketed folder.
    stage::stage_paths(&t.repo, &["[a]/x.txt".to_string()]).unwrap();
    let st = status::status(&t.repo).unwrap();
    assert_eq!(st.staged.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["[a]/x.txt"]);
    stage::unstage_paths(&t.repo, &["[a]/x.txt".to_string()]).unwrap();
    assert!(status::status(&t.repo).unwrap().staged.is_empty());
}
