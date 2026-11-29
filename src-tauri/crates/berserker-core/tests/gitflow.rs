mod common;

use berserker_core::gitflow::{self, FinishOptions, FlowConfig, FlowKind};
use berserker_core::{undo, CancelToken};
use common::TestRepo;

fn undo_last(t: &TestRepo) {
    let id = undo::state(&t.repo).unwrap().undo_id.expect("something to undo");
    undo::undo(&t.repo, &id).unwrap();
}

fn flow_repo(name: &str) -> TestRepo {
    let t = TestRepo::new(name);
    t.write("a.txt", "1\n");
    t.commit_all("base");
    gitflow::init(&t.repo, &FlowConfig::default(), true).unwrap();
    t
}

fn cfg_get(t: &TestRepo, key: &str) -> Option<String> {
    t.repo.config_get(key).unwrap()
}

fn branch(t: &TestRepo) -> String {
    t.git(&["symbolic-ref", "--short", "HEAD"]).trim().to_string()
}

fn exists(t: &TestRepo, rev: &str) -> bool {
    t.git_ok(&["rev-parse", "--verify", "-q", rev])
}

fn parents(t: &TestRepo, rev: &str) -> usize {
    t.git(&["rev-list", "--parents", "-n1", rev]).split_whitespace().count() - 1
}

fn commit_file(t: &TestRepo, file: &str, content: &str, msg: &str) -> String {
    t.write(file, content);
    t.commit_all(msg)
}

#[test]
fn init_writes_git_flow_config_and_creates_develop() {
    let t = TestRepo::new("flow-init");
    t.write("a.txt", "1\n");
    t.commit_all("base");
    let before = gitflow::status(&t.repo).unwrap();
    assert!(!before.configured && !before.initialized);
    assert_eq!(before.config.master, "main", "suggests the branch that exists");

    gitflow::init(&t.repo, &FlowConfig::default(), true).unwrap();
    for (key, want) in [
        ("gitflow.branch.master", "main"),
        ("gitflow.branch.develop", "develop"),
        ("gitflow.prefix.feature", "feature/"),
        ("gitflow.prefix.bugfix", "bugfix/"),
        ("gitflow.prefix.release", "release/"),
        ("gitflow.prefix.hotfix", "hotfix/"),
        ("gitflow.prefix.support", "support/"),
        ("gitflow.prefix.versiontag", ""),
    ] {
        assert_eq!(cfg_get(&t, key).as_deref(), Some(want), "{key}");
    }
    assert_eq!(branch(&t), "develop");
    assert_eq!(t.git(&["rev-parse", "develop"]), t.git(&["rev-parse", "main"]));
    let st = gitflow::status(&t.repo).unwrap();
    assert!(st.configured && st.initialized && st.master_exists && st.develop_exists);

    undo_last(&t);
    assert_eq!(branch(&t), "main");
    assert!(!exists(&t, "refs/heads/develop"));
    let st = gitflow::status(&t.repo).unwrap();
    assert!(st.configured && !st.initialized && !st.develop_exists, "the keys stay, develop is gone");
}

#[test]
fn init_in_an_empty_repository_commits_nothing_of_the_users() {
    let t = TestRepo::new("flow-init-empty");
    t.write("staged.txt", "keep me\n");
    t.git(&["add", "staged.txt"]);
    gitflow::init(&t.repo, &FlowConfig::default(), true).unwrap();
    assert_eq!(t.git(&["log", "main", "--format=%s"]).trim(), "Initial commit");
    assert_eq!(branch(&t), "develop");
    assert_eq!(t.git(&["diff", "--cached", "--name-only"]).trim(), "staged.txt", "still staged, not committed");
}

#[test]
fn init_takes_develop_from_a_remote_that_has_it() {
    let t = TestRepo::new("flow-init-remote");
    t.write("a.txt", "1\n");
    t.commit_all("base");
    t.git(&["branch", "develop"]);
    t.git(&["update-ref", "refs/remotes/origin/develop", "develop"]);
    t.git(&["branch", "-D", "develop"]);
    gitflow::init(&t.repo, &FlowConfig::default(), false).unwrap();
    assert_eq!(branch(&t), "main", "checkout is optional");
    assert!(exists(&t, "refs/heads/develop"));
}

