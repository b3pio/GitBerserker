use crate::state::{ApiError, ApiResult, AppState};
use berserker_core::themes::{self, ImportReport, ResolvedTheme, ThemeEnv, ThemeInfo};
use tauri::State;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> berserker_core::Result<T> + Send + 'static) -> ApiResult<T> {
    Ok(tauri::async_runtime::spawn_blocking(f).await.map_err(|e| ApiError::msg(e.to_string()))??)
}

#[tauri::command]
pub async fn themes_list(state: State<'_, AppState>) -> ApiResult<Vec<ThemeInfo>> {
    let dir = state.config_dir.clone();
    blocking(move || Ok(themes::list(&ThemeEnv::new(&dir)))).await
}

#[tauri::command]
pub async fn theme_resolve(state: State<'_, AppState>, id: String) -> ApiResult<ResolvedTheme> {
    let dir = state.config_dir.clone();
    blocking(move || themes::resolve(&ThemeEnv::new(&dir), &id)).await
}

#[tauri::command]
pub async fn themes_import(state: State<'_, AppState>, paths: Vec<String>) -> ApiResult<ImportReport> {
    let dir = state.config_dir.clone();
    let paths: Vec<std::path::PathBuf> = paths.into_iter().map(Into::into).collect();
    blocking(move || Ok(themes::import_paths(&ThemeEnv::new(&dir), &paths))).await
}

#[tauri::command]
pub fn themes_folder_open(state: State<'_, AppState>) -> ApiResult<()> {
    let dir = ThemeEnv::new(&state.config_dir).themes_dir();
    std::fs::create_dir_all(&dir)?;
    crate::commands::reveal_path(dir.display().to_string(), None)
}
