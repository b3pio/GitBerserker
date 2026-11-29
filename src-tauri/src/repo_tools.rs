//! Commands for Gitflow, Git LFS, submodules and sparse checkout.

use crate::commands::{blocking, st, with_repo, OpProgress, OpStarted};
use crate::state::ApiResult;
use berserker_core::gitflow::{self, FinishOptions, FlowConfig, FlowKind, FlowStatus};
use berserker_core::ops::{OpOutcome, Progress};
use berserker_core::{lfs, sparse, submodule, CancelToken, Repo};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter};

/// Runs a long operation the way `run_net_op` does: it shows in the status bar with progress and can be cancelled.
async fn with_progress<T: Send + 'static>(
    app: &AppHandle,
    repo: &str,
    label: String,
    f: impl FnOnce(&Repo, &CancelToken, &mut dyn FnMut(Progress)) -> berserker_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    let r = st(app).repo(repo)?;
    let id = st(app).next_op.fetch_add(1, Ordering::SeqCst) + 1;
    let cancel = CancelToken::new();
    st(app).ops.lock().unwrap().insert(id, cancel.clone());
    let _ = app.emit("op-started", OpStarted { op: id, repo: repo.to_string(), label });
    let app2 = app.clone();
    let repo2 = repo.to_string();
    let result = blocking(move || {
        let mut on = |p: Progress| {
            let _ = app2.emit("op-progress", OpProgress { op: id, repo: repo2.clone(), progress: p });
        };
        f(&r, &cancel, &mut on).map_err(Into::into)
    })
    .await;
    st(app).ops.lock().unwrap().remove(&id);
    let _ = app.emit("op-finished", serde_json::json!({ "op": id, "repo": repo, "ok": result.is_ok() }));
    result
}

// ---------------------------------------------------------------- gitflow

#[tauri::command]
pub async fn gitflow_status(app: AppHandle, repo: String) -> ApiResult<FlowStatus> {
    with_repo(&app, &repo, gitflow::status).await
}

#[tauri::command]
pub async fn gitflow_init(app: AppHandle, repo: String, config: FlowConfig, checkout: bool) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| gitflow::init(r, &config, checkout)).await
}

#[tauri::command]
pub async fn gitflow_configure(app: AppHandle, repo: String, config: FlowConfig) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| gitflow::configure(r, &config)).await
}

#[tauri::command]
pub async fn gitflow_start(app: AppHandle, repo: String, kind: FlowKind, name: String, base: Option<String>) -> ApiResult<String> {
    with_repo(&app, &repo, move |r| gitflow::start(r, kind, &name, base.as_deref())).await
}

#[tauri::command]
pub async fn gitflow_finish(app: AppHandle, repo: String, kind: FlowKind, name: String, options: FinishOptions) -> ApiResult<OpOutcome> {
    with_repo(&app, &repo, move |r| gitflow::finish(r, kind, &name, &options)).await
}

#[tauri::command]
pub async fn gitflow_publish(app: AppHandle, repo: String, kind: FlowKind, name: String, remote: Option<String>) -> ApiResult<()> {
    let label = format!("Publish {} {name}", kind.word());
    with_progress(&app, &repo, label, move |r, cancel, on| gitflow::publish(r, kind, &name, remote.as_deref(), cancel, on)).await
}

// ---------------------------------------------------------------- git lfs

#[tauri::command]
pub async fn lfs_info(app: AppHandle, repo: String) -> ApiResult<lfs::LfsInfo> {
    with_repo(&app, &repo, lfs::info).await
}

#[tauri::command]
pub async fn lfs_install(app: AppHandle, repo: String) -> ApiResult<()> {
    with_repo(&app, &repo, lfs::install).await
}

#[tauri::command]
pub async fn lfs_patterns(app: AppHandle, repo: String) -> ApiResult<Vec<lfs::LfsPattern>> {
    with_repo(&app, &repo, lfs::patterns).await
}

#[tauri::command]
pub async fn lfs_track(app: AppHandle, repo: String, patterns: Vec<String>, options: lfs::TrackOptions) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| lfs::track(r, &patterns, &options)).await
}

#[tauri::command]
pub async fn lfs_untrack(app: AppHandle, repo: String, pattern: String, source: String) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| lfs::untrack(r, &pattern, &source)).await
}

#[tauri::command]
pub async fn lfs_files(app: AppHandle, repo: String) -> ApiResult<Vec<lfs::LfsFile>> {
    with_repo(&app, &repo, lfs::files).await
}

