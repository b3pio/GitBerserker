use crate::settings::{self, Settings};
use crate::state::{ApiError, ApiResult, AppState};
use crate::{alerts, compare_tools, tools};
use berserker_core::config::{self, ConfigEntry, ConfigScope};
use berserker_core::git::{CommandRecord, GitInfo};
use berserker_core::graph::GraphLayout;
use berserker_core::log::{Commit, LogQuery};
use berserker_core::ops::{self, Progress};
use berserker_core::refs::{RefInfo, RemoteInfo, StashInfo};
use berserker_core::repo::{HeadInfo, RepoInfo};
use berserker_core::{compose, conflict, diff, files, graph, history, log, patch, predict, rebase_i, refs, signing, stage, status, submodule, undo, workspace, worktree, CancelToken, Repo};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

pub(crate) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> ApiResult<T> + Send + 'static) -> ApiResult<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| ApiError::msg(e.to_string()))?
}

pub(crate) fn st(app: &AppHandle) -> State<'_, AppState> {
    app.state::<AppState>()
}

pub(crate) fn with_repo<T: Send + 'static>(app: &AppHandle, repo: &str, f: impl FnOnce(&Repo) -> berserker_core::Result<T> + Send + 'static) -> impl std::future::Future<Output = ApiResult<T>> {
    let r = st(app).repo(repo);
    async move {
        let r = r?;
        blocking(move || f(&r).map_err(Into::into)).await
    }
}

// ---------------------------------------------------------------- app

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub git: Option<GitInfo>,
    pub git_error: Option<String>,
    pub version: String,
    pub config_dir: String,
}

#[tauri::command]
pub async fn app_info(app: AppHandle) -> ApiResult<AppInfo> {
    let s = st(&app);
    let git = s.git().ok().map(|g| g.info.clone());
    let git_error = s.git_error.read().unwrap().clone();
    let config_dir = s.config_dir.display().to_string();
    Ok(AppInfo { git, git_error, version: app.package_info().version.to_string(), config_dir })
}

/// Tells the UI the settings it holds are out of date (opening a repository, for one, changes the tab list).
fn publish_settings(app: &AppHandle) {
    let _ = app.emit("settings-changed", st(app).settings_snapshot());
}

/// Edits a copy of the settings; only when that worked is the copy kept, saved and announced.
pub(crate) fn commit_settings(app: &AppHandle, edit: impl FnOnce(&mut Settings) -> Result<(), String>) -> ApiResult<Settings> {
    let state = st(app);
    let (next, git_changed, sync) = {
        let mut current = state.settings.write().unwrap();
        let mut draft = current.clone();
        edit(&mut draft).map_err(ApiError::msg)?;
        draft.sanitize();
        settings::save(&state.config_dir, &draft)?;
        let git_changed = current.git_path != draft.git_path;
        let values = draft.global_sync_values();
        let sync = (draft.gitconfig.sync && (!current.gitconfig.sync || current.global_sync_values() != values)).then_some(values);
        *current = draft.clone();
        (draft, git_changed, sync)
    };
    if git_changed {
        state.reset_git();
    } else {
        state.apply_git_overrides();
    }
    if let Some(values) = sync {
        sync_global_gitconfig(app, values);
    }
    let _ = app.emit("settings-changed", &next);
    Ok(next)
}

/// Writes the profile's values into the global git config, off the UI thread. Failures show in the
/// command log, where every git command lands.
fn sync_global_gitconfig(app: &AppHandle, values: Vec<(String, String)>) {
    let Ok(git) = st(app).git() else { return };
    std::thread::spawn(move || {
        let cwd = std::env::temp_dir();
        let current = config::get(&git, &cwd, &values.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()).unwrap_or_default();
        for (key, value) in values {
            let global = current.get(&key).and_then(|e| e.iter().rev().find(|x| x.scope == "global")).map(|x| x.value.clone());
            if global.as_deref() != Some(value.as_str()) {
                let _ = config::set(&git, &cwd, ConfigScope::Global, &key, &value);
            }
        }
    });
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings_snapshot()
}

/// Replaces every setting. `settings_patch` is the safe way to change one: this overwrites whatever the
/// backend changed (tabs, recent repositories) since the caller last read.
#[tauri::command]
pub fn save_settings(app: AppHandle, settings: Settings) -> ApiResult<()> {
    commit_settings(&app, |s| {
        *s = settings;
        Ok(())
    })
    .map(|_| ())
}

/// Merges `patch` (a JSON object; nested objects merge, `null` resets, lists are replaced) into one scope.
/// `repo` names the repository for the `repo` scope.
#[tauri::command]
pub fn settings_patch(app: AppHandle, scope: settings::Scope, repo: Option<String>, patch: serde_json::Value) -> ApiResult<Settings> {
    commit_settings(&app, |s| s.apply_patch(scope, repo.as_deref(), &patch))
}

