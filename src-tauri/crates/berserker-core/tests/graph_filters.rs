mod common;

use berserker_core::log::{self, LogQuery};
use common::TestRepo;

fn subjects(t: &TestRepo, q: LogQuery) -> Vec<String> {
    let mut s: Vec<String> = log::log(&t.repo, &LogQuery { limit: 100, ..q }).unwrap().0.into_iter().map(|c| c.subject).collect();
    s.sort();
    s
}

fn branches() -> TestRepo {
    let t = TestRepo::new("graph-filters");
    t.write("a.txt", "a\n");
    t.commit_all("base");
    for (b, file) in [("feature/x-1", "x.txt"), ("other", "o.txt")] {
        t.git(&["switch", "-q", "-c", b, "main"]);
        t.write(file, "1\n");
        t.commit_all(&format!("on {b}"));
    }
    t.git(&["switch", "-q", "main"]);
    t.write("m.txt", "1\n");
    t.commit_all("on main");
    t.git(&["tag", "v1", "HEAD~1"]);
    t
}

#[test]
fn hidden_refs_drop_out_unless_something_else_reaches_them() {
    let t = branches();
    assert_eq!(subjects(&t, LogQuery { include_tags: true, ..Default::default() }), ["base", "on feature/x-1", "on main", "on other"]);
    let hidden = LogQuery { include_tags: true, hidden: vec!["refs/heads/feature/x-1".into()], ..Default::default() };
    assert_eq!(subjects(&t, hidden), ["base", "on main", "on other"]);
    let hide_head_branch = LogQuery { hidden: vec!["refs/heads/main".into()], ..Default::default() };
    assert!(subjects(&t, hide_head_branch).contains(&"on main".to_string()), "HEAD always shows");
}

#[test]
fn soloed_refs_are_the_only_starting_points_besides_head() {
    let t = branches();
    let solo = LogQuery { solo: vec!["refs/heads/other".into()], ..Default::default() };
    assert_eq!(subjects(&t, solo), ["base", "on main", "on other"]);
    let both = LogQuery { solo: vec!["refs/heads/other".into()], hidden: vec!["refs/heads/other".into()], ..Default::default() };
    assert_eq!(subjects(&t, both), ["base", "on main", "on other"], "solo wins over hide");
    let unknown = LogQuery { solo: vec!["refs/heads/gone".into()], ..Default::default() };
    assert_eq!(subjects(&t, unknown), ["base", "on main"]);
}