#[test]
fn init_refuses_bad_settings() {
    let t = TestRepo::new("flow-init-bad");
    t.write("a.txt", "1\n");
    t.commit_all("base");
    let bad = |edit: fn(&mut FlowConfig)| {
        let mut c = FlowConfig::default();
        edit(&mut c);
        gitflow::init(&t.repo, &c, true).unwrap_err().to_string()
    };
    assert!(bad(|c| c.develop = "main".into()).contains("different"));
    assert!(bad(|c| c.feature = String::new()).contains("feature"));
    assert!(bad(|c| c.release = "feature/".into()).contains("used twice"));
    assert!(bad(|c| c.hotfix = "bad prefix/".into()).contains("hotfix"));
    assert!(bad(|c| c.version_tag = "v..".into()).contains("version tag"));
    assert!(bad(|c| c.master = "trunk".into()).contains("does not exist"));
    assert!(cfg_get(&t, "gitflow.branch.master").is_none(), "nothing is written for a refused init");
}

#[test]
fn configure_only_writes_the_keys() {
    let t = flow_repo("flow-configure");
    let c = FlowConfig { version_tag: "v".into(), feature: "feat/".into(), ..Default::default() };
    gitflow::configure(&t.repo, &c).unwrap();
    assert_eq!(cfg_get(&t, "gitflow.prefix.feature").as_deref(), Some("feat/"));
    assert_eq!(cfg_get(&t, "gitflow.prefix.versiontag").as_deref(), Some("v"));
    assert_eq!(gitflow::status(&t.repo).unwrap().config, c);
    assert_eq!(branch(&t), "develop");
}

#[test]
fn feature_start_and_finish_always_make_a_merge_commit() {
    let t = flow_repo("flow-feature");
    let develop_before = t.head();
    let b = gitflow::start(&t.repo, FlowKind::Feature, "login", None).unwrap();
    assert_eq!(b, "feature/login");
    assert_eq!(branch(&t), "feature/login");
    assert_eq!(cfg_get(&t, "gitflow.branch.feature/login.base").as_deref(), Some("develop"));
    let tip = commit_file(&t, "login.txt", "l\n", "add login");

    let out = gitflow::finish(&t.repo, FlowKind::Feature, "login", &FinishOptions::default()).unwrap();
    assert!(!out.conflicts, "{}", out.message);
    assert_eq!(branch(&t), "develop");
    assert_eq!(parents(&t, "HEAD"), 2, "one commit on the branch still gets a merge commit");
    assert_eq!(t.git(&["rev-parse", "HEAD^2"]).trim(), tip);
    assert!(!exists(&t, "refs/heads/feature/login"));
    assert!(cfg_get(&t, "gitflow.branch.feature/login.base").is_none(), "the recorded base goes with the branch");

    undo_last(&t);
    assert_eq!(branch(&t), "feature/login");
    assert_eq!(t.head(), tip);
    assert_eq!(t.git(&["rev-parse", "develop"]).trim(), develop_before);
    assert_eq!(t.read("login.txt"), "l\n");
}

#[test]
fn feature_can_be_kept_after_finishing() {
    let t = flow_repo("flow-feature-keep");
    gitflow::start(&t.repo, FlowKind::Feature, "keep", None).unwrap();
    commit_file(&t, "k.txt", "k\n", "keep");
    gitflow::finish(&t.repo, FlowKind::Feature, "keep", &FinishOptions { delete_branch: false, ..Default::default() }).unwrap();
    assert!(exists(&t, "refs/heads/feature/keep"));
    assert!(t.exists("k.txt"));
}

