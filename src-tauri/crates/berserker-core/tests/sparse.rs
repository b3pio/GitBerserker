mod common;

use berserker_core::sparse;
use common::TestRepo;

fn layout(name: &str) -> TestRepo {
    let t = TestRepo::new(name);
    for f in ["root.txt", "client/a.lua", "server/b.lua", "server/deep [x]/c.lua", "docs/readme.md"] {
        t.write(f, f);
    }
    t.commit_all("layout");
    t
}

#[test]
fn cone_mode_keeps_chosen_folders_and_root_files() {
    let t = layout("sparse-cone");
    assert_eq!(sparse::status(&t.repo).unwrap(), sparse::SparseStatus { enabled: false, cone: false, patterns: vec![] });

    sparse::set(&t.repo, &["server/".into(), "  ".into()], true).unwrap();
    let st = sparse::status(&t.repo).unwrap();
    assert!(st.enabled && st.cone);
    assert_eq!(st.patterns, vec!["server"]);
    assert!(t.exists("root.txt") && t.exists("server/deep [x]/c.lua"));
    assert!(!t.exists("client/a.lua") && !t.exists("docs/readme.md"));

    sparse::add(&t.repo, &["client".into()]).unwrap();
    assert!(t.exists("client/a.lua"));
    assert_eq!(sparse::status(&t.repo).unwrap().patterns, vec!["client", "server"]);

    sparse::reapply(&t.repo).unwrap();
    sparse::disable(&t.repo).unwrap();
    assert!(!sparse::status(&t.repo).unwrap().enabled);
    assert!(t.exists("docs/readme.md") && t.exists("client/a.lua"));
    assert!(sparse::add(&t.repo, &["docs".into()]).is_err(), "add needs sparse checkout on");
}

#[test]
fn pattern_mode() {
    let t = layout("sparse-patterns");
    sparse::set(&t.repo, &["/*".into(), "!/*/".into(), "*.lua".into()], false).unwrap();
    let st = sparse::status(&t.repo).unwrap();
    assert!(st.enabled && !st.cone);
    assert_eq!(st.patterns, vec!["/*", "!/*/", "*.lua"]);
    assert!(t.exists("root.txt") && t.exists("client/a.lua") && t.exists("server/deep [x]/c.lua"));
    assert!(!t.exists("docs/readme.md"));
    assert!(sparse::set(&t.repo, &[], false).is_err());
}
