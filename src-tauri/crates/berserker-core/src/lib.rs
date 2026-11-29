//! GitBerserker engine. Every git operation goes through the git CLI (`git.rs`); nothing here talks to
//! the network except the git commands the user starts (fetch, pull, push, clone).

pub mod asar;
pub mod compose;
pub mod config;
pub mod conflict;
pub mod diff;
pub mod encoding;
pub mod error;
pub mod files;
pub mod git;
pub mod gitflow;
pub mod graph;
pub mod history;
pub mod host_env;
pub mod hosting;
pub mod lfs;
pub mod log;
pub mod ops;
pub mod patch;
pub mod predict;
pub mod rebase_i;
pub mod refs;
pub mod repo;
pub mod signing;
pub mod sparse;
pub mod stage;
pub mod status;
pub mod submodule;
pub mod theme_file;
pub mod themes;
pub mod undo;
pub mod workspace;
pub mod worktree;

pub use error::{Error, Result};
pub use git::{CancelToken, Git};
pub use repo::Repo;

/// The longest commit message `berserk propose-commit` hands to the app, in bytes; both sides check it.
pub const PROPOSAL_MAX_BYTES: u64 = 64 * 1024;
