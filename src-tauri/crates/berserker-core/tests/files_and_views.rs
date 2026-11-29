mod common;

use berserker_core::diff::{self, ViewOptions};
use berserker_core::encoding::TextEncoding;
use berserker_core::files::{self, At};
use berserker_core::{stage, status};
use berserker_core::undo;
use common::TestRepo;

#[test]
fn whitespace_only_changes_vanish_from_the_view_but_not_from_staging() {
    let t = TestRepo::new("view-ws");
    t.write("a.lua", "local x = 1\nreturn x\n");
    t.commit_all("init");
    t.write("a.lua", "local x  =  1\nreturn x + 0\n");
    let exact = diff::wip_file_diff(&t.repo, "a.lua", None, false, false, 3).unwrap().unwrap();
    assert_eq!(exact.additions, 2);
    let view = diff::wip_file_diff_view(&t.repo, "a.lua", None, false, false, &ViewOptions { context: 3, ignore_whitespace: true, ..Default::default() }).unwrap().unwrap();
    let changed: Vec<&str> = view.hunks.iter().flat_map(|h| h.lines.iter()).filter(|l| l.kind == '+').map(|l| l.text.as_str()).collect();
    assert_eq!(changed, ["return x + 0"]);

    let sha = t.commit_all("spaces");
    let view = diff::commit_file_diff_view(&t.repo, &sha, "a.lua", None, &ViewOptions { context: 1, ignore_whitespace: true, ..Default::default() }).unwrap().unwrap();
    assert_eq!(view.hunks.iter().flat_map(|h| h.lines.iter()).filter(|l| l.kind == '+').count(), 1);
}

#[test]
fn bytes_from_worktree_index_and_revisions() {
    let t = TestRepo::new("files-bytes");
    t.write("img/one [1].png", "PNG-v1");
    let sha = t.commit_all("add");
    t.write("img/one [1].png", "PNG-v2");
    t.git(&["add", "-A"]);
    t.write("img/one [1].png", "PNG-v3");
    assert_eq!(files::bytes(&t.repo, At::Rev(&sha), "img/one [1].png").unwrap().unwrap(), b"PNG-v1");
    assert_eq!(files::bytes(&t.repo, At::Index, "img/one [1].png").unwrap().unwrap(), b"PNG-v2");
    assert_eq!(files::bytes(&t.repo, At::Worktree, "img/one [1].png").unwrap().unwrap(), b"PNG-v3");
    assert_eq!(files::bytes(&t.repo, At::Rev(&format!("{sha}^")), "img/one [1].png").unwrap(), None, "a root commit has no parent side");
    assert!(files::bytes(&t.repo, At::Worktree, "../outside.txt").is_err());
    assert!(files::bytes(&t.repo, At::Worktree, ".git/config").is_err());
}

#[test]
fn editor_saves_keep_line_endings_and_are_undoable() {
    let t = TestRepo::new("files-edit");
    t.write("s.lua", "a\r\nb\r\n");
    t.commit_all("init");
    const U: TextEncoding = TextEncoding::Utf8;
    let f = files::read_text(&t.repo, "s.lua", U).unwrap();
    assert!(f.crlf && f.exists && !f.binary);
    assert_eq!(f.text, "a\nb\n");
    files::write_text(&t.repo, "s.lua", "a\nb\nc\n", true, U, false).unwrap();
    assert_eq!(t.read("s.lua"), "a\r\nb\r\nc\r\n");
    let id = undo::state(&t.repo).unwrap().undo_id.unwrap();
    undo::undo(&t.repo, &id).unwrap();
    assert_eq!(t.read("s.lua"), "a\r\nb\r\n");

    files::write_text(&t.repo, "new/dir/n.txt", "x\n", false, U, false).unwrap();
    assert_eq!(t.read("new/dir/n.txt"), "x\n");
    t.write("bin.dat", "a\0b");
    assert!(files::read_text(&t.repo, "bin.dat", U).unwrap().binary);
    assert!(!files::read_text(&t.repo, "missing.txt", U).unwrap().exists);
    let absolute = if cfg!(windows) { "C:\\abs.txt" } else { "/abs.txt" };
    assert!(files::write_text(&t.repo, absolute, "x", false, U, false).is_err());
}

#[test]
fn other_encodings_round_trip_through_the_editor_and_diffs() {
    let t = TestRepo::new("files-encoding");
    let cp = TextEncoding::from_label("windows-1252");
    std::fs::write(t.path("menu.txt"), b"caf\xe9\r\n").unwrap();
    t.commit_all("init");
    assert!(files::read_text(&t.repo, "menu.txt", TextEncoding::Utf8).unwrap().binary, "not UTF-8: read-only unless an encoding is chosen");
    let f = files::read_text(&t.repo, "menu.txt", cp).unwrap();
    assert_eq!((f.text.as_str(), f.encoding.as_str(), f.crlf, f.binary), ("caf\u{e9}\n", "windows-1252", true, false));
    let guessed = files::read_text(&t.repo, "menu.txt", TextEncoding::Guess).unwrap();
    assert!(!guessed.binary && guessed.text.starts_with("caf"), "a guess reads it as some single-byte encoding: {}", guessed.encoding);
    files::write_text(&t.repo, "menu.txt", "caf\u{e9} cr\u{e8}me\n", true, cp, false).unwrap();
    assert_eq!(std::fs::read(t.path("menu.txt")).unwrap(), b"caf\xe9 cr\xe8me\r\n");
    assert!(files::write_text(&t.repo, "menu.txt", "\u{4e2d}\n", false, cp, false).is_err(), "characters the encoding cannot hold are refused");

    let view = diff::wip_file_diff_view(&t.repo, "menu.txt", None, false, false, &ViewOptions { context: 3, encoding: cp, ..Default::default() }).unwrap().unwrap();
    let added: Vec<&str> = view.hunks.iter().flat_map(|h| h.lines.iter()).filter(|l| l.kind == '+').map(|l| l.text.as_str()).collect();
    assert_eq!(added, ["caf\u{e9} cr\u{e8}me"]);

    std::fs::write(t.path("bom.txt"), b"\xef\xbb\xbfhello\n").unwrap();
    let b = files::read_text(&t.repo, "bom.txt", cp).unwrap();
    assert_eq!((b.text.as_str(), b.encoding.as_str(), b.bom), ("hello\n", "UTF-8", true), "a BOM wins over the setting");
    files::write_text(&t.repo, "bom.txt", "hello again\n", false, TextEncoding::from_label(&b.encoding), b.bom).unwrap();
    assert_eq!(std::fs::read(t.path("bom.txt")).unwrap(), b"\xef\xbb\xbfhello again\n", "the BOM is kept");
}

#[test]
fn ignored_files_are_listed_and_can_be_staged_anyway() {
    let t = TestRepo::new("ignored");
    t.write(".gitignore", "*.log\nbuild/\n");
    t.commit_all("ignore");
    t.write("app.log", "x");
    t.write("build/out [1].bin", "y");
    t.write("kept.txt", "z");
    assert_eq!(status::ignored(&t.repo).unwrap(), ["app.log", "build/"]);
    stage::stage_ignored(&t.repo, &["app.log".to_string()]).unwrap();
    assert!(status::status(&t.repo).unwrap().staged.iter().any(|f| f.path == "app.log"));
    assert_eq!(status::ignored(&t.repo).unwrap(), ["build/"]);
}