#[tauri::command]
pub fn profile_op(app: AppHandle, op: settings::ProfileOp) -> ApiResult<Settings> {
    commit_settings(&app, |s| {
        s.apply_profile_op(op)?;
        tools::adopt_installed(s, None);
        Ok(())
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsDefaults {
    pub settings: Settings,
    pub profile: settings::Profile,
    pub repo: settings::RepoSettings,
}

/// What a setting has when nobody changed it; the registry in the UI reads its defaults from here.
#[tauri::command]
pub fn settings_defaults() -> SettingsDefaults {
    let mut settings = Settings::default();
    settings.sanitize();
    let profile = settings.profile().clone();
    SettingsDefaults { settings, profile, repo: settings::RepoSettings::default() }
}

#[tauri::command]
pub fn oplog(state: State<'_, AppState>) -> Vec<CommandRecord> {
    state.oplog.lock().unwrap().iter().cloned().collect()
}

#[tauri::command]
pub fn oplog_clear(state: State<'_, AppState>) {
    state.oplog.lock().unwrap().clear();
}

/// Shows `path`, or `rel` (a repository path) inside it, in the file manager.
#[tauri::command]
pub fn reveal_path(path: String, rel: Option<String>) -> ApiResult<()> {
    let base = tools::join_rel(&path, None);
    let wanted = tools::join_rel(&path, rel.as_deref());
    // A deleted file shows the folder it was in.
    let target = wanted.ancestors().take_while(|p| p.starts_with(&base)).find(|p| p.exists()).ok_or_else(|| ApiError::msg(format!("{} does not exist", wanted.display())))?;
    tools::reveal(&target.to_string_lossy()).map_err(ApiError::msg)
}

/// Opens the profile's external terminal in `path`.
#[tauri::command]
pub fn open_terminal(state: State<'_, AppState>, path: String) -> ApiResult<()> {
    let chosen = state.settings.read().unwrap().profile().tools.clone();
    let git = state.git().ok();
    tools::open_terminal(&chosen, &path, git.as_ref().map(|g| g.exe())).map_err(ApiError::msg)
}

/// Opens the profile's external editor on `path` (relative to `repo`), or on the repository folder.
#[tauri::command]
pub fn open_in_editor(state: State<'_, AppState>, repo: String, path: Option<String>) -> ApiResult<()> {
    let chosen = state.settings.read().unwrap().profile().tools.clone();
    let file = path.map(|p| berserker_core::repo::normalize(&std::path::Path::new(&repo).join(p).to_string_lossy()).display().to_string());
    tools::open_editor(&chosen, &repo, file.as_deref()).map_err(ApiError::msg)
}

/// Opens the profile's merge tool on a conflicted file and waits for it to close; a saved resolution is staged.
#[tauri::command]
pub async fn external_merge(app: AppHandle, repo: String, path: String) -> ApiResult<compare_tools::MergeOutcome> {
    let chosen = st(&app).settings.read().unwrap().profile().tools.clone();
    let r = st(&app).repo(&repo)?;
    blocking(move || compare_tools::merge(&r, &chosen, &path).map_err(ApiError::msg)).await
}

/// Opens the profile's diff tool on one file, `left` against `right`.
#[tauri::command]
pub async fn external_diff(app: AppHandle, repo: String, path: String, old_path: Option<String>, left: compare_tools::Side, right: compare_tools::Side) -> ApiResult<()> {
    let chosen = st(&app).settings.read().unwrap().profile().tools.clone();
    let r = st(&app).repo(&repo)?;
    blocking(move || compare_tools::diff(&r, &chosen, &path, old_path.as_deref(), &left, &right).map_err(ApiError::msg)).await
}

#[tauri::command]
pub async fn tools_detect(app: AppHandle) -> ApiResult<tools::DetectedTools> {
    let git = st(&app).git().ok();
    blocking(move || Ok(tools::detect(git.as_ref().map(|g| g.exe())))).await
}

/// Applies the window zoom from the settings (they are saved separately, through `settings_patch`).
#[tauri::command]
pub fn apply_zoom(app: AppHandle) -> ApiResult<()> {
    let zoom = st(&app).settings.read().unwrap().ui.zoom;
    if let Some(w) = app.get_webview_window("main") {
        w.set_zoom(zoom).map_err(|e| ApiError::msg(e.to_string()))?;
    }
    Ok(())
}

/// `force` also notifies while the window is in front; the Preferences test button uses it.
#[tauri::command]
pub fn notify_desktop(app: AppHandle, title: String, body: String, force: bool) {
    alerts::desktop(&app, &title, &body, force);
}

// ---------------------------------------------------------------- git config

fn config_dir_for(app: &AppHandle, repo: Option<&str>) -> ApiResult<std::path::PathBuf> {
    match repo {
        Some(r) => Ok(st(app).repo(r)?.workdir),
        None => Ok(std::env::temp_dir()),
    }
}

/// Every scope's value for each key, lowest precedence first, so the UI can show which one wins.
/// Without a repository only system and global values exist.
#[tauri::command]
pub async fn git_config_get(app: AppHandle, repo: Option<String>, keys: Vec<String>) -> ApiResult<BTreeMap<String, Vec<ConfigEntry>>> {
    let git = st(&app).git()?;
    let cwd = config_dir_for(&app, repo.as_deref())?;
    blocking(move || config::get(&git, &cwd, &keys).map_err(Into::into)).await
}

/// Writes `key` at `scope`, or removes it when `value` is `None`.
#[tauri::command]
pub async fn git_config_set(app: AppHandle, repo: Option<String>, scope: ConfigScope, key: String, value: Option<String>) -> ApiResult<()> {
    if repo.is_none() && matches!(scope, ConfigScope::Local | ConfigScope::Worktree) {
        return Err(ApiError::msg("that scope belongs to a repository"));
    }
    let git = st(&app).git()?;
    let cwd = config_dir_for(&app, repo.as_deref())?;
    blocking(move || {
        let done = match value {
            Some(v) => config::set(&git, &cwd, scope, &key, &v),
            None => config::unset(&git, &cwd, scope, &key),
        };
        done.map_err(Into::into)
    })
    .await
}

// ---------------------------------------------------------------- signing and keys

/// The profile's GPG program, else the gpg git would use.
fn gpg_program(app: &AppHandle) -> String {
    let chosen = st(app).settings.read().unwrap().profile().signing.gpg_program.trim().to_string();
    if !chosen.is_empty() {
        return chosen;
    }
    let git = st(app).git().ok();
    signing::find_gpg(git.as_ref().map(|g| g.exe()))
}

#[tauri::command]
pub async fn gpg_keys(app: AppHandle) -> ApiResult<Vec<signing::GpgKey>> {
    let program = gpg_program(&app);
    blocking(move || signing::gpg_keys(&program).map_err(Into::into)).await
}

#[tauri::command]
pub async fn gpg_public_key(app: AppHandle, key: String) -> ApiResult<String> {
    let program = gpg_program(&app);
    blocking(move || signing::gpg_public_key(&program, &key).map_err(Into::into)).await
}

/// Makes a key for the active profile's author and makes it the profile's OpenPGP signing key.
#[tauri::command]
pub async fn gpg_generate(app: AppHandle) -> ApiResult<signing::GpgKey> {
    let program = gpg_program(&app);
    let (name, email, id) = {
        let state = st(&app);
        let s = state.settings.read().unwrap();
        let p = s.profile();
        (p.user_name.clone(), p.user_email.clone(), p.id.clone())
    };
    let key = blocking(move || signing::gpg_generate(&program, &name, &email).map_err(Into::into)).await?;
    let chosen = key.id.clone();
    commit_settings(&app, |s| s.apply_profile_op(settings::ProfileOp::Update { id, name: None, user_name: None, user_email: None, signing_key: Some(chosen) }))?;
    Ok(key)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewSshKey {
    pub path: String,
    pub public_key: String,
}

#[tauri::command]
pub async fn ssh_keygen(app: AppHandle, path: String, comment: String, passphrase: String) -> ApiResult<NewSshKey> {
    let git = st(&app).git().ok();
    let path = signing::expand_home(&path);
    blocking(move || {
        let public_key = signing::ssh_keygen(git.as_ref().map(|g| g.exe()), &path, &comment, &passphrase)?;
        Ok(NewSshKey { path: path.display().to_string(), public_key })
    })
    .await
}

#[tauri::command]
pub async fn ssh_public_key(path: String) -> ApiResult<String> {
    blocking(move || signing::ssh_public_key(&signing::expand_home(&path)).map_err(Into::into)).await
}

#[tauri::command]
pub async fn commit_template_get(app: AppHandle, repo: String) -> ApiResult<Option<String>> {
    with_repo(&app, &repo, ops::commit_template).await
}

#[tauri::command]
pub async fn commit_template_set(app: AppHandle, repo: String, text: String) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::set_commit_template(r, &text)).await
}

// ---------------------------------------------------------------- repositories

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedRepo {
    pub key: String,
    pub info: RepoInfo,
}

#[tauri::command]
pub async fn repo_open(app: AppHandle, path: String) -> ApiResult<OpenedRepo> {
    let git = st(&app).git()?;
    let (key, repo, info) = blocking(move || {
        let repo = Repo::open(git, std::path::Path::new(&path))?;
        let info = repo.info()?;
        Ok((repo.workdir.display().to_string(), repo, info))
    })
    .await?;
    let s = st(&app);
    s.repos.lock().unwrap().insert(key.clone(), repo.clone());
    {
        let mut settings = s.settings.write().unwrap();
        settings::remember_repo(&mut settings, &key);
        settings.ensure_repo(&key);
        if !settings.open_tabs.iter().any(|t| t.eq_ignore_ascii_case(&key)) {
            settings.open_tabs.push(key.clone());
        }
        settings.active_tab = Some(key.clone());
        let _ = settings::save(&s.config_dir, &settings);
    }
    publish_settings(&app);
    if !s.watchers.lock().unwrap().contains_key(&key) {
        match crate::watch::start(app.clone(), key.clone(), repo.clone()) {
            Ok(w) => {
                s.watchers.lock().unwrap().insert(key.clone(), w);
            }
            Err(e) => eprintln!("watcher failed for {key}: {e}"),
        }
    }
    Ok(OpenedRepo { key, info })
}

#[tauri::command]
pub fn repo_close(app: AppHandle, key: String) -> ApiResult<()> {
    let state = st(&app);
    state.watchers.lock().unwrap().remove(&key);
    state.repos.lock().unwrap().remove(&key);
    {
        let mut s = state.settings.write().unwrap();
        s.open_tabs.retain(|t| t != &key);
        if s.active_tab.as_deref() == Some(key.as_str()) {
            s.active_tab = s.open_tabs.first().cloned();
        }
        settings::save(&state.config_dir, &s)?;
    }
    publish_settings(&app);
    Ok(())
}

#[tauri::command]
pub fn set_active_tab(app: AppHandle, key: Option<String>) -> ApiResult<()> {
    let state = st(&app);
    {
        let mut s = state.settings.write().unwrap();
        s.active_tab = key;
        settings::save(&state.config_dir, &s)?;
    }
    publish_settings(&app);
    Ok(())
}

#[tauri::command]
pub async fn repo_info(app: AppHandle, repo: String) -> ApiResult<RepoInfo> {
    with_repo(&app, &repo, |r| r.info()).await
}

#[tauri::command]
pub async fn repo_init(app: AppHandle, path: String, branch: Option<String>) -> ApiResult<OpenedRepo> {
    let git = st(&app).git()?;
    let p = path.clone();
    blocking(move || ops::init(&git, std::path::Path::new(&p), branch.as_deref().unwrap_or("main")).map_err(Into::into)).await?;
    repo_open(app, path).await
}

// ---------------------------------------------------------------- reading

#[tauri::command]
pub async fn get_status(app: AppHandle, repo: String) -> ApiResult<status::Status> {
    with_repo(&app, &repo, status::status).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefsPayload {
    pub head: HeadInfo,
    pub refs: Vec<RefInfo>,
    pub stashes: Vec<StashInfo>,
    pub remotes: Vec<RemoteInfo>,
    pub worktrees: Vec<worktree::Worktree>,
    pub state: berserker_core::repo::RepoState,
}

#[tauri::command]
pub async fn get_refs(app: AppHandle, repo: String) -> ApiResult<RefsPayload> {
    with_repo(&app, &repo, |r| {
        Ok(RefsPayload {
            head: r.head()?,
            refs: refs::list_refs(r)?,
            stashes: refs::list_stashes(r)?,
            remotes: refs::list_remotes(r)?,
            worktrees: worktree::list(r).unwrap_or_default(),
            state: r.state(),
        })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphPayload {
    pub commits: Vec<Commit>,
    pub stashes: Vec<StashInfo>,
    pub layout: GraphLayout,
    pub has_more: bool,
    pub head: Option<String>,
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn get_graph(app: AppHandle, repo: String, limit: usize, wip: bool, remotes: bool, tags: bool, stashes: bool, hidden: Option<Vec<String>>, solo: Option<Vec<String>>) -> ApiResult<GraphPayload> {
    with_repo(&app, &repo, move |r| {
        let q = LogQuery { limit, include_remotes: remotes, include_tags: tags, hidden: hidden.unwrap_or_default(), solo: solo.unwrap_or_default(), ..Default::default() };
        let (commits, has_more) = log::log(r, &q)?;
        let stash_list = if stashes { refs::list_stashes(r)? } else { Vec::new() };
        let head = r.head()?.sha;
        let wip_parent = if wip { head.clone() } else { None };
        let layout = graph::layout(&commits, &stash_list, wip_parent.as_deref());
        Ok(GraphPayload { commits, stashes: stash_list, layout, has_more, head })
    })
    .await
}

#[tauri::command]
pub async fn search_commits(app: AppHandle, repo: String, query: String, kind: String, limit: usize) -> ApiResult<Vec<Commit>> {
    with_repo(&app, &repo, move |r| {
        let mut q = LogQuery { limit, include_remotes: true, include_tags: true, ..Default::default() };
        match kind.as_str() {
            "author" => q.author = Some(query),
            "content" => q.pickaxe = Some(query),
            "file" => q.paths = vec![query],
            "sha" => {
                let out = r.cmd().args(["log", "-1", "--format=%H", "--end-of-options", &query, "--"]).ok_codes(&[0, 128]).read_only().quiet().run()?;
                if out.code != 0 {
                    return Ok(Vec::new());
                }
                q.revs = vec![out.line()];
                q.limit = 1;
            }
            _ => q.grep = Some(query),
        }
        Ok(log::log(r, &q)?.0)
    })
    .await
}

#[tauri::command]
pub async fn commit_detail(app: AppHandle, repo: String, sha: String) -> ApiResult<log::CommitDetail> {
    with_repo(&app, &repo, move |r| log::commit_detail(r, &sha)).await
}

#[tauri::command]
pub async fn commit_files(app: AppHandle, repo: String, sha: String) -> ApiResult<Vec<diff::ChangedFile>> {
    with_repo(&app, &repo, move |r| diff::commit_files(r, &sha)).await
}

#[tauri::command]
pub async fn commit_file_diff(app: AppHandle, repo: String, sha: String, path: String, old_path: Option<String>, context: u32, ignore_whitespace: Option<bool>) -> ApiResult<Option<diff::FileDiff>> {
    let o = view_options(&app, &repo, context, ignore_whitespace);
    with_repo(&app, &repo, move |r| diff::commit_file_diff_view(r, &sha, &path, old_path.as_deref(), &o)).await
}

#[tauri::command]
pub async fn range_files(app: AppHandle, repo: String, from: String, to: String) -> ApiResult<Vec<diff::ChangedFile>> {
    with_repo(&app, &repo, move |r| diff::range_files(r, &from, &to)).await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn range_file_diff(app: AppHandle, repo: String, from: String, to: String, path: String, old_path: Option<String>, context: u32, ignore_whitespace: Option<bool>) -> ApiResult<Option<diff::FileDiff>> {
    let o = view_options(&app, &repo, context, ignore_whitespace);
    with_repo(&app, &repo, move |r| diff::range_file_diff_view(r, &from, &to, &path, old_path.as_deref(), &o)).await
}

fn view_options(app: &AppHandle, repo: &str, context: u32, ignore_whitespace: Option<bool>) -> diff::ViewOptions {
    diff::ViewOptions { context, ignore_whitespace: ignore_whitespace.unwrap_or(false), encoding: text_encoding(app, repo) }
}

fn text_encoding(app: &AppHandle, repo: &str) -> berserker_core::encoding::TextEncoding {
    st(app).settings.read().unwrap().text_encoding(repo)
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn wip_file_diff(app: AppHandle, repo: String, path: String, old_path: Option<String>, staged: bool, untracked: bool, context: u32, ignore_whitespace: Option<bool>) -> ApiResult<Option<diff::FileDiff>> {
    let o = view_options(&app, &repo, context, ignore_whitespace);
    with_repo(&app, &repo, move |r| diff::wip_file_diff_view(r, &path, old_path.as_deref(), staged, untracked, &o)).await
}

fn mime_for(path: &str) -> &'static str {
    match path.rsplit('.').next().map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("ico") => "image/x-icon",
        Some("svg") => "image/svg+xml",
        Some("avif") => "image/avif",
        _ => "application/octet-stream",
    }
}

/// A file as a data URL for the image viewer: `at` is `worktree`, `index` or a revision. None when the file
/// does not exist there.
#[tauri::command]
pub async fn file_data_url(app: AppHandle, repo: String, at: String, path: String) -> ApiResult<Option<String>> {
    with_repo(&app, &repo, move |r| {
        let data = files::bytes(r, files::At::parse(&at), &path)?;
        Ok(data.map(|d| format!("data:{};base64,{}", mime_for(&path), files::base64(&d))))
    })
    .await
}

#[tauri::command]
pub async fn worktree_text(app: AppHandle, repo: String, path: String) -> ApiResult<files::TextFile> {
    let enc = text_encoding(&app, &repo);
    with_repo(&app, &repo, move |r| files::read_text(r, &path, enc)).await
}

/// `encoding` and `bom` are what `worktree_text` reported, so the file keeps them.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn worktree_save(app: AppHandle, repo: String, path: String, text: String, crlf: bool, encoding: String, bom: bool) -> ApiResult<()> {
    let enc = berserker_core::encoding::TextEncoding::from_label(&encoding);
    with_repo(&app, &repo, move |r| files::write_text(r, &path, &text, crlf, enc, bom)).await
}

#[tauri::command]
pub async fn file_history(app: AppHandle, repo: String, path: String, limit: usize) -> ApiResult<Vec<history::FileRevision>> {
    with_repo(&app, &repo, move |r| history::file_history(r, &path, limit)).await
}

#[tauri::command]
pub async fn blame(app: AppHandle, repo: String, path: String, rev: Option<String>) -> ApiResult<history::Blame> {
    let enc = text_encoding(&app, &repo);
    with_repo(&app, &repo, move |r| history::blame(r, &path, rev.as_deref(), enc)).await
}

#[tauri::command]
pub async fn file_at(app: AppHandle, repo: String, rev: String, path: String) -> ApiResult<String> {
    let enc = text_encoding(&app, &repo);
    with_repo(&app, &repo, move |r| {
        let out = r.cmd().args(["show", &format!("{rev}:{path}")]).read_only().quiet().run()?;
        let body = match berserker_core::encoding::bom(&out.stdout) {
            Some((bom_enc, len)) => bom_enc.decode(&out.stdout[len..]),
            None => enc.settle(&out.stdout).decode(&out.stdout),
        };
        Ok(body)
    })
    .await
}

// ---------------------------------------------------------------- staging and commits

#[tauri::command]
pub async fn ignored_files(app: AppHandle, repo: String) -> ApiResult<Vec<String>> {
    with_repo(&app, &repo, move |r| berserker_core::status::ignored(r)).await
}

#[tauri::command]
pub async fn stage_ignored(app: AppHandle, repo: String, paths: Vec<String>) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| stage::stage_ignored(r, &paths)).await
}

#[tauri::command]
pub async fn stage_paths(app: AppHandle, repo: String, paths: Vec<String>) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| stage::stage_paths(r, &paths)).await
}

#[tauri::command]
pub async fn unstage_paths(app: AppHandle, repo: String, paths: Vec<String>) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| stage::unstage_paths(r, &paths)).await
}

