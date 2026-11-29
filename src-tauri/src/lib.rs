mod agent;
mod alerts;
mod bridge;
mod commands;
mod compare_tools;
mod integrations;
mod oauth_apps;
mod pty;
mod repo_tools;
mod settings;
mod state;
mod themes;
mod tools;
mod updater;
mod watch;
mod window_state;

pub use integrations::{git_credential, GIT_CREDENTIAL_ARG};
use state::{AppState, OPLOG_MAX};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, RwLock};
use tauri::{Emitter, Manager, WindowEvent};

/// Remote-tracking branch tips, to tell whether a background fetch brought anything.
fn remote_tips(repo: &berserker_core::Repo) -> Vec<String> {
    let out = repo.cmd().args(["for-each-ref", "--format=%(refname) %(objectname)", "refs/remotes"]).read_only().quiet().run();
    out.map(|o| o.text().lines().map(str::to_string).collect()).unwrap_or_default()
}

/// A scratch config folder (smoke tests) makes a separate GitBerserker: this tag goes on its identifier
/// (single-instance pipe, WebView2 data) and its Credential Manager entries, so it runs beside an
/// installed copy and never sees that copy's tokens.
pub(crate) fn scratch_tag() -> Option<String> {
    use std::hash::{Hash, Hasher};
    let dir = std::env::var_os("GITBERSERKER_CONFIG_DIR")?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    dir.hash(&mut h);
    Some(format!("scratch{:08x}", h.finish() as u32))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut context = tauri::generate_context!();
    if let Some(tag) = scratch_tag() {
        let config = context.config_mut();
        config.identifier = format!("{}.{tag}", config.identifier);
    }
    tauri::Builder::default()
        // First, so a second start hands over its arguments and leaves before opening anything.
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| bridge::second_instance(app, args, cwd)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init())
        .manage(pty::PtyState::default())
        .on_window_event(|window, event| match event {
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => window_state::track(window),
            WindowEvent::CloseRequested { .. } => window_state::save(window),
            _ => {}
        })
        .setup(|app| {
            // Only the window that stays reads its own arguments: a proposal file is read once.
            let asked = bridge::parse_args(&std::env::args().collect::<Vec<_>>(), &std::env::current_dir().unwrap_or_default());
            app.manage(bridge::Pending(Mutex::new(asked)));
            // Smoke tests point this at a scratch folder so they never touch the real settings.
            let config_dir = match std::env::var_os("GITBERSERKER_CONFIG_DIR") {
                Some(d) => std::path::PathBuf::from(d),
                None => app.path().app_config_dir()?,
            };
            let mut settings = settings::load(&config_dir);
            let theme_env = berserker_core::themes::ThemeEnv::new(&config_dir);
            let renamed = berserker_core::themes::tidy_theme_names(&theme_env).unwrap_or_default();
            if settings::follow_theme(&mut settings, &theme_env, &renamed) {
                let _ = settings::save(&config_dir, &settings);
            }
            if tools::adopt_installed(&mut settings, None) {
                let _ = settings::save(&config_dir, &settings);
            }
            let oplog: Arc<Mutex<VecDeque<berserker_core::git::CommandRecord>>> = Arc::new(Mutex::new(VecDeque::new()));
            let sink_log = oplog.clone();
            let handle = app.handle().clone();
            berserker_core::git::set_op_sink(move |rec| {
                let _ = handle.emit("oplog", &rec);
                let mut l = sink_log.lock().unwrap();
                l.push_back(rec);
                while l.len() > OPLOG_MAX {
                    l.pop_front();
                }
            });
            app.manage(AppState {
                git: RwLock::new(None),
                git_error: RwLock::new(None),
                repos: Mutex::new(HashMap::new()),
                watchers: Mutex::new(HashMap::new()),
                ops: Mutex::new(HashMap::new()),
                next_op: AtomicU64::new(0),
                settings: RwLock::new(settings),
                config_dir,
                oplog,
            });
            window_state::restore(app.handle());
            let _ = commands::apply_zoom(app.handle().clone());
            let handle = app.handle().clone();
            // Optional background fetch; off unless the user sets a period in Settings.
            std::thread::spawn(move || {
                let mut last = std::time::Instant::now();
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(20));
                    let state = handle.state::<AppState>();
                    let (mins, prune, tabs) = {
                        let s = state.settings.read().unwrap();
                        (s.auto_fetch_minutes, s.fetch_prune, s.open_tabs.clone())
                    };
                    if mins == 0 || last.elapsed().as_secs() < mins as u64 * 60 {
                        continue;
                    }
                    last = std::time::Instant::now();
                    for key in tabs {
                        if let Ok(repo) = state.repo(&key) {
                            let opts = berserker_core::ops::FetchOptions { all: true, prune, ..Default::default() };
                            let before = remote_tips(&repo);
                            let result = berserker_core::ops::fetch(&repo, &opts, &berserker_core::CancelToken::new(), &mut |_| {});
                            let ok = result.is_ok();
                            match result {
                                Ok(()) => {
                                    let changed = remote_tips(&repo).iter().filter(|t| !before.contains(t)).count();
                                    if changed > 0 {
                                        alerts::fetched(&handle, &key, changed);
                                    }
                                }
                                Err(e) => alerts::fetch_failed(&handle, &key, &state::ApiError::from(e)),
                            }
                            let _ = handle.emit("auto-fetched", serde_json::json!({ "repo": key, "ok": ok }));
                        }
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::get_settings,
            commands::save_settings,
            commands::settings_patch,
            commands::profile_op,
            commands::gpg_keys,
            commands::gpg_public_key,
            commands::gpg_generate,
            commands::ssh_keygen,
            commands::ssh_public_key,
            commands::commit_template_get,
            commands::commit_template_set,
            commands::settings_defaults,
            commands::tools_detect,
            commands::notify_desktop,
            commands::git_config_get,
            commands::git_config_set,
            commands::oplog,
            commands::oplog_clear,
            commands::reveal_path,
            commands::open_terminal,
            commands::open_in_editor,
            commands::external_merge,
            commands::external_diff,
            commands::repo_open,
            commands::repo_close,
            commands::set_active_tab,
            commands::repo_info,
            commands::repo_init,
            commands::get_status,
            commands::get_refs,
            commands::get_graph,
            commands::search_commits,
            commands::commit_detail,
            commands::commit_files,
            commands::commit_file_diff,
            commands::range_files,
            commands::range_file_diff,
            commands::wip_file_diff,
            commands::file_data_url,
            commands::apply_zoom,
            pty::pty_open,
            pty::pty_write,
            pty::pty_resize,
            pty::pty_close,
            bridge::take_open_request,
            updater::update_check,
            updater::update_install,
            agent::agent_info,
            agent::agent_models,
            agent::agent_test,
            agent::agent_ask,
            agent::agent_stop,
            integrations::integrations_status,
            integrations::integration_connect,
            integrations::integration_disconnect,
            integrations::device_sign_in_start,
            integrations::device_sign_in_poll,
            integrations::repo_hosting,
            integrations::hosting_link,
            integrations::repo_pull_requests,
            integrations::launchpad,
            integrations::pull_request_create,
            integrations::pull_request_fetch,
            integrations::account_repos,
            integrations::open_url,
            commands::worktree_text,
            commands::worktree_save,
            commands::file_history,
            commands::blame,
            commands::file_at,
            commands::ignored_files,
            commands::stage_ignored,
            commands::stage_paths,
            commands::unstage_paths,
            commands::stage_all,
            commands::unstage_all,
            commands::apply_lines,
            commands::discard,
            commands::discard_all,
            commands::commit,
            commands::head_message,
            commands::pending_message,
            commands::create_branch,
            commands::delete_branch,
            commands::rename_branch,
            commands::set_upstream,
            commands::checkout,
            commands::merge,
            commands::rebase,
            commands::sequencer,
            commands::cherry_pick,
            commands::revert,
            commands::reset,
            commands::stash_push,
            commands::stash_apply,
            commands::stash_drop,
            commands::create_tag,
            commands::delete_tag,
            commands::undo_state,
            commands::undo_action,
            commands::identity,
            commands::set_identity,
            commands::remote_add,
            commands::remote_remove,
            commands::remote_set_url,
            commands::run_net_op,
            commands::cancel_op,
            commands::clone_repo,
            commands::conflict_load,
            commands::conflict_resolve_text,
            commands::conflict_resolve_whole,
            commands::rebase_plan,
            commands::rebase_run,
            commands::compose_snapshot,
            commands::compose_apply,
            commands::predict_conflicts,
            commands::worktree_add,
            commands::worktree_remove,
            commands::worktree_lock,
            commands::worktree_prune,
            commands::patch_export,
            commands::patch_text,
            commands::patch_check,
            commands::patch_apply,
            commands::workspaces_get,
            commands::workspaces_save,
            commands::workspace_summaries,
            commands::workspace_bulk,
            repo_tools::gitflow_status,
            repo_tools::gitflow_init,
            repo_tools::gitflow_configure,
            repo_tools::gitflow_start,
            repo_tools::gitflow_finish,
            repo_tools::gitflow_publish,
            repo_tools::lfs_info,
            repo_tools::lfs_install,
            repo_tools::lfs_patterns,
            repo_tools::lfs_track,
            repo_tools::lfs_untrack,
            repo_tools::lfs_files,
            repo_tools::lfs_fetch,
            repo_tools::lfs_pull,
            repo_tools::lfs_checkout,
            repo_tools::lfs_prune,
            repo_tools::lfs_locks,
            repo_tools::lfs_lock,
            repo_tools::lfs_unlock,
            repo_tools::submodules_list,
            repo_tools::submodule_add,
            repo_tools::submodule_init,
            repo_tools::submodule_update,
            repo_tools::submodule_sync,
            repo_tools::submodule_deinit,
            repo_tools::submodule_set_url,
            repo_tools::submodule_set_branch,
            repo_tools::sparse_status,
            repo_tools::sparse_set,
            repo_tools::sparse_add,
            repo_tools::sparse_disable,
            repo_tools::sparse_reapply,
            themes::themes_list,
            themes::theme_resolve,
            themes::themes_import,
            themes::themes_folder_open,
        ])
        .run(context)
        .expect("error while running tauri application");
}
