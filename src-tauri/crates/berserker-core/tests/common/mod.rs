#![allow(dead_code)]

use berserker_core::{Git, Repo};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

pub fn git() -> Arc<Git> {
    static GIT: OnceLock<Arc<Git>> = OnceLock::new();
    GIT.get_or_init(|| Arc::new(Git::locate(None).expect("git on PATH"))).clone()
}

pub struct TestRepo {
    pub dir: PathBuf,
    pub repo: Repo,
}

/// Brackets and spaces on purpose: real paths often have them.
fn base_dir() -> PathBuf {
    std::env::temp_dir().join("gb tests [x]")
}

impl TestRepo {
    pub fn new(name: &str) -> TestRepo {
        let id = format!(
            "{}-{}",
            name,
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        );
        let dir = base_dir().join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let g = git();
        g.command(&dir).args(["init", "-q", "-b", "main"]).run().unwrap();
        let repo = Repo::open(g, &dir).unwrap();
        for (k, v) in [
            ("user.name", "Test User"),
            ("user.email", "test@example.com"),
            ("core.autocrlf", "false"),
            ("commit.gpgsign", "false"),
            ("tag.gpgsign", "false"),
            ("core.hooksPath", "no-hooks"),
        ] {
            repo.cmd().args(["config", k, v]).run().unwrap();
        }
        TestRepo { dir, repo }
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.dir.join(rel)
    }

    pub fn write(&self, rel: &str, content: &str) {
        let p = self.path(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(p, content).unwrap();
    }

    pub fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.path(rel)).unwrap()
    }

    pub fn exists(&self, rel: &str) -> bool {
        self.path(rel).exists()
    }

    pub fn git(&self, args: &[&str]) -> String {
        self.repo.cmd().args(args).run().unwrap_or_else(|e| panic!("git {args:?}: {e}")).text()
    }

    pub fn git_ok(&self, args: &[&str]) -> bool {
        self.repo.cmd().args(args).run().is_ok()
    }

    pub fn commit_all(&self, msg: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", msg]);
        self.head()
    }

    pub fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"]).trim().to_string()
    }

    /// Content of `path` in the index.
    pub fn staged(&self, rel: &str) -> String {
        self.git(&["show", &format!(":{rel}")])
    }

    pub fn dir_path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for TestRepo {
    fn drop(&mut self) {
        if std::env::var_os("GB_KEEP_TEST_REPOS").is_none() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}