#[tauri::command]
pub async fn stage_all(app: AppHandle, repo: String) -> ApiResult<()> {
    with_repo(&app, &repo, stage::stage_all).await
}

#[tauri::command]
pub async fn unstage_all(app: AppHandle, repo: String) -> ApiResult<()> {
    with_repo(&app, &repo, stage::unstage_all).await
}

#[tauri::command]
pub async fn apply_lines(app: AppHandle, repo: String, path: String, action: stage::LineAction, hunk_id: String, selected: Option<Vec<usize>>, context: u32) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| {
        if action == stage::LineAction::Discard {
            ops::discard_lines(r, &path, &hunk_id, selected.as_deref(), context)
        } else {
            stage::apply_lines(r, &path, action, &hunk_id, selected.as_deref(), context)
        }
    })
    .await
}

#[tauri::command]
pub async fn discard(app: AppHandle, repo: String, tracked: Vec<String>, untracked: Vec<String>) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::discard(r, &tracked, &untracked)).await
}

#[tauri::command]
pub async fn discard_all(app: AppHandle, repo: String) -> ApiResult<Vec<String>> {
    with_repo(&app, &repo, ops::discard_all).await
}

#[tauri::command]
pub async fn commit(app: AppHandle, repo: String, options: ops::CommitOptions) -> ApiResult<String> {
    with_repo(&app, &repo, move |r| ops::commit(r, &options)).await
}

