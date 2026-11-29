//! git-flow branching model.
//!
//! Settings live in the repository's own git config under the same `gitflow.*` keys git-flow (AVH) reads
//! and writes, so the command line tool and this app can work on one repository interchangeably. Finishing
//! follows git-flow: `--no-ff` merges, an annotated tag on the production branch for releases and hotfixes,
//! that tag merged back into develop, and every step is skipped when a previous attempt already did it, so
//! a finish that stopped on conflicts is resumed by running it again.

use crate::bail;
use crate::error::{Error, Result};
use crate::git::CancelToken;
use crate::ops::{self, OpOutcome, Progress, PushOptions};
use crate::repo::Repo;
use crate::undo::{self, WipScope};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FlowKind {
    Feature,
    Release,
    Hotfix,
    Support,
}

impl FlowKind {
    pub fn word(self) -> &'static str {
        match self {
            FlowKind::Feature => "feature",
            FlowKind::Release => "release",
            FlowKind::Hotfix => "hotfix",
            FlowKind::Support => "support",
        }
    }

    const ALL: [FlowKind; 4] = [FlowKind::Feature, FlowKind::Release, FlowKind::Hotfix, FlowKind::Support];
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct FlowConfig {
    pub master: String,
    pub develop: String,
    pub feature: String,
    /// git-flow (AVH) refuses a repository without this key; kept and written for that reason only.
    pub bugfix: String,
    pub release: String,
    pub hotfix: String,
    pub support: String,
    pub version_tag: String,
}

impl Default for FlowConfig {
    fn default() -> Self {
        FlowConfig {
            master: "main".into(),
            develop: "develop".into(),
            feature: "feature/".into(),
            bugfix: "bugfix/".into(),
            release: "release/".into(),
            hotfix: "hotfix/".into(),
            support: "support/".into(),
            version_tag: String::new(),
        }
    }
}

impl FlowConfig {
    pub fn prefix(&self, kind: FlowKind) -> &str {
        match kind {
            FlowKind::Feature => &self.feature,
            FlowKind::Release => &self.release,
            FlowKind::Hotfix => &self.hotfix,
            FlowKind::Support => &self.support,
        }
    }

    pub fn branch(&self, kind: FlowKind, name: &str) -> String {
        format!("{}{}", self.prefix(kind), name)
    }