#[test]
fn feature_started_from_another_branch_merges_back_into_it() {
    let t = flow_repo("flow-feature-base");
    gitflow::start(&t.repo, FlowKind::Release, "1.0", None).unwrap();
    gitflow::start(&t.repo, FlowKind::Feature, "on-release", Some("release/1.0")).unwrap();
    commit_file(&t, "r.txt", "r\n", "on release");
    let develop = t.git(&["rev-parse", "develop"]);
    gitflow::finish(&t.repo, FlowKind::Feature, "on-release", &FinishOptions::default()).unwrap();
    assert_eq!(branch(&t), "release/1.0");
    assert!(t.exists("r.txt"));
    assert_eq!(t.git(&["rev-parse", "develop"]), develop, "develop is untouched");
}

#[test]
fn feature_finish_can_rebase_first() {
    let t = flow_repo("flow-feature-rebase");
    gitflow::start(&t.repo, FlowKind::Feature, "re", None).unwrap();
    commit_file(&t, "f.txt", "f\n", "feature work");
    t.git(&["switch", "-q", "develop"]);
    let develop_tip = commit_file(&t, "d.txt", "d\n", "develop moved on");
    let out = gitflow::finish(&t.repo, FlowKind::Feature, "re", &FinishOptions { rebase: true, ..Default::default() }).unwrap();
    assert!(!out.conflicts, "{}", out.message);
    assert_eq!(branch(&t), "develop");
    assert_eq!(t.git(&["rev-parse", "HEAD^2~1"]).trim(), develop_tip, "the feature commit was replayed on develop's tip");
    assert!(t.exists("f.txt") && t.exists("d.txt"));
}

#[test]
fn release_finish_tags_production_and_merges_the_tag_back() {
    let t = flow_repo("flow-release");
    gitflow::configure(&t.repo, &FlowConfig { version_tag: "v".into(), ..Default::default() }).unwrap();
    let main_before = t.git(&["rev-parse", "main"]).trim().to_string();
    gitflow::start(&t.repo, FlowKind::Release, "1.0.0", None).unwrap();
    let bump = commit_file(&t, "version.txt", "1.0.0\n", "bump version");

    let opts = FinishOptions { tag_message: Some("Ship it".into()), ..Default::default() };
    let out = gitflow::finish(&t.repo, FlowKind::Release, "1.0.0", &opts).unwrap();
    assert!(!out.conflicts, "{}", out.message);
    assert_eq!(branch(&t), "develop");
    assert!(!exists(&t, "refs/heads/release/1.0.0"));
    assert_eq!(t.git(&["cat-file", "-t", "v1.0.0"]).trim(), "tag", "annotated");
    assert!(t.git(&["tag", "-n1", "v1.0.0"]).contains("Ship it"));
    let main_tip = t.git(&["rev-parse", "main"]).trim().to_string();
    assert_eq!(t.git(&["rev-parse", "v1.0.0^{commit}"]).trim(), main_tip);
    assert_eq!(parents(&t, "main"), 2);
    assert_eq!(t.git(&["rev-parse", "main^2"]).trim(), bump);
    assert_eq!(t.git(&["rev-parse", "main^1"]).trim(), main_before);
    assert!(t.git_ok(&["merge-base", "--is-ancestor", "v1.0.0", "develop"]), "develop got the tag, so describe finds it");
    assert!(t.exists("version.txt"));

    undo_last(&t);
    assert_eq!(branch(&t), "release/1.0.0");
    assert!(!exists(&t, "refs/tags/v1.0.0"));
    assert_eq!(t.git(&["rev-parse", "main"]).trim(), main_before);
    assert_eq!(t.head(), bump);
}

#[test]
fn release_without_a_tag_merges_the_branch_back() {
    let t = flow_repo("flow-release-notag");
    gitflow::start(&t.repo, FlowKind::Release, "2.0", None).unwrap();
    commit_file(&t, "v.txt", "2\n", "bump");
    gitflow::finish(&t.repo, FlowKind::Release, "2.0", &FinishOptions { tag: false, ..Default::default() }).unwrap();
    assert_eq!(t.git(&["tag"]).trim(), "");
    assert_eq!(parents(&t, "develop"), 2);
}