/// Message git prepared for an in-progress merge, squash, cherry-pick or revert.
#[tauri::command]
pub async fn pending_message(app: AppHandle, repo: String) -> ApiResult<Option<String>> {
    with_repo(&app, &repo, |r| {
        for f in ["MERGE_MSG", "SQUASH_MSG"] {
            if let Ok(text) = std::fs::read_to_string(r.gitdir.join(f)) {
                let msg: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
                let msg = msg.join("\n").trim().to_string();
                if !msg.is_empty() {
                    return Ok(Some(msg));
                }
            }
        }
        Ok(None)
    })
    .await
}

#[tauri::command]
pub async fn head_message(app: AppHandle, repo: String) -> ApiResult<String> {
    with_repo(&app, &repo, |r| Ok(r.cmd().args(["log", "-1", "--format=%B"]).ok_codes(&[0, 128]).read_only().quiet().run()?.text().trim_end().to_string())).await
}

// ---------------------------------------------------------------- branches, merges, history edits

#[tauri::command]
pub async fn create_branch(app: AppHandle, repo: String, name: String, start: String, checkout: bool) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::create_branch(r, &name, &start, checkout)).await
}

#[tauri::command]
pub async fn delete_branch(app: AppHandle, repo: String, name: String, force: bool) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::delete_branch(r, &name, force)).await
}