    pub fn tag(&self, name: &str) -> String {
        format!("{}{}", self.version_tag, name)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowBranch {
    pub kind: FlowKind,
    /// Without the prefix.
    pub name: String,
    pub branch: String,
    pub current: bool,
    /// A remote-tracking branch of the same name exists.
    pub published: bool,
    /// Branch it was started from, when git-flow recorded one.
    pub base: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowStatus {
    /// The `gitflow.*` keys are present in the config.
    pub configured: bool,
    /// Configured and both long-lived branches exist.
    pub initialized: bool,
    /// Stored values; a suggestion where nothing is stored yet.
    pub config: FlowConfig,
    pub master_exists: bool,
    pub develop_exists: bool,
    pub has_commits: bool,
    pub branches: Vec<FlowBranch>,
    pub current: Option<FlowBranch>,
    pub remotes: Vec<String>,
}

struct Stored {
    config: FlowConfig,
    configured: bool,
    bases: HashMap<String, String>,
}

fn load(repo: &Repo) -> Result<Stored> {
    let out = repo.cmd().args(["config", "--get-regexp", "-z", r"^gitflow\."]).ok_codes(&[0, 1]).read_only().quiet().run()?;
    let mut map: HashMap<String, String> = HashMap::new();
    for rec in out.stdout.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let s = String::from_utf8_lossy(rec);
        let (k, v) = s.split_once('\n').unwrap_or((&s, ""));
        map.insert(k.to_string(), v.to_string());
    }
    let d = FlowConfig::default();
    let non_empty = |key: &str, default: &str| map.get(key).filter(|v| !v.is_empty()).cloned().unwrap_or_else(|| default.to_string());
    let present = |key: &str| map.get(key).map_or(false, |v| !v.is_empty());
    let configured = ["gitflow.branch.master", "gitflow.branch.develop", "gitflow.prefix.feature", "gitflow.prefix.release", "gitflow.prefix.hotfix"].iter().all(|k| present(k));
    let config = FlowConfig {
        master: non_empty("gitflow.branch.master", &d.master),
        develop: non_empty("gitflow.branch.develop", &d.develop),
        feature: non_empty("gitflow.prefix.feature", &d.feature),
        bugfix: non_empty("gitflow.prefix.bugfix", &d.bugfix),
        release: non_empty("gitflow.prefix.release", &d.release),
        hotfix: non_empty("gitflow.prefix.hotfix", &d.hotfix),
        support: non_empty("gitflow.prefix.support", &d.support),
        version_tag: map.get("gitflow.prefix.versiontag").cloned().unwrap_or_default(),
    };
    let bases = map
        .iter()
        .filter_map(|(k, v)| {
            let branch = k.strip_prefix("gitflow.branch.")?.strip_suffix(".base")?;
            Some((branch.to_string(), v.clone()))
        })
        .collect();
    Ok(Stored { config, configured, bases })
}

fn ref_names(repo: &Repo, namespace: &str) -> Result<Vec<String>> {
    let out = repo.cmd().args(["for-each-ref", "--format=%(refname)", namespace]).read_only().quiet().run()?;
    let prefix = format!("{namespace}/");
    Ok(out.text().lines().filter_map(|l| l.trim().strip_prefix(prefix.as_str()).map(str::to_string)).collect())
}

fn local_branches(repo: &Repo) -> Result<Vec<String>> {
    ref_names(repo, "refs/heads")
}

pub fn status(repo: &Repo) -> Result<FlowStatus> {
    let stored = load(repo)?;
    let head = repo.head()?;
    let locals = local_branches(repo)?;
    let remote_refs = ref_names(repo, "refs/remotes")?;
    let mut config = stored.config.clone();
    if !stored.configured && !locals.contains(&config.master) {
        if let Some(existing) = ["main", "master"].iter().find(|b| locals.iter().any(|l| l == *b)) {
            config.master = existing.to_string();
        } else if let Some(b) = head.branch.clone() {
            config.master = b;
        }
    }
    let master_exists = locals.contains(&config.master);
    let develop_exists = locals.contains(&config.develop);
    let initialized = stored.configured && master_exists && develop_exists && config.master != config.develop;
    let published = |branch: &str| remote_refs.iter().any(|r| r.split_once('/').map_or(false, |(_, b)| b == branch));
    let mut branches: Vec<FlowBranch> = Vec::new();
    for kind in FlowKind::ALL {
        let prefix = config.prefix(kind);
        for b in locals.iter().filter(|b| b.len() > prefix.len() && b.starts_with(prefix)) {
            if branches.iter().any(|x| &x.branch == b) {
                continue;
            }
            branches.push(FlowBranch {
                kind,
                name: b[prefix.len()..].to_string(),
                branch: b.clone(),
                current: head.branch.as_deref() == Some(b.as_str()),
                published: published(b),
                base: stored.bases.get(b).cloned(),
            });
        }
    }
    let current = branches.iter().find(|b| b.current).cloned();
    Ok(FlowStatus {
        configured: stored.configured,
        initialized,
        config,
        master_exists,
        develop_exists,
        has_commits: head.sha.is_some(),
        branches,
        current,
        remotes: remote_names(repo)?,
    })
}

fn remote_names(repo: &Repo) -> Result<Vec<String>> {
    let out = repo.cmd().arg("remote").read_only().quiet().run()?;
    Ok(out.text().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
}

fn ref_ok(repo: &Repo, refname: &str) -> Result<bool> {
    Ok(repo.cmd().args(["check-ref-format", refname]).ok_codes(&[0, 1, 128]).read_only().quiet().run()?.code == 0)
}

pub fn validate_config(repo: &Repo, c: &FlowConfig) -> Result<()> {
    let (master, develop) = (c.master.trim(), c.develop.trim());
    if master.is_empty() || develop.is_empty() {
        bail!("the production and develop branch names cannot be empty");
    }
    ops::validate_branch_name(repo, master)?;
    ops::validate_branch_name(repo, develop)?;
    if master == develop {
        bail!("the production and develop branches must be different");
    }
    let prefixes = [("feature", &c.feature), ("bugfix", &c.bugfix), ("release", &c.release), ("hotfix", &c.hotfix), ("support", &c.support)];
    for (what, p) in prefixes {
        if p.is_empty() || !ref_ok(repo, &format!("refs/heads/{p}x"))? {
            bail!("\"{p}\" is not a valid {what} branch prefix");
        }
    }
    for (i, (a, pa)) in prefixes.iter().enumerate() {
        if prefixes.iter().skip(i + 1).any(|(_, pb)| pa == pb) {
            bail!("the {a} prefix is used twice; every kind of branch needs its own prefix");
        }
    }
    if !c.version_tag.is_empty() && !ref_ok(repo, &format!("refs/tags/{}x", c.version_tag))? {
        bail!("\"{}\" is not a valid version tag prefix", c.version_tag);
    }
    Ok(())
}

fn write_config(repo: &Repo, c: &FlowConfig) -> Result<()> {
    for (key, value) in [
        ("gitflow.branch.master", c.master.trim()),
        ("gitflow.branch.develop", c.develop.trim()),
        ("gitflow.prefix.feature", &c.feature),
        ("gitflow.prefix.bugfix", &c.bugfix),
        ("gitflow.prefix.release", &c.release),
        ("gitflow.prefix.hotfix", &c.hotfix),
        ("gitflow.prefix.support", &c.support),
        ("gitflow.prefix.versiontag", &c.version_tag),
    ] {
        repo.cmd().args(["config", "--local", key, value]).run()?;
    }
    Ok(())
}

/// Stores the settings without touching any branch.
pub fn configure(repo: &Repo, c: &FlowConfig) -> Result<()> {
    validate_config(repo, c)?;
    write_config(repo, c)
}

/// Stores the settings and creates what is missing: the production branch in an empty repository (with an
/// empty first commit) and develop from it, or from `<remote>/develop` when a remote has it.
pub fn init(repo: &Repo, c: &FlowConfig, checkout_develop: bool) -> Result<()> {
    validate_config(repo, c)?;
    let (master, develop) = (c.master.trim().to_string(), c.develop.trim().to_string());
    undo::journaled(repo, "gitflow-init", "Initialize Gitflow", WipScope::None, || {
        let locals = local_branches(repo)?;
        if !locals.contains(&master) {
            if !locals.is_empty() || repo.head()?.sha.is_some() {
                bail!("branch \"{master}\" does not exist; choose an existing branch for production releases");
            }
            let empty = repo.empty_tree()?;
            let sha = repo.cmd().args(["commit-tree", "-m", "Initial commit", &empty]).run()?.line();
            repo.cmd().args(["update-ref", &format!("refs/heads/{master}"), &sha]).run()?;
            repo.cmd().args(["symbolic-ref", "HEAD", &format!("refs/heads/{master}")]).run()?;
        }
        if !local_branches(repo)?.contains(&develop) {
            let remote_develop = ref_names(repo, "refs/remotes")?
                .into_iter()
                .filter(|r| r.split_once('/').map_or(false, |(_, b)| b == develop))
                .min_by_key(|r| !r.starts_with("origin/"));
            match remote_develop {
                Some(r) => repo.cmd().args(["branch", "--", &develop, &r]).run()?,
                None => repo.cmd().args(["branch", "--no-track", "--", &develop, &master]).run()?,
            };
        }
        write_config(repo, c)?;
        if checkout_develop && repo.head()?.branch.as_deref() != Some(develop.as_str()) {
            repo.cmd().args(["switch", "--quiet", &develop]).run()?;
        }
        Ok(())
    })
}

fn require_initialized(repo: &Repo) -> Result<(FlowConfig, HashMap<String, String>)> {
    let stored = load(repo)?;
    let locals = local_branches(repo)?;
    if !stored.configured || !locals.contains(&stored.config.master) || !locals.contains(&stored.config.develop) {
        bail!("Gitflow is not initialized in this repository");
    }
    Ok((stored.config, stored.bases))
}

fn tag_exists(repo: &Repo, tag: &str) -> Result<bool> {
    Ok(repo.rev_parse(&format!("refs/tags/{tag}"))?.is_some())
}

fn branch_exists(repo: &Repo, branch: &str) -> Result<bool> {
    Ok(repo.rev_parse(&format!("refs/heads/{branch}"))?.is_some())
}

fn clean_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() {
        bail!("give the branch a name");
    }
    Ok(name)
}

/// Creates `<prefix><name>` from `base` and checks it out. Returns the branch name.
pub fn start(repo: &Repo, kind: FlowKind, name: &str, base: Option<&str>) -> Result<String> {
    let (cfg, _) = require_initialized(repo)?;
    let name = clean_name(name)?;
    let branch = cfg.branch(kind, name);
    ops::validate_branch_name(repo, &branch)?;
    if branch_exists(repo, &branch)? {
        bail!("branch \"{branch}\" already exists");
    }
    if matches!(kind, FlowKind::Release | FlowKind::Hotfix) {
        let prefix = cfg.prefix(kind);
        if let Some(open) = local_branches(repo)?.into_iter().find(|b| b.starts_with(prefix)) {
            bail!("there is an existing {} branch ({open}); finish that one first", kind.word());
        }
        let tag = cfg.tag(name);
        if tag_exists(repo, &tag)? {
            bail!("tag \"{tag}\" already exists; pick another name");
        }
    }
    let base = match (base.map(str::trim).filter(|b| !b.is_empty()), kind) {
        (Some(b), _) => b.to_string(),
        (None, FlowKind::Hotfix) => cfg.master.clone(),
        (None, FlowKind::Support) => bail!("a support branch needs a base, usually a release tag"),
        (None, _) => cfg.develop.clone(),
    };
    if repo.rev_parse(&format!("{base}^{{commit}}"))?.is_none() {
        bail!("cannot find \"{base}\" to start from");
    }
    let label = format!("Start {} {name}", kind.word());
    undo::journaled(repo, "gitflow-start", &label, WipScope::None, || {
        repo.cmd().args(["switch", "--quiet", "--no-track", "-c", &branch, &base]).run()?;
        if branch_exists(repo, &base)? {
            repo.cmd().args(["config", "--local", &format!("gitflow.branch.{branch}.base"), &base]).run()?;
        }
        Ok(branch.clone())
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FinishOptions {
    pub delete_branch: bool,
    /// Features only: rebase the branch onto its base before merging.
    pub rebase: bool,
    /// Releases and hotfixes: tag the production branch and merge that tag back into develop.
    pub tag: bool,
    pub tag_message: Option<String>,
}

impl Default for FinishOptions {
    fn default() -> Self {
        FinishOptions { delete_branch: true, rebase: false, tag: true, tag_message: None }
    }
}

fn is_merged(repo: &Repo, rev: &str, into: &str) -> Result<bool> {
    let out = repo.cmd().args(["merge-base", "--is-ancestor", rev, into]).ok_codes(&[0, 1]).read_only().quiet().run()?;
    Ok(out.code == 0)
}

fn switch_to(repo: &Repo, branch: &str) -> Result<()> {
    if repo.head()?.branch.as_deref() != Some(branch) {
        repo.cmd().args(["switch", "--quiet", branch]).run()?;
    }
    Ok(())
}

/// `Some(outcome)` when the merge stopped on conflicts.
fn merge_into(repo: &Repo, target: &str, source: &str) -> Result<Option<OpOutcome>> {
    switch_to(repo, target)?;
    if is_merged(repo, source, target)? {
        return Ok(None);
    }
    match repo.cmd().args(["merge", "--no-ff", "--no-edit", "--end-of-options", source]).run() {
        Ok(_) => Ok(None),
        Err(e) => ops::conflicted_outcome(repo, e, &format!("Merging {source} into {target}")).map(Some),
    }
}

fn delete_finished(repo: &Repo, branch: &str) -> Result<()> {
    repo.cmd().args(["branch", "-d", "--", branch]).run()?;
    repo.cmd().args(["config", "--local", "--remove-section", &format!("gitflow.branch.{branch}")]).ok_codes(&[0, 1, 128]).quiet().run()?;
    Ok(())
}

pub fn finish(repo: &Repo, kind: FlowKind, name: &str, o: &FinishOptions) -> Result<OpOutcome> {
    if kind == FlowKind::Support {
        bail!("support branches are long-lived and are never finished");
    }
    let (cfg, bases) = require_initialized(repo)?;
    let name = clean_name(name)?;
    let branch = cfg.branch(kind, name);
    if !branch_exists(repo, &branch)? {
        bail!("branch \"{branch}\" does not exist");
    }
    let label = format!("Finish {} {name}", kind.word());
    undo::journaled(repo, "gitflow-finish", &label, WipScope::None, || {
        let done = || OpOutcome { conflicts: false, message: label.clone() };
        if kind == FlowKind::Feature {
            let target = bases.get(&branch).filter(|b| branch_exists(repo, b).unwrap_or(false)).cloned().unwrap_or_else(|| cfg.develop.clone());
            if o.rebase {
                switch_to(repo, &branch)?;
                if let Err(e) = repo.cmd().args(["rebase", "--autostash", "--end-of-options", &target]).run() {
                    return ops::conflicted_outcome(repo, e, "Rebase");
                }
            }
            if let Some(stopped) = merge_into(repo, &target, &branch)? {
                return Ok(stopped);
            }
        } else {
            if let Some(stopped) = merge_into(repo, &cfg.master, &branch)? {
                return Ok(stopped);
            }
            let back = if o.tag {
                let tag = cfg.tag(name);
                if !tag_exists(repo, &tag)? {
                    let default_message = format!("{}{name}", if kind == FlowKind::Release { "Release " } else { "Hotfix " });
                    let message = o.tag_message.as_deref().map(str::trim).filter(|m| !m.is_empty()).unwrap_or(&default_message);
                    repo.cmd().args(["tag", "-a", "-m", message, "--", &tag, &cfg.master]).run()?;
                }
                tag
            } else {
                branch.clone()
            };
            if let Some(stopped) = merge_into(repo, &cfg.develop, &back)? {
                return Ok(stopped);
            }
        }
        if o.delete_branch {
            delete_finished(repo, &branch)?;
        }
        Ok(done())
    })
}

fn pick_remote(repo: &Repo, wanted: Option<&str>) -> Result<String> {
    if let Some(r) = wanted.map(str::trim).filter(|r| !r.is_empty()) {
        return Ok(r.to_string());
    }
    let names = remote_names(repo)?;
    match names.len() {
        0 => Err(Error::msg("this repository has no remote to publish to")),
        1 => Ok(names[0].clone()),
        _ => names.iter().find(|n| *n == "origin").cloned().ok_or_else(|| Error::msg("pick a remote to publish to")),
    }
}

/// Pushes the branch and makes it track the remote copy.
pub fn publish(repo: &Repo, kind: FlowKind, name: &str, remote: Option<&str>, cancel: &CancelToken, on: &mut dyn FnMut(Progress)) -> Result<()> {
    let (cfg, _) = require_initialized(repo)?;
    let branch = cfg.branch(kind, clean_name(name)?);
    if !branch_exists(repo, &branch)? {
        bail!("branch \"{branch}\" does not exist");
    }
    let remote = pick_remote(repo, remote)?;
    ops::push(repo, &PushOptions { remote, source: branch, set_upstream: true, ..Default::default() }, cancel, on)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_and_tag_names() {
        let c = FlowConfig { version_tag: "v".into(), ..Default::default() };
        assert_eq!(c.branch(FlowKind::Release, "1.2.0"), "release/1.2.0");
        assert_eq!(c.tag("1.2.0"), "v1.2.0");
        assert_eq!(c.prefix(FlowKind::Hotfix), "hotfix/");
    }

    #[test]
    fn serde_names() {
        assert_eq!(serde_json::to_string(&FlowKind::Hotfix).unwrap(), "\"hotfix\"");
        let c: FlowConfig = serde_json::from_str(r#"{"master":"trunk","versionTag":"v"}"#).unwrap();
        assert_eq!(c.master, "trunk");
        assert_eq!(c.develop, "develop");
        assert_eq!(c.version_tag, "v");
        let o: FinishOptions = serde_json::from_str("{}").unwrap();
        assert!(o.delete_branch && o.tag && !o.rebase);
    }
}
