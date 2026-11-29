mod common;

use berserker_core::ops::{self, CommitOptions};
use common::TestRepo;

#[test]
fn template_round_trip_and_comment_stripping() {
    let t = TestRepo::new("commit-template");
    t.write("a.txt", "a\n");
    t.commit_all("init");
    assert_eq!(ops::commit_template(&t.repo).unwrap(), None);

    ops::set_commit_template(&t.repo, "Summary line\n\n# Why was this needed?\r\n").unwrap();
    assert_eq!(ops::commit_template(&t.repo).unwrap().as_deref(), Some("Summary line\n\n# Why was this needed?\n"));
    let configured = t.git(&["config", "--local", "--get", "commit.template"]);
    assert!(configured.trim().ends_with("/berserker-commit-template.txt"), "{configured}");
    ops::set_commit_template(&t.repo, "Second version").unwrap();
    assert_eq!(ops::commit_template(&t.repo).unwrap().as_deref(), Some("Second version\n"));

    t.write("a.txt", "b\n");
    t.git(&["add", "a.txt"]);
    ops::commit(&t.repo, &CommitOptions { message: "Keep this\n\n# drop this line\nand this stays\n".into(), strip_comments: true, ..Default::default() }).unwrap();
    assert_eq!(t.git(&["log", "-1", "--format=%B"]).trim_end(), "Keep this\n\nand this stays");

    t.write("a.txt", "c\n");
    t.git(&["add", "a.txt"]);
    ops::commit(&t.repo, &CommitOptions { message: "Hash # kept\n\n# also kept\n".into(), ..Default::default() }).unwrap();
    assert_eq!(t.git(&["log", "-1", "--format=%B"]).trim_end(), "Hash # kept\n\n# also kept", "without stripping, comment lines are message text");

    ops::set_commit_template(&t.repo, "  ").unwrap();
    assert!(!t.git_ok(&["config", "--local", "--get", "commit.template"]));
    assert_eq!(ops::commit_template(&t.repo).unwrap(), None);
}

#[test]
fn a_template_set_elsewhere_is_read_but_left_alone_when_cleared() {
    let t = TestRepo::new("commit-template-team");
    t.write(".gitmessage", "Team: \n");
    t.git(&["config", "--local", "commit.template", ".gitmessage"]);
    assert_eq!(ops::commit_template(&t.repo).unwrap().as_deref(), Some("Team: \n"), "relative paths resolve from the repository root");
    ops::set_commit_template(&t.repo, "").unwrap();
    assert_eq!(t.git(&["config", "--local", "--get", "commit.template"]).trim(), ".gitmessage", "only our own setting is removed");
}