#[tauri::command]
pub async fn rename_branch(app: AppHandle, repo: String, old: String, new: String) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::rename_branch(r, &old, &new)).await
}

#[tauri::command]
pub async fn set_upstream(app: AppHandle, repo: String, branch: String, upstream: Option<String>) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::set_upstream(r, &branch, upstream.as_deref())).await
}

#[tauri::command]
pub async fn checkout(app: AppHandle, repo: String, target: ops::CheckoutTarget) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::checkout(r, &target)).await
}

#[tauri::command]
pub async fn merge(app: AppHandle, repo: String, target: String, mode: ops::FfMode) -> ApiResult<ops::OpOutcome> {
    with_repo(&app, &repo, move |r| ops::merge(r, &target, mode)).await
}

#[tauri::command]
pub async fn rebase(app: AppHandle, repo: String, onto: String, autostash: bool) -> ApiResult<ops::OpOutcome> {
    with_repo(&app, &repo, move |r| ops::rebase(r, &onto, autostash)).await
}

#[tauri::command]
pub async fn sequencer(app: AppHandle, repo: String, which: ops::Sequencer, action: ops::SequencerAction) -> ApiResult<ops::OpOutcome> {
    with_repo(&app, &repo, move |r| ops::sequencer(r, which, action)).await
}

