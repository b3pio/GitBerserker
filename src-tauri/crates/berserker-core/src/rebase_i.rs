//! Interactive rebase without editors.
//!
//! The todo list is written by us and copied over git's own with `GIT_SEQUENCE_EDITOR=cp '<file>'`.
//! New messages (reword, squash) are applied with `exec git commit --amend -F <file>` lines, so git
//! never needs an editor and nothing waits for input.

use crate::error::{Error, Result};
use crate::log::{parse_log, Commit};
use crate::ops::OpOutcome;
use crate::repo::Repo;
use crate::undo::{self, WipScope};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Pick,
    Reword,
    Squash,
    Fixup,
    Drop,
    Edit,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub action: Action,
    pub sha: String,
    /// New message for reword, or the combined message of a squash group (set on the group's first step).
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RebasePlan {
    pub base: Option<String>,
    pub commits: Vec<CommitWithMessage>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitWithMessage {
    pub commit: Commit,
    pub message: String,
}

/// Commits from `base` (exclusive) to HEAD, oldest first. `base = None` rebases from the root.
pub fn plan(repo: &Repo, base: Option<&str>) -> Result<RebasePlan> {
    let range = match base {
        Some(b) => format!("{b}..HEAD"),
        None => "HEAD".to_string(),
    };
    let merges = repo.cmd().args(["rev-list", "--merges", "--count", &range]).read_only().quiet().run()?.line();
    if merges.trim() != "0" {
        return Err(Error::msg("the range contains merge commits; interactive rebase here keeps history linear, so pick a base after the last merge"));
    }
    let out = repo
        .cmd()
        .args(["log", "--reverse", "--topo-order", "--format=%x1e%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%cn%x1f%ce%x1f%ct%x1f%s%x1d%B", &range])
        .read_only()
        .quiet()
        .run()?;
    let text = out.text();
    let mut commits = Vec::new();
    for rec in text.split('\u{1e}').filter(|r| !r.trim().is_empty()) {
        let (head, body) = rec.split_once('\u{1d}').unwrap_or((rec, ""));
        if let Some(c) = parse_log(format!("\u{1e}{head}").as_bytes()).into_iter().next() {
            commits.push(CommitWithMessage { commit: c, message: body.trim_end().to_string() });
        }
    }
    Ok(RebasePlan { base: base.map(str::to_string), commits })
}

fn sh_quote(p: &std::path::Path) -> String {
    let s = p.display().to_string().replace('\\', "/");
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Builds the todo text. Message files are written to `dir`.
pub fn build_todo(steps: &[Step], dir: &std::path::Path) -> Result<String> {
    if steps.is_empty() {
        return Err(Error::msg("nothing to rebase"));
    }
    let first_kept = steps.iter().find(|s| s.action != Action::Drop);
    if let Some(f) = first_kept {
        if matches!(f.action, Action::Squash | Action::Fixup) {
            return Err(Error::msg("the first remaining commit cannot be squashed or fixed up into nothing"));
        }
    }
    let mut todo = String::new();
    let mut msg_no = 0;
    let mut write_msg = |msg: &str| -> Result<std::path::PathBuf> {
        msg_no += 1;
        let p = dir.join(format!("msg-{msg_no}.txt"));
        std::fs::write(&p, msg.as_bytes())?;
        Ok(p)
    };
    let mut i = 0;
    while i < steps.len() {
        let s = &steps[i];
        match s.action {
            Action::Drop => todo.push_str(&format!("drop {}\n", s.sha)),
            Action::Pick | Action::Reword | Action::Edit => {
                todo.push_str(&format!("{} {}\n", if s.action == Action::Edit { "edit" } else { "pick" }, s.sha));
                // Following squash/fixup steps (skipping drops) fold into this commit.
                let mut j = i + 1;
                let mut squashed = false;
                while j < steps.len() && matches!(steps[j].action, Action::Squash | Action::Fixup | Action::Drop) {
                    let t = &steps[j];
                    match t.action {
                        Action::Drop => todo.push_str(&format!("drop {}\n", t.sha)),
                        _ => {
                            todo.push_str(&format!("fixup {}\n", t.sha));
                            squashed |= t.action == Action::Squash;
                        }
                    }
                    j += 1;
                }
                let needs_message = s.action == Action::Reword || squashed;
                if needs_message {
                    let msg = s.message.as_deref().filter(|m| !m.trim().is_empty()).ok_or_else(|| Error::msg(format!("commit {} needs a message", &s.sha[..s.sha.len().min(10)])))?;
                    let file = write_msg(msg)?;
                    todo.push_str(&format!("exec git commit --amend --no-verify --allow-empty --cleanup=whitespace -F {}\n", sh_quote(&file)));
                }
                i = j;
                continue;
            }
            Action::Squash | Action::Fixup => unreachable!("handled with the preceding pick"),
        }
        i += 1;
    }
    Ok(todo)
}

pub fn run(repo: &Repo, base: Option<&str>, steps: &[Step]) -> Result<OpOutcome> {
    let current = plan(repo, base)?;
    let planned: Vec<&str> = current.commits.iter().map(|c| c.commit.sha.as_str()).collect();
    let mut given: Vec<&str> = steps.iter().map(|s| s.sha.as_str()).collect();
    given.sort_unstable();
    let mut expected = planned.clone();
    expected.sort_unstable();
    if given != expected {
        return Err(Error::msg("the branch changed since the rebase was planned; reopen the editor"));
    }
    let dir = repo.data_dir()?.join(format!("rebase-{}", undo::new_id()));
    std::fs::create_dir_all(&dir)?;
    let todo = build_todo(steps, &dir)?;
    let todo_path = dir.join("git-rebase-todo");
    std::fs::write(&todo_path, todo.as_bytes())?;
    let editor = format!("cp {}", sh_quote(&todo_path));
    let label = format!("Interactive rebase of {} commits", steps.len());
    let result = undo::journaled(repo, "rebase", &label, WipScope::None, || {
        // --autostash: uncommitted work is put aside and restored afterwards.
        let mut cmd = repo
            .cmd()
            .env("GIT_SEQUENCE_EDITOR", &editor)
            .args(["-c", "rebase.missingCommitsCheck=ignore", "-c", "rebase.abbreviateCommands=false", "rebase", "-i", "--autostash", "--no-autosquash", "--no-update-refs"]);
        cmd = match base {
            Some(b) => cmd.args(["--end-of-options", b]),
            None => cmd.arg("--root"),
        };
        // A stop at an `edit` step exits 0, so the repository state decides, not the exit code.
        let run = cmd.run();
        if repo.state() != crate::repo::RepoState::Clean {
            let conflicts = !crate::status::status(repo)?.conflicted.is_empty();
            return Ok(OpOutcome {
                conflicts,
                message: if conflicts { "Rebase stopped with conflicts".into() } else { "Rebase stopped for editing".into() },
            });
        }
        run.map(|_| OpOutcome { conflicts: false, message: "Rebase finished".into() })
    });
    // Message files are still needed while a rebase is stopped; keep the folder until it finishes.
    if repo.state() == crate::repo::RepoState::Clean {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(a: Action, sha: &str, msg: Option<&str>) -> Step {
        Step { action: a, sha: sha.into(), message: msg.map(str::to_string) }
    }

    #[test]
    fn todo_for_reword_squash_drop() {
        let dir = std::env::temp_dir().join(format!("gb-todo-{}", undo::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let steps = vec![
            step(Action::Pick, "aaa", None),
            step(Action::Reword, "bbb", Some("new b")),
            step(Action::Squash, "ccc", None),
            step(Action::Drop, "ddd", None),
            step(Action::Fixup, "eee", None),
            step(Action::Edit, "fff", None),
        ];
        // bbb is reworded and absorbs ccc (squash) and eee (fixup).
        let todo = build_todo(&steps, &dir).unwrap();
        let lines: Vec<&str> = todo.lines().collect();
        assert_eq!(lines[0], "pick aaa");
        assert_eq!(lines[1], "pick bbb");
        assert_eq!(lines[2], "fixup ccc");
        assert_eq!(lines[3], "drop ddd");
        assert_eq!(lines[4], "fixup eee");
        assert!(lines[5].starts_with("exec git commit --amend"));
        assert_eq!(lines[6], "edit fff");
        assert_eq!(std::fs::read_to_string(dir.join("msg-1.txt")).unwrap(), "new b");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn first_step_cannot_squash() {
        let dir = std::env::temp_dir();
        assert!(build_todo(&[step(Action::Squash, "a", None)], &dir).is_err());
        assert!(build_todo(&[step(Action::Drop, "a", None), step(Action::Fixup, "b", None)], &dir).is_err());
    }
}
