mod common;
use common::TestRepo;
use std::process::{Command, Output};

fn berserk(t: &TestRepo, cwd: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_berserk"))
        .args(args)
        .current_dir(t.path(cwd))
        .env("GITBERSERKER_CONFIG_DIR", t.path(".git/berserk-config"))
        .env("GITBERSERKER_APP", t.path("no-such-app"))
        .output()
        .unwrap()
}

#[test]
fn staging_a_deleted_file_from_a_subfolder_stages_that_file() {
    let t = TestRepo::new("berserk-stage-deleted");
    t.write("old.rs", "root\n");
    t.write("src/old.rs", "inner\n");
    t.commit_all("first");
    t.write("old.rs", "root, changed\n");
    std::fs::remove_file(t.path("src/old.rs")).unwrap();

    let out = berserk(&t, "src", &["stage", "--path", "old.rs"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    let status = t.git(&["status", "--porcelain"]);
    assert!(status.lines().any(|l| l == "D  src/old.rs"), "{status}");
    assert!(status.lines().any(|l| l == " M old.rs"), "the file of that name at the root is left alone: {status}");

    let out = berserk(&t, "src", &["unstage", "--path", "./old.rs"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    assert!(t.git(&["status", "--porcelain"]).lines().any(|l| l == " D src/old.rs"));

    let out = berserk(&t, "src", &["stage", "--path", "../../outside.rs"]);
    assert!(!out.status.success(), "a path outside the repository is refused");
}

#[test]
fn a_proposed_message_too_long_for_the_app_is_refused() {
    let t = TestRepo::new("berserk-propose-long");
    t.write("a.txt", "a\n");
    t.commit_all("first");
    t.write(".git/long-message.txt", &"x".repeat(berserker_core::PROPOSAL_MAX_BYTES as usize + 1));
    let file = t.path(".git/long-message.txt");
    let out = berserk(&t, ".", &["propose-commit", "--file", &file.to_string_lossy()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stdout).contains("longer than 64 KiB"));
}