#[tauri::command]
pub async fn cherry_pick(app: AppHandle, repo: String, shas: Vec<String>, no_commit: bool) -> ApiResult<ops::OpOutcome> {
    with_repo(&app, &repo, move |r| ops::cherry_pick(r, &shas, no_commit)).await
}

#[tauri::command]
pub async fn revert(app: AppHandle, repo: String, sha: String, no_commit: bool) -> ApiResult<ops::OpOutcome> {
    with_repo(&app, &repo, move |r| ops::revert(r, &sha, no_commit)).await
}

#[tauri::command]
pub async fn reset(app: AppHandle, repo: String, target: String, mode: ops::ResetMode) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::reset(r, &target, mode)).await
}

#[tauri::command]
pub async fn stash_push(app: AppHandle, repo: String, options: ops::StashOptions) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::stash_push(r, &options)).await
}

#[tauri::command]
pub async fn stash_apply(app: AppHandle, repo: String, name: String, pop: bool, restore_index: bool) -> ApiResult<ops::OpOutcome> {
    with_repo(&app, &repo, move |r| ops::stash_apply(r, &name, pop, restore_index)).await
}

#[tauri::command]
pub async fn stash_drop(app: AppHandle, repo: String, name: String) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::stash_drop(r, &name)).await
}

#[tauri::command]
pub async fn create_tag(app: AppHandle, repo: String, name: String, target: String, message: Option<String>) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::create_tag(r, &name, &target, message.as_deref())).await
}

#[tauri::command]
pub async fn delete_tag(app: AppHandle, repo: String, name: String) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::delete_tag(r, &name)).await
}

#[tauri::command]
pub async fn undo_state(app: AppHandle, repo: String) -> ApiResult<undo::UndoState> {
    with_repo(&app, &repo, undo::state).await
}

#[tauri::command]
pub async fn undo_action(app: AppHandle, repo: String, id: String) -> ApiResult<String> {
    with_repo(&app, &repo, move |r| Ok(undo::undo(r, &id)?.label)).await
}

#[tauri::command]
pub async fn identity(app: AppHandle, repo: String) -> ApiResult<ops::Identity> {
    with_repo(&app, &repo, ops::identity).await
}

#[tauri::command]
pub async fn set_identity(app: AppHandle, repo: String, identity: ops::Identity) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::set_identity(r, &identity)).await
}

#[tauri::command]
pub async fn remote_add(app: AppHandle, repo: String, name: String, url: String) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::add_remote(r, &name, &url)).await
}

#[tauri::command]
pub async fn remote_remove(app: AppHandle, repo: String, name: String) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::remove_remote(r, &name)).await
}

#[tauri::command]
pub async fn remote_set_url(app: AppHandle, repo: String, name: String, url: String, push: bool) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| ops::set_remote_url(r, &name, &url, push)).await
}

