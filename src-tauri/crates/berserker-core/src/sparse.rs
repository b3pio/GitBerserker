//! Sparse checkout through `git sparse-checkout`: only the chosen folders (cone mode) or patterns are
//! written to the working tree.

use crate::bail;
use crate::error::Result;
use crate::repo::Repo;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SparseStatus {
    pub enabled: bool,
    /// Folders rather than gitignore-style patterns.
    pub cone: bool,
    pub patterns: Vec<String>,
}

fn flag(repo: &Repo, key: &str) -> Result<bool> {
    let out = repo.cmd().args(["config", "--type=bool", "--get", key]).ok_codes(&[0, 1, 128]).read_only().quiet().run()?;
    Ok(out.code == 0 && out.line() == "true")
}

pub fn status(repo: &Repo) -> Result<SparseStatus> {
    let enabled = flag(repo, "core.sparseCheckout")?;
    let cone = flag(repo, "core.sparseCheckoutCone")?;
    let patterns = if enabled {
        let out = repo.cmd().args(["sparse-checkout", "list"]).ok_codes(&[0, 128]).read_only().quiet().run()?;
        out.text().lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
    } else {
        Vec::new()
    };
    Ok(SparseStatus { enabled, cone, patterns })
}

fn clean(patterns: &[String], cone: bool) -> Result<Vec<String>> {
    let list: Vec<String> = patterns
        .iter()
        .map(|p| {
            let p = p.trim().replace('\\', "/");
            if cone {
                p.trim_matches('/').to_string()
            } else {
                p
            }
        })
        .filter(|p| !p.is_empty() && !p.starts_with('#'))
        .collect();
    if list.iter().any(|p| p.contains(['\n', '\r', '\0'])) {
        bail!("a pattern cannot span lines");
    }
    Ok(list)
}

/// Turns sparse checkout on (when it is off) and replaces the folders or patterns. In cone mode the files
/// directly in the repository root always stay.
pub fn set(repo: &Repo, patterns: &[String], cone: bool) -> Result<()> {
    let list = clean(patterns, cone)?;
    if list.is_empty() && !cone {
        bail!("give at least one pattern, or turn sparse checkout off");
    }
    let stdin = list.iter().map(|p| format!("{p}\n")).collect::<String>();
    repo.cmd().args(["sparse-checkout", "set", if cone { "--cone" } else { "--no-cone" }, "--stdin"]).stdin(stdin).run()?;
    Ok(())
}

/// Adds folders or patterns to the ones already checked out.
pub fn add(repo: &Repo, patterns: &[String]) -> Result<()> {
    let st = status(repo)?;
    if !st.enabled {
        bail!("sparse checkout is off; turn it on first");
    }
    let list = clean(patterns, st.cone)?;
    if list.is_empty() {
        bail!("give at least one folder or pattern");
    }
    let stdin = list.iter().map(|p| format!("{p}\n")).collect::<String>();
    repo.cmd().args(["sparse-checkout", "add", "--stdin"]).stdin(stdin).run()?;
    Ok(())
}

/// Writes every file back to the working tree and turns sparse checkout off.
pub fn disable(repo: &Repo) -> Result<()> {
    repo.cmd().args(["sparse-checkout", "disable"]).run()?;
    Ok(())
}

/// Applies the patterns again, for files that a merge or checkout brought back.
pub fn reapply(repo: &Repo) -> Result<()> {
    repo.cmd().args(["sparse-checkout", "reapply"]).run()?;
    Ok(())
}