#[tauri::command]
pub async fn lfs_fetch(app: AppHandle, repo: String, options: lfs::FetchOptions) -> ApiResult<String> {
    with_progress(&app, &repo, "LFS fetch".into(), move |r, cancel, on| lfs::fetch(r, &options, cancel, on)).await
}

#[tauri::command]
pub async fn lfs_pull(app: AppHandle, repo: String) -> ApiResult<String> {
    with_progress(&app, &repo, "LFS pull".into(), lfs::pull).await
}

#[tauri::command]
pub async fn lfs_checkout(app: AppHandle, repo: String) -> ApiResult<String> {
    with_progress(&app, &repo, "LFS checkout".into(), lfs::checkout).await
}

#[tauri::command]
pub async fn lfs_prune(app: AppHandle, repo: String, options: lfs::PruneOptions) -> ApiResult<String> {
    with_progress(&app, &repo, "LFS prune".into(), move |r, cancel, on| lfs::prune(r, &options, cancel, on)).await
}

#[tauri::command]
pub async fn lfs_locks(app: AppHandle, repo: String) -> ApiResult<Vec<lfs::LfsLock>> {
    with_repo(&app, &repo, lfs::locks).await
}

#[tauri::command]
pub async fn lfs_lock(app: AppHandle, repo: String, path: String) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| lfs::lock(r, &path)).await
}

#[tauri::command]
pub async fn lfs_unlock(app: AppHandle, repo: String, path: Option<String>, id: Option<String>, force: bool) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| lfs::unlock(r, path.as_deref(), id.as_deref(), force)).await
}

// ---------------------------------------------------------------- submodules

#[tauri::command]
pub async fn submodules_list(app: AppHandle, repo: String) -> ApiResult<Vec<submodule::Submodule>> {
    with_repo(&app, &repo, submodule::list).await
}

#[tauri::command]
pub async fn submodule_add(app: AppHandle, repo: String, url: String, path: String, branch: Option<String>) -> ApiResult<()> {
    let label = format!("Add submodule {path}");
    with_progress(&app, &repo, label, move |r, cancel, on| submodule::add(r, &url, &path, branch.as_deref(), cancel, on)).await
}

#[tauri::command]
pub async fn submodule_init(app: AppHandle, repo: String, paths: Vec<String>) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| submodule::init(r, &paths)).await
}

#[tauri::command]
pub async fn submodule_update(app: AppHandle, repo: String, paths: Vec<String>, options: submodule::UpdateOptions) -> ApiResult<()> {
    let label = if paths.len() == 1 { format!("Update submodule {}", paths[0]) } else { "Update submodules".to_string() };
    with_progress(&app, &repo, label, move |r, cancel, on| submodule::update(r, &paths, &options, cancel, on)).await
}

#[tauri::command]
pub async fn submodule_sync(app: AppHandle, repo: String, paths: Vec<String>, recursive: bool) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| submodule::sync(r, &paths, recursive)).await
}

#[tauri::command]
pub async fn submodule_deinit(app: AppHandle, repo: String, paths: Vec<String>, force: bool) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| submodule::deinit(r, &paths, force)).await
}

#[tauri::command]
pub async fn submodule_set_url(app: AppHandle, repo: String, path: String, url: String) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| submodule::set_url(r, &path, &url)).await
}

#[tauri::command]
pub async fn submodule_set_branch(app: AppHandle, repo: String, path: String, branch: Option<String>) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| submodule::set_branch(r, &path, branch.as_deref())).await
}

// ---------------------------------------------------------------- sparse checkout

#[tauri::command]
pub async fn sparse_status(app: AppHandle, repo: String) -> ApiResult<sparse::SparseStatus> {
    with_repo(&app, &repo, sparse::status).await
}

#[tauri::command]
pub async fn sparse_set(app: AppHandle, repo: String, patterns: Vec<String>, cone: bool) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| sparse::set(r, &patterns, cone)).await
}

#[tauri::command]
pub async fn sparse_add(app: AppHandle, repo: String, patterns: Vec<String>) -> ApiResult<()> {
    with_repo(&app, &repo, move |r| sparse::add(r, &patterns)).await
}

#[tauri::command]
pub async fn sparse_disable(app: AppHandle, repo: String) -> ApiResult<()> {
    with_repo(&app, &repo, sparse::disable).await
}

#[tauri::command]
pub async fn sparse_reapply(app: AppHandle, repo: String) -> ApiResult<()> {
    with_repo(&app, &repo, sparse::reapply).await
}