// ---------------------------------------------------------------- long-running network operations

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct OpProgress {
    pub op: u64,
    pub repo: String,
    pub progress: Progress,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct OpStarted {
    pub op: u64,
    pub repo: String,
    pub label: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum NetOp {
    Fetch { options: ops::FetchOptions },
    Pull { mode: ops::PullMode, autostash: bool },
    Push { options: ops::PushOptions },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetResult {
    pub op: u64,
    pub outcome: Option<ops::OpOutcome>,
}

#[tauri::command]
pub async fn run_net_op(app: AppHandle, repo: String, op: NetOp, label: String) -> ApiResult<NetResult> {
    let r = st(&app).repo(&repo)?;
    let id = st(&app).next_op.fetch_add(1, Ordering::SeqCst) + 1;
    let cancel = CancelToken::new();
    st(&app).ops.lock().unwrap().insert(id, cancel.clone());
    let _ = app.emit("op-started", OpStarted { op: id, repo: repo.clone(), label: label.clone() });
    let app2 = app.clone();
    let repo2 = repo.clone();
    let update_submodules = st(&app).settings.read().unwrap().submodules_auto_update(&repo);
    let result = blocking(move || {
        let mut on = |p: Progress| {
            let _ = app2.emit("op-progress", OpProgress { op: id, repo: repo2.clone(), progress: p });
        };
        let outcome = match op {
            NetOp::Fetch { options } => {
                ops::fetch(&r, &options, &cancel, &mut on)?;
                None
            }
            NetOp::Pull { mode, autostash } => {
                let o = ops::pull(&r, mode, autostash, &cancel, &mut on)?;
                if update_submodules && !o.conflicts && r.workdir.join(".gitmodules").exists() {
                    submodule::update(&r, &[], &submodule::UpdateOptions::default(), &cancel, &mut on)?;
                }
                Some(o)
            }
            NetOp::Push { options } => {
                ops::push(&r, &options, &cancel, &mut on)?;
                None
            }
        };
        Ok(NetResult { op: id, outcome })
    })
    .await;
    st(&app).ops.lock().unwrap().remove(&id);
    let _ = app.emit("op-finished", serde_json::json!({ "op": id, "repo": repo, "ok": result.is_ok() }));
    alerts::finished(&app, &label, &repo, result.as_ref().err());
    result
}

#[tauri::command]
pub fn cancel_op(state: State<'_, AppState>, op: u64) {
    if let Some(c) = state.ops.lock().unwrap().get(&op) {
        c.cancel();
    }
}

#[tauri::command]
/// Clones `url` into `dest`; with `account`, git signs in with that connection of the active profile.
pub async fn clone_repo(app: AppHandle, url: String, dest: String, account: Option<berserker_core::hosting::Provider>) -> ApiResult<OpenedRepo> {
    let auth = match account {
        Some(provider) => crate::integrations::clone_auth(&app, provider, &url)?,
        None => Vec::new(),
    };
    let git = st(&app).git()?;
    let id = st(&app).next_op.fetch_add(1, Ordering::SeqCst) + 1;
    let cancel = CancelToken::new();
    st(&app).ops.lock().unwrap().insert(id, cancel.clone());
    let _ = app.emit("op-started", OpStarted { op: id, repo: dest.clone(), label: format!("Clone {url}") });
    let app2 = app.clone();
    let d2 = dest.clone();
    let r = blocking(move || {
        let mut on = |p: Progress| {
            let _ = app2.emit("op-progress", OpProgress { op: id, repo: d2.clone(), progress: p });
        };
        ops::clone(&git, &url, std::path::Path::new(&d2), &auth, &cancel, &mut on).map_err(Into::into)
    })
    .await;
    st(&app).ops.lock().unwrap().remove(&id);
    let _ = app.emit("op-finished", serde_json::json!({ "op": id, "repo": dest, "ok": r.is_ok() }));
    r?;
    repo_open(app, dest).await
}

// ---------------------------------------------------------------- conflict editor

#[tauri::command]
pub async fn conflict_load(app: AppHandle, repo: String, path: String, code: String) -> ApiResult<conflict::ConflictFile> {
    with_repo(&app, &repo, move |r| conflict::load(r, &path, &code)).await
}

#[tauri::command]
pub async fn conflict_resolve_text(app: AppHandle, repo: String, path: String, text: String, eol: String, final_newline: bool) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| conflict::resolve_with_text(r, &path, &text, &eol, final_newline)).await
}

#[tauri::command]
pub async fn conflict_resolve_whole(app: AppHandle, repo: String, path: String, choice: conflict::WholeFileChoice) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| conflict::resolve_whole(r, &path, choice)).await
}

// ---------------------------------------------------------------- interactive rebase

#[tauri::command]
pub async fn rebase_plan(app: AppHandle, repo: String, base: Option<String>) -> ApiResult<rebase_i::RebasePlan> {
    with_repo(&app, &repo, move |r| rebase_i::plan(r, base.as_deref())).await
}

#[tauri::command]
pub async fn rebase_run(app: AppHandle, repo: String, base: Option<String>, steps: Vec<rebase_i::Step>) -> ApiResult<ops::OpOutcome> {
    with_repo(&app, &repo, move |r| rebase_i::run(r, base.as_deref(), &steps)).await
}

// ---------------------------------------------------------------- composer

#[tauri::command]
pub async fn compose_snapshot(app: AppHandle, repo: String, include_untracked: bool) -> ApiResult<compose::ComposeSnapshot> {
    with_repo(&app, &repo, move |r| compose::snapshot(r, include_untracked)).await
}