#[test]
fn only_one_release_or_hotfix_at_a_time_and_tags_must_be_free() {
    let t = flow_repo("flow-guards");
    gitflow::start(&t.repo, FlowKind::Release, "1.0", None).unwrap();
    let err = gitflow::start(&t.repo, FlowKind::Release, "1.1", None).unwrap_err().to_string();
    assert!(err.contains("existing release") && err.contains("release/1.0"), "{err}");
    t.git(&["switch", "-q", "develop"]);
    gitflow::start(&t.repo, FlowKind::Hotfix, "1.0.1", None).unwrap();
    assert!(gitflow::start(&t.repo, FlowKind::Hotfix, "1.0.2", None).unwrap_err().to_string().contains("existing hotfix"));
    gitflow::start(&t.repo, FlowKind::Feature, "a", Some("develop")).unwrap();
    gitflow::start(&t.repo, FlowKind::Feature, "b", Some("develop")).unwrap();
    assert!(gitflow::start(&t.repo, FlowKind::Feature, "b", None).unwrap_err().to_string().contains("already exists"));
    t.git(&["tag", "3.0"]);
    t.git(&["branch", "-D", "release/1.0", "hotfix/1.0.1"]);
    assert!(gitflow::start(&t.repo, FlowKind::Release, "3.0", None).unwrap_err().to_string().contains("tag"));
}

#[test]
fn hotfix_starts_from_production_and_lands_in_production_and_develop() {
    let t = flow_repo("flow-hotfix");
    gitflow::start(&t.repo, FlowKind::Release, "1.0", None).unwrap();
    commit_file(&t, "v.txt", "1\n", "bump");
    gitflow::finish(&t.repo, FlowKind::Release, "1.0", &FinishOptions::default()).unwrap();
    let main_tip = t.git(&["rev-parse", "main"]).trim().to_string();

    gitflow::start(&t.repo, FlowKind::Hotfix, "1.0.1", None).unwrap();
    assert_eq!(t.git(&["rev-parse", "HEAD"]).trim(), main_tip, "starts at production");
    assert_eq!(cfg_get(&t, "gitflow.branch.hotfix/1.0.1.base").as_deref(), Some("main"));
    commit_file(&t, "fix.txt", "fix\n", "urgent fix");
    gitflow::finish(&t.repo, FlowKind::Hotfix, "1.0.1", &FinishOptions::default()).unwrap();
    assert_eq!(branch(&t), "develop");
    assert!(t.exists("fix.txt"));
    assert!(t.git(&["show", "main:fix.txt"]).contains("fix"));
    assert!(t.git_ok(&["rev-parse", "--verify", "-q", "refs/tags/1.0.1"]));
    assert!(t.git_ok(&["merge-base", "--is-ancestor", "1.0.1", "develop"]));
}

#[test]
fn a_finish_that_stopped_on_conflicts_resumes_when_run_again() {
    let t = flow_repo("flow-resume");
    commit_file(&t, "c.txt", "base\n", "add c");
    t.git(&["switch", "-q", "main"]);
    t.git(&["merge", "-q", "--ff-only", "develop"]);
    commit_file(&t, "c.txt", "main edit\n", "direct edit on production");
    t.git(&["switch", "-q", "develop"]);
    gitflow::start(&t.repo, FlowKind::Release, "1.0", None).unwrap();
    commit_file(&t, "c.txt", "release edit\n", "bump");

    let out = gitflow::finish(&t.repo, FlowKind::Release, "1.0", &FinishOptions::default()).unwrap();
    assert!(out.conflicts);
    assert_eq!(branch(&t), "main");
    assert!(!exists(&t, "refs/tags/1.0"), "nothing is tagged before the merge is done");

    t.write("c.txt", "resolved\n");
    t.git(&["add", "c.txt"]);
    t.git(&["commit", "-q", "--no-edit"]);

    let out = gitflow::finish(&t.repo, FlowKind::Release, "1.0", &FinishOptions::default()).unwrap();
    assert!(!out.conflicts, "{}", out.message);
    assert_eq!(branch(&t), "develop");
    assert_eq!(parents(&t, "main"), 2, "the resolved merge was kept, not redone");
    assert_eq!(t.git(&["rev-parse", "1.0^{commit}"]), t.git(&["rev-parse", "main"]));
    assert!(t.git_ok(&["merge-base", "--is-ancestor", "1.0", "develop"]));
    assert!(!exists(&t, "refs/heads/release/1.0"));
    assert_eq!(t.git(&["show", "main:c.txt"]), "resolved\n");
}