#[tauri::command]
pub async fn compose_apply(app: AppHandle, repo: String, plan: compose::ComposePlan) -> ApiResult<compose::ComposeResult> {
    with_repo(&app, &repo, move |r| compose::apply(r, &plan)).await
}

// ---------------------------------------------------------------- conflict prediction

#[tauri::command]
pub async fn predict_conflicts(app: AppHandle, repo: String, options: predict::PredictOptions) -> ApiResult<predict::PredictReport> {
    with_repo(&app, &repo, move |r| predict::predict(r, &options)).await
}

// ---------------------------------------------------------------- worktrees

#[tauri::command]
pub async fn worktree_add(app: AppHandle, repo: String, path: String, start: String, new_branch: Option<String>, detach: bool) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| worktree::add(r, &path, &start, new_branch.as_deref(), detach)).await
}

#[tauri::command]
pub async fn worktree_remove(app: AppHandle, repo: String, path: String, force: bool) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| worktree::remove(r, &path, force)).await
}

#[tauri::command]
pub async fn worktree_lock(app: AppHandle, repo: String, path: String, reason: Option<String>, lock: bool) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| if lock { worktree::lock(r, &path, reason.as_deref()) } else { worktree::unlock(r, &path) }).await
}

#[tauri::command]
pub async fn worktree_prune(app: AppHandle, repo: String) -> ApiResult<String> {
    with_repo(&app, &repo, worktree::prune).await
}

// ---------------------------------------------------------------- patches

#[tauri::command]
pub async fn patch_export(app: AppHandle, repo: String, source: patch::PatchSource, dest: String) -> ApiResult<usize> {
    with_repo(&app, &repo, move |r| {
        let bytes = patch::create(r, &source)?;
        std::fs::write(&dest, &bytes)?;
        Ok(bytes.len())
    })
    .await
}

#[tauri::command]
pub async fn patch_text(app: AppHandle, repo: String, source: patch::PatchSource) -> ApiResult<String> {
    with_repo(&app, &repo, move |r| Ok(String::from_utf8_lossy(&patch::create(r, &source)?).into_owned())).await
}

#[tauri::command]
pub async fn patch_check(app: AppHandle, repo: String, file: Option<String>, text: Option<String>) -> ApiResult<patch::PatchCheck> {
    with_repo(&app, &repo, move |r| {
        let bytes = match (file, text) {
            (Some(f), _) => std::fs::read(f)?,
            (None, Some(t)) => t.into_bytes(),
            _ => return Err(berserker_core::Error::msg("no patch given")),
        };
        patch::check(r, &bytes)
    })
    .await
}

#[tauri::command]
pub async fn patch_apply(app: AppHandle, repo: String, file: Option<String>, text: Option<String>, mode: patch::ApplyMode, three_way: bool) -> ApiResult<ops::OpOutcome> {
    with_repo(&app, &repo, move |r| {
        let bytes = match (file, text) {
            (Some(f), _) => std::fs::read(f)?,
            (None, Some(t)) => t.into_bytes(),
            _ => return Err(berserker_core::Error::msg("no patch given")),
        };
        patch::apply(r, &bytes, mode, three_way)
    })
    .await
}

// ---------------------------------------------------------------- workspaces

fn workspace_file(app: &AppHandle) -> std::path::PathBuf {
    st(app).config_dir.join("workspaces.json")
}

#[tauri::command]
pub fn workspaces_get(app: AppHandle) -> ApiResult<workspace::WorkspaceStore> {
    Ok(workspace::WorkspaceStore::load(&workspace_file(&app))?)
}

#[tauri::command]
pub fn workspaces_save(app: AppHandle, store: workspace::WorkspaceStore) -> ApiResult<()> {
    Ok(store.save(&workspace_file(&app))?)
}

#[tauri::command]
pub async fn workspace_summaries(app: AppHandle, paths: Vec<String>) -> ApiResult<Vec<workspace::RepoSummary>> {
    let git = st(&app).git()?;
    blocking(move || {
        let out = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for chunk in paths.chunks(4.max(paths.len() / 6 + 1)) {
                let git = git.clone();
                let out = &out;
                s.spawn(move || {
                    for p in chunk {
                        let sum = workspace::summarize(&git, p);
                        out.lock().unwrap().push(sum);
                    }
                });
            }
        });
        let mut v = out.into_inner().unwrap();
        v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(v)
    })
    .await
}

#[tauri::command]
pub async fn workspace_bulk(app: AppHandle, paths: Vec<String>, action: workspace::BulkAction) -> ApiResult<Vec<workspace::BulkResult>> {
    let git: Arc<berserker_core::Git> = st(&app).git()?;
    let id = st(&app).next_op.fetch_add(1, Ordering::SeqCst) + 1;
    let cancel = CancelToken::new();
    st(&app).ops.lock().unwrap().insert(id, cancel.clone());
    let label = match action {
        workspace::BulkAction::Fetch => format!("Fetch {} repositories", paths.len()),
        workspace::BulkAction::PullFfOnly => format!("Pull {} repositories", paths.len()),
    };
    let _ = app.emit("op-started", OpStarted { op: id, repo: String::new(), label });
    let r = blocking(move || Ok(workspace::bulk(&git, &paths, action, 4, &cancel))).await;
    st(&app).ops.lock().unwrap().remove(&id);
    let _ = app.emit("op-finished", serde_json::json!({ "op": id, "repo": "", "ok": r.is_ok() }));
    r
}