#[test]
fn publish_pushes_and_tracks_the_branch() {
    let t = flow_repo("flow-publish");
    let remote = t.dir.parent().unwrap().join(format!("{} remote.git", t.dir.file_name().unwrap().to_string_lossy()));
    let remote_s = remote.display().to_string();
    assert!(gitflow::publish(&t.repo, FlowKind::Feature, "nothing", None, &CancelToken::new(), &mut |_| {}).is_err());

    t.git(&["init", "-q", "--bare", &remote_s]);
    t.git(&["remote", "add", "origin", &remote_s]);
    gitflow::start(&t.repo, FlowKind::Feature, "shared", None).unwrap();
    commit_file(&t, "s.txt", "s\n", "shared work");
    let st = gitflow::status(&t.repo).unwrap();
    assert!(!st.current.as_ref().unwrap().published);
    assert_eq!(st.remotes, vec!["origin".to_string()]);

    gitflow::publish(&t.repo, FlowKind::Feature, "shared", None, &CancelToken::new(), &mut |_| {}).unwrap();
    assert!(exists(&t, "refs/remotes/origin/feature/shared"));
    assert_eq!(cfg_get(&t, "branch.feature/shared.remote").as_deref(), Some("origin"));
    let st = gitflow::status(&t.repo).unwrap();
    assert!(st.current.as_ref().unwrap().published);
    let _ = std::fs::remove_dir_all(remote);
}

#[test]
fn status_lists_flow_branches_by_kind() {
    let t = flow_repo("flow-status");
    gitflow::start(&t.repo, FlowKind::Feature, "one", None).unwrap();
    t.git(&["switch", "-q", "develop"]);
    gitflow::start(&t.repo, FlowKind::Feature, "two", None).unwrap();
    t.git(&["switch", "-q", "develop"]);
    gitflow::start(&t.repo, FlowKind::Release, "1.0", None).unwrap();
    t.git(&["branch", "other"]);
    let st = gitflow::status(&t.repo).unwrap();
    let list: Vec<(FlowKind, &str)> = st.branches.iter().map(|b| (b.kind, b.name.as_str())).collect();
    assert_eq!(list, vec![(FlowKind::Feature, "one"), (FlowKind::Feature, "two"), (FlowKind::Release, "1.0")]);
    let cur = st.current.unwrap();
    assert_eq!((cur.kind, cur.name.as_str(), cur.branch.as_str()), (FlowKind::Release, "1.0", "release/1.0"));
    assert_eq!(st.branches[0].base.as_deref(), Some("develop"));
}

#[test]
fn flow_actions_need_an_initialized_repository() {
    let t = TestRepo::new("flow-uninit");
    t.write("a.txt", "1\n");
    t.commit_all("base");
    let err = gitflow::start(&t.repo, FlowKind::Feature, "x", None).unwrap_err().to_string();
    assert!(err.contains("not initialized"), "{err}");
    assert!(gitflow::finish(&t.repo, FlowKind::Feature, "x", &FinishOptions::default()).is_err());
}

#[test]
fn support_branches_need_a_base_and_are_not_finished() {
    let t = flow_repo("flow-support");
    assert!(gitflow::start(&t.repo, FlowKind::Support, "1.x", None).is_err());
    t.git(&["tag", "1.0.0", "main"]);
    assert_eq!(gitflow::start(&t.repo, FlowKind::Support, "1.x", Some("1.0.0")).unwrap(), "support/1.x");
    assert!(gitflow::finish(&t.repo, FlowKind::Support, "1.x", &FinishOptions::default()).unwrap_err().to_string().contains("never finished"));
}
