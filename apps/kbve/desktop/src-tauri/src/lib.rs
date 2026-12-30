pub mod actions;
pub mod agent_voice;
pub mod alert_watch;
pub mod amy_staff;
pub mod audio_feedback;
pub mod audio_toolkit;
pub mod auth;
pub mod clipboard;
pub mod commands;
pub mod dash;
pub mod devops;
pub mod discord_conversation;
pub mod display;
pub mod helpers;
pub mod input;
pub mod iot;
pub mod local_llm;
pub mod local_tts;
pub mod managers;
pub mod memory;
pub mod onichan;
pub mod onichan_conversation;
pub mod onichan_models;
pub mod overlay;
pub mod settings;
pub mod shortcut;
pub mod terminal;
pub mod tray;
pub mod tray_i18n;
pub mod utils;
pub mod vad_model;
mod views;
pub mod voice;

pub use kbve_desktop_core::{caught, context_mcp, discord, holding_lines, pty, report};
pub use kbve_handy::{cli, voice_commands};

use std::collections::HashMap;
use std::sync::Mutex;

/// Tracks toggle-mode shortcut activation state (binding_id -> is_active).
#[derive(Default)]
pub struct ShortcutToggleStates {
    pub active_toggles: HashMap<String, bool>,
}

pub type ManagedToggleState = Mutex<ShortcutToggleStates>;

/// Bring the main window to the foreground (used by the tray "settings" item).
fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

use auth::{
    auth_authorize_url, auth_complete, auth_loopback, auth_refresh, auth_restore, auth_session,
    auth_sign_out, auth_web_session, auth_web_session_cancel,
};
use devops::actor::Event;
use std::sync::Arc;
use tauri::{Emitter, Manager, State};
use tauri_specta::{collect_commands, Builder};
use terminal::{terminal_close, terminal_open, terminal_resize, terminal_write};
use tokio::sync::mpsc;
use views::{ViewCommand, ViewError, ViewManager, ViewSnapshot, ViewStatus};

#[tauri::command]
#[specta::specta]
fn greet(name: &str) -> String {
    format!("Hello, {}! Welcome to KBVE Desktop.", name)
}

/// Send a Start command to a view actor.
#[tauri::command]
#[specta::specta]
async fn view_start(id: String, manager: State<'_, Arc<ViewManager>>) -> Result<(), ViewError> {
    manager.send(&id, ViewCommand::Start).await
}

/// Send a Stop command to a view actor.
#[tauri::command]
#[specta::specta]
async fn view_stop(id: String, manager: State<'_, Arc<ViewManager>>) -> Result<(), ViewError> {
    manager.send(&id, ViewCommand::Stop).await
}

/// Get the current status of a view.
#[tauri::command]
#[specta::specta]
fn view_status(id: String, manager: State<'_, Arc<ViewManager>>) -> Result<ViewStatus, ViewError> {
    manager.status(&id)
}

/// Get a full snapshot of a view's state.
#[tauri::command]
#[specta::specta]
async fn view_snapshot(
    id: String,
    manager: State<'_, Arc<ViewManager>>,
) -> Result<ViewSnapshot, ViewError> {
    manager.snapshot(&id).await
}

/// Update a view's configuration.
#[tauri::command]
#[specta::specta]
async fn view_update_config(
    id: String,
    config: serde_json::Value,
    manager: State<'_, Arc<ViewManager>>,
) -> Result<(), ViewError> {
    manager.send(&id, ViewCommand::UpdateConfig(config)).await
}

/// List all registered views and their statuses.
#[tauri::command]
#[specta::specta]
fn view_list(manager: State<'_, Arc<ViewManager>>) -> Vec<(String, ViewStatus)> {
    manager.list()
}

/// Build the tauri-specta command collection. Kept as a free function so it can
/// be reused by the bindings-export path and the runtime invoke_handler.
fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new().commands(collect_commands![
        greet,
        view_start,
        view_stop,
        view_status,
        view_snapshot,
        view_update_config,
        view_list,
        terminal_open,
        terminal_write,
        terminal_resize,
        terminal_close,
        auth_authorize_url,
        auth_complete,
        auth_loopback,
        auth_web_session,
        auth_web_session_cancel,
        auth_session,
        auth_restore,
        auth_refresh,
        auth_sign_out,
        display::display_state,
        display::display_set,
        dash::kbve_request,
        dash::metrics_read,
        dash::feed_read,
        commands::report::report_page_error,
        commands::report::error_reports_enabled,
        commands::report::set_error_reports_enabled,
        // dictation: app/core
        commands::cancel_operation,
        commands::get_app_dir_path,
        commands::get_app_settings,
        commands::get_default_settings,
        commands::get_log_dir_path,
        commands::open_recordings_folder,
        commands::open_log_dir,
        commands::open_app_data_dir,
        commands::reset_app_data,
        // dictation: models
        commands::models::get_available_models,
        commands::models::get_model_info,
        commands::models::download_model,
        commands::models::delete_model,
        commands::models::set_active_model,
        commands::models::get_current_model,
        commands::models::get_transcription_model_status,
        commands::models::is_model_loading,
        commands::models::has_any_models_available,
        commands::models::has_any_models_or_downloads,
        commands::models::cancel_download,
        commands::models::get_recommended_first_model,
        // dictation: audio
        commands::audio::check_custom_sounds,
        commands::audio::update_microphone_mode,
        commands::audio::get_microphone_mode,
        commands::audio::get_available_microphones,
        commands::audio::set_selected_microphone,
        commands::audio::get_selected_microphone,
        commands::audio::get_available_output_devices,
        commands::audio::set_selected_output_device,
        commands::audio::get_selected_output_device,
        commands::audio::play_test_sound,
        commands::audio::set_clamshell_microphone,
        commands::audio::get_clamshell_microphone,
        commands::audio::is_recording,
        // dictation: transcription
        commands::transcription::set_model_unload_timeout,
        commands::transcription::get_model_load_status,
        commands::transcription::unload_model_manually,
        // dictation: shortcuts
        shortcut::change_binding,
        shortcut::reset_binding,
        shortcut::change_ptt_setting,
        shortcut::change_paste_method_setting,
        // onichan: assistant
        commands::onichan::onichan_enable,
        commands::onichan::onichan_disable,
        commands::onichan::onichan_is_active,
        commands::onichan::onichan_get_mode,
        commands::onichan::onichan_set_mode,
        commands::onichan::onichan_process_input,
        commands::onichan::onichan_speak,
        commands::onichan::onichan_clear_history,
        commands::onichan::onichan_get_history,
        commands::onichan::get_onichan_models,
        commands::onichan::get_onichan_llm_models,
        commands::onichan::get_onichan_tts_models,
        commands::onichan::download_onichan_model,
        commands::onichan::delete_onichan_model,
        commands::onichan::cancel_onichan_download,
        commands::onichan::load_local_llm,
        commands::onichan::unload_local_llm,
        commands::onichan::is_local_llm_loaded,
        commands::onichan::open_onichan_models_dir,
        commands::onichan::get_llm_engine,
        commands::onichan::set_llm_engine,
        commands::onichan::get_llm_endpoint,
        commands::onichan::set_llm_endpoint,
        commands::onichan::get_local_llm_model_name,
        commands::onichan::local_llm_chat,
        commands::onichan::load_local_tts,
        commands::onichan::unload_local_tts,
        commands::onichan::get_local_tts_model_name,
        commands::onichan::is_local_tts_loaded,
        commands::onichan::local_tts_speak,
        commands::onichan::get_tts_engine,
        commands::onichan::set_tts_engine,
        commands::onichan::get_zonos_voice,
        commands::onichan::set_zonos_voice,
        commands::onichan::get_zonos_speakers,
        commands::onichan::say_in_discord,
        commands::onichan::get_tts_endpoint,
        commands::onichan::set_tts_endpoint,
        commands::onichan::get_tts_http_config,
        commands::onichan::set_tts_http_config,
        commands::onichan::onichan_start_conversation,
        commands::onichan::onichan_stop_conversation,
        commands::onichan::onichan_is_conversation_running,
        // onichan: memory
        commands::memory::get_memory_status,
        commands::memory::query_all_memories,
        commands::memory::get_memory_count,
        commands::memory::clear_all_memories,
        commands::memory::list_embedding_models,
        commands::memory::load_embedding_model,
        commands::memory::get_current_embedding_model,
        commands::memory::unload_memory_model,
        commands::memory::browse_recent_memories,
        commands::memory::list_memory_users,
        // onichan: sidecar quick-config
        commands::sidecar_config::get_sidecar_quick_config,
        commands::sidecar_config::set_sidecar_quick_config_field,
        commands::sidecar_config::set_sidecar_quick_config_flag,
        // agent voice: spoken devops feedback
        commands::agent_voice::agent_voice_set_enabled,
        commands::agent_voice::agent_voice_is_enabled,
        commands::agent_voice::agent_voice_announce,
        // discord: voice bot + conversation
        commands::discord::discord_has_token,
        commands::discord::discord_get_token,
        commands::discord::discord_set_token,
        commands::discord::discord_clear_token,
        commands::discord::discord_connect_with_stored_token,
        commands::discord::discord_get_status,
        commands::discord::discord_get_guilds,
        commands::discord::discord_get_channels,
        commands::discord::discord_connect,
        commands::discord::discord_disconnect,
        commands::discord::discord_speak,
        commands::discord::discord_start_conversation,
        commands::discord::discord_stop_conversation,
        commands::discord::discord_is_conversation_running,
        commands::discord::discord_hears_staff,
        commands::discord::discord_set_hears_staff,
        // devops: dependencies + auth
        commands::devops::check_devops_dependencies,
        commands::devops::get_triage_issues,
        commands::devops::launch_cli_auth,
        // devops: tmux
        commands::devops::attach_tmux_session,
        commands::devops::list_tmux_sessions,
        commands::devops::reviewer_claims,
        commands::devops::get_tmux_session_metadata,
        commands::devops::create_tmux_session,
        commands::devops::kill_tmux_session,
        commands::devops::get_tmux_session_output,
        commands::devops::send_tmux_command,
        commands::devops::send_session_message,
        commands::devops::get_session_choice,
        commands::devops::answer_session_choice,
        commands::devops::send_tmux_keys,
        commands::devops::recover_tmux_sessions,
        commands::devops::restart_agent_in_session,
        commands::devops::recover_all_agent_sessions,
        commands::devops::is_tmux_running,
        commands::devops::start_master_session,
        commands::devops::open_tmux_terminal,
        // devops: git worktrees
        commands::devops::list_git_worktrees,
        commands::devops::get_git_worktree_info,
        commands::devops::check_worktree_collision,
        commands::devops::create_git_worktree,
        commands::devops::create_git_worktree_existing_branch,
        commands::devops::remove_git_worktree,
        commands::devops::prune_git_worktrees,
        commands::devops::stale_worktrees,
        commands::devops::llm_usage,
        commands::devops::clean_stale_worktrees,
        commands::devops::get_git_repo_root,
        commands::devops::get_git_default_branch,
        commands::devops::suggest_local_repo_path,
        // devops: github
        commands::devops::check_gh_auth,
        commands::devops::gitlab_allowances,
        commands::devops::list_github_issues,
        commands::devops::get_github_issue,
        commands::devops::get_github_issue_with_agent,
        commands::devops::create_github_issue,
        commands::devops::comment_on_github_issue,
        commands::devops::assign_agent_to_issue,
        commands::devops::list_github_issue_comments,
        commands::devops::update_github_issue_labels,
        commands::devops::close_github_issue,
        commands::devops::reopen_github_issue,
        commands::devops::list_github_prs,
        commands::devops::get_github_pr,
        commands::devops::get_github_pr_status,
        commands::devops::create_github_pr,
        commands::devops::merge_github_pr,
        commands::devops::close_github_pr,
        // devops: agent orchestration
        commands::devops::spawn_agent,
        commands::devops::list_agent_statuses,
        commands::devops::cleanup_agent,
        commands::devops::create_pr_from_agent,
        commands::devops::complete_agent_work,
        commands::devops::check_and_cleanup_merged_pr,
        commands::devops::get_current_machine_id,
        commands::devops::list_local_agent_statuses,
        commands::devops::list_remote_agent_statuses,
        commands::devops::toggle_agent_enabled,
        commands::devops::get_enabled_agents,
        commands::devops::set_enabled_agents,
        commands::devops::get_sandbox_enabled,
        commands::devops::set_sandbox_enabled,
        // devops: epics
        commands::devops::create_epic,
        commands::devops::create_sub_issues,
        commands::devops::update_epic_progress,
        commands::devops::spawn_agent_from_issue,
        commands::devops::spawn_mr_agent,
        commands::devops::unionize_sessions,
        commands::devops::devops_workflows,
        commands::devops::devops_dismiss_workflow,
        commands::devops::devops_approve_ticket,
        commands::devops::devops_request_takeover,
        commands::devops::complete_agent_work_with_pr,
        commands::devops::plan_epic_from_markdown,
        commands::devops::list_epic_plan_templates,
        commands::devops::start_epic_orchestration,
        commands::devops::get_epic_phase_status,
        commands::devops::load_epic,
        commands::devops::load_epic_for_recovery,
        commands::devops::update_epic_phase_status_on_github,
        commands::devops::mark_epic_phase_status,
        // devops: epic state persistence
        commands::devops::get_active_epic_state,
        commands::devops::set_active_epic_state,
        commands::devops::set_active_epic_from_recovery,
        commands::devops::clear_active_epic_state,
        commands::devops::sync_active_epic_state,
        commands::devops::update_epic_sub_issue_agent,
        commands::devops::set_epic_local_repo_path,
        commands::devops::on_pipeline_item_complete,
        commands::devops::merge_ready_pr,
        commands::devops::process_ready_prs,
        // devops: docker sandbox
        commands::devops::is_docker_available,
        commands::devops::spawn_sandbox,
        commands::devops::get_sandbox_status,
        commands::devops::get_sandbox_logs,
        commands::devops::stop_sandbox,
        commands::devops::remove_sandbox,
        commands::devops::list_sandboxes,
        // devops: devcontainer
        commands::devops::is_devcontainer_cli_available,
        commands::devops::setup_devcontainer,
        commands::devops::start_devcontainer,
        commands::devops::exec_in_devcontainer,
        // devops: agent network
        commands::devops::ensure_agent_network,
        commands::devops::get_agent_network_info,
        commands::devops::list_network_containers,
        // devops: pipeline
        commands::devops::assign_issue_to_agent_pipeline,
        commands::devops::skip_issue,
        commands::devops::list_pipeline_items,
        commands::devops::get_pipeline_history,
        commands::devops::get_pipeline_summary,
        commands::devops::detect_and_link_prs,
        commands::devops::sync_all_pr_statuses,
        commands::devops::update_pipeline_item_pr_status,
        commands::devops::get_pipeline_item,
        commands::devops::find_pipeline_item_by_issue,
        commands::devops::find_pipeline_item_by_session,
        commands::devops::link_pr_to_pipeline_item,
        commands::devops::archive_pipeline_item,
        commands::devops::remove_pipeline_item,
        commands::devops::check_sessions_for_prs,
        commands::devops::cleanup_orphaned_containers,
        commands::devops::check_claude_auth_volume,
        commands::devops::launch_claude_auth_setup,
        alert_watch::alerts_watched,
        alert_watch::alerts_refresh_done,
        commands::iot::iot_scan,
        commands::iot::iot_connect,
        commands::iot::iot_disconnect,
        commands::iot::iot_snapshot,
        commands::iot::iot_set_backlight,
    ])
}

/// The app's log, with its errors also reported to metrics.kbve.com.
fn start_logging(app: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let (plugin, level, logger) = tauri_plugin_log::Builder::new()
        .level(log::LevelFilter::Info)
        .level_for("kbve_desktop_lib", log::LevelFilter::Debug)
        .level_for("kbve_desktop_core", log::LevelFilter::Debug)
        .level_for("kbve_handy", log::LevelFilter::Debug)
        .split(app)?;
    app.plugin(plugin)?;
    tauri_plugin_log::attach_logger(level, Box::new(report::ReportingLogger(logger)))?;
    let version = app.package_info().version.to_string();
    report::start(&version, settings::get_settings(app).error_reports_enabled);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    devops::tmux::clear_colour_opt_outs();
    let builder = specta_builder();

    #[cfg(debug_assertions)]
    builder
        .export(
            specta_typescript::Typescript::default()
                .header("// @ts-nocheck — generated file; emits unused helpers this app does not consume.")
                .bigint(specta_typescript::BigIntExportBehavior::Number),
            "../src/bindings.ts",
        )
        .expect("failed to export typescript bindings");

    #[allow(unused_mut)]
    let mut app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_macos_permissions::init());

    #[cfg(target_os = "macos")]
    {
        app = app.plugin(tauri_nspanel::init());
    }

    #[cfg(desktop)]
    {
        app = app
            .plugin(tauri_plugin_global_shortcut::Builder::new().build())
            .plugin(tauri_plugin_autostart::init(
                tauri_plugin_autostart::MacosLauncher::LaunchAgent,
                None,
            ));
    }

    app.manage(iot::BleSession::new())
        .manage(auth::init())
        .setup(|app| {
            start_logging(app.handle())?;
            display::apply_at_launch(app.handle());
            if let Err(e) = devops::master::handy_bin_dir() {
                log::warn!("handy shim: {}", e);
            }
            std::thread::spawn(devops::tmux::prepare_server_colour);
            let handle = app.handle().clone();
            let manager = Arc::new(ViewManager::new(handle));
            app.manage(manager.clone());

            // Defer view registration to run inside the Tokio runtime
            tauri::async_runtime::spawn(async move {
                views::register_all(&manager);
            });

            let (tx, rx) = mpsc::channel(256);
            let pty_manager = Arc::new(pty::PtyManager::new(tx));
            app.manage(pty_manager);
            terminal::spawn_event_pump(app.handle().clone(), rx);

            // Dictation engine: keyboard-sim state + the three managers.
            // Order matters: TranscriptionManager depends on ModelManager.
            let dict_handle = app.handle().clone();
            app.manage(input::EnigoState::new().expect("Failed to initialize input state (Enigo)"));
            let recording_manager = Arc::new(
                managers::audio::AudioRecordingManager::new(&dict_handle)
                    .expect("Failed to initialize recording manager"),
            );
            let model_manager = Arc::new(
                managers::model::ModelManager::new(&dict_handle)
                    .expect("Failed to initialize model manager"),
            );
            let transcription_manager = Arc::new(
                managers::transcription::TranscriptionManager::new(
                    &dict_handle,
                    model_manager.clone(),
                )
                .expect("Failed to initialize transcription manager"),
            );
            app.manage(recording_manager);
            app.manage(model_manager);
            app.manage(transcription_manager.clone());
            app.manage(ManagedToggleState::default());

            // Register the global dictation hotkeys (transcribe / cancel).
            shortcut::init_shortcuts(&dict_handle);

            // Onichan pillar: local LLM/TTS/vector-memory sidecar drivers +
            // the STT->LLM->TTS orchestration. Sidecar binaries are staged by
            // src-tauri/sidecars/build.sh (dev) or bundled as resources (prod).
            let sidecar_triple = if cfg!(target_os = "macos") {
                if cfg!(target_arch = "aarch64") {
                    "aarch64-apple-darwin"
                } else {
                    "x86_64-apple-darwin"
                }
            } else if cfg!(target_os = "linux") {
                if cfg!(target_arch = "aarch64") {
                    "aarch64-unknown-linux-gnu"
                } else {
                    "x86_64-unknown-linux-gnu"
                }
            } else {
                "x86_64-pc-windows-msvc"
            };
            let sidecar_res_dir = dict_handle.path().resource_dir().ok();
            let sidecar_path = |name: &str| -> std::path::PathBuf {
                let file = format!("{}-{}", name, sidecar_triple);
                if cfg!(debug_assertions) {
                    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("sidecars")
                        .join(&file)
                } else if let Some(dir) = &sidecar_res_dir {
                    dir.join(&file)
                } else {
                    std::path::PathBuf::from(&file)
                }
            };

            let onichan_manager = Arc::new(onichan::OnichanManager::new(&dict_handle));
            let onichan_model_manager = Arc::new(
                onichan_models::OnichanModelManager::new(&dict_handle)
                    .expect("Failed to initialize onichan model manager"),
            );
            let local_llm_manager = Arc::new(local_llm::LocalLlmManager::new(
                sidecar_path("llm-sidecar"),
                sidecar_path("mistralrs-sidecar"),
                sidecar_path("rmlx"),
            ));
            {
                use tauri_plugin_store::StoreExt;
                let store_engine = dict_handle
                    .store("sidecar_config.json")
                    .ok()
                    .and_then(|s| s.get("llm_engine"))
                    .and_then(|v| v.as_str().map(String::from));
                if let Some(engine) = store_engine {
                    let _ = local_llm_manager
                        .set_engine(local_llm::LlmEngine::from_str_or_default(&engine));
                }
                if let Ok(store) = dict_handle.store("sidecar_config.json") {
                    if let Some(url) = store
                        .get("llm_endpoint_url")
                        .and_then(|v| v.as_str().map(String::from))
                    {
                        local_llm_manager.set_endpoint_url(url);
                    }
                    local_llm_manager.set_context_size(
                        store
                            .get("llm_context_size")
                            .and_then(|v| v.as_u64())
                            .and_then(|n| u32::try_from(n).ok()),
                    );
                }
            }
            let local_tts_manager = Arc::new(local_tts::LocalTtsManager::new(
                sidecar_path("tts-sidecar"),
                sidecar_path("kokoro-sidecar"),
                sidecar_path("zonos3-server"),
            ));
            if let Ok(dir) = dict_handle.path().app_data_dir() {
                local_tts_manager.set_zonos_dir(dir.join("onichan_models").join("ZONOS3-Mini"));
            }
            {
                use tauri_plugin_store::StoreExt;
                if let Ok(store) = dict_handle.store("sidecar_config.json") {
                    if let Some(engine) = store
                        .get("tts_engine")
                        .and_then(|v| v.as_str().map(String::from))
                    {
                        local_tts_manager
                            .set_engine(local_tts::TtsEngine::from_str_or_default(&engine));
                    }
                    if let Some(url) = store
                        .get("tts_endpoint_url")
                        .and_then(|v| v.as_str().map(String::from))
                    {
                        local_tts_manager.set_endpoint_url(url);
                    }
                    if let Some(model) = store
                        .get("tts_http_model")
                        .and_then(|v| v.as_str().map(String::from))
                    {
                        local_tts_manager.set_http_model(model);
                    }
                    if let Some(voice) = store
                        .get("tts_http_voice")
                        .and_then(|v| v.as_str().map(String::from))
                    {
                        local_tts_manager.set_http_voice(voice);
                    }
                }
            }
            let memory_dir = kbve_context::default_dir()
                .or_else(|| {
                    dict_handle
                        .path()
                        .app_data_dir()
                        .ok()
                        .map(|d| d.join("context"))
                })
                .unwrap_or_else(|| std::path::PathBuf::from("context"));
            let legacy_memory = dict_handle.path().data_dir().ok().map(|d| memory::Legacy {
                lancedb: d.join("onichan_memory").join("lancedb"),
                sidecar: sidecar_path("memory-sidecar"),
            });
            let memory_manager = Arc::new(memory::MemoryManager::new(memory_dir, legacy_memory));

            onichan_manager.set_llm_manager(local_llm_manager.clone());
            onichan_manager.set_tts_manager(local_tts_manager.clone());
            onichan_manager.set_memory_manager(memory_manager.clone());

            let onichan_conversation_manager =
                Arc::new(onichan_conversation::OnichanConversationManager::new(
                    &dict_handle,
                    transcription_manager.clone(),
                    onichan_manager.clone(),
                ));

            // Discord pillar: serenity/songbird voice bot sidecar + the
            // voice-channel conversation loop (Discord audio -> STT ->
            // Onichan -> TTS -> Discord voice).
            let discord_manager = Arc::new(discord::DiscordManager::new(sidecar_path(
                "discord-sidecar",
            )));
            let discord_conversation_manager =
                Arc::new(discord_conversation::DiscordConversationManager::new(
                    &dict_handle,
                    transcription_manager.clone(),
                    onichan_manager.clone(),
                    discord_manager.clone(),
                ));
            discord_conversation_manager.set_memory_manager(memory_manager.clone());

            // Unified voice engine + spoken agent feedback.
            let voice_engine: Arc<dyn voice::VoiceEngine> =
                Arc::new(voice::PairedVoiceEngine::new(
                    transcription_manager.clone(),
                    local_tts_manager.clone(),
                ));
            amy_staff::set_enabled(settings::get_settings(app.handle()).amy_hears_staff);
            let agent_voice_manager = Arc::new(agent_voice::AgentVoiceManager::new(
                &dict_handle,
                voice_engine.clone(),
                discord_manager.clone(),
            ));

            app.manage(onichan_manager);
            app.manage(onichan_model_manager);
            app.manage(local_llm_manager);
            app.manage(local_tts_manager);
            app.manage(memory_manager);
            app.manage(onichan_conversation_manager);
            app.manage(discord_manager);
            app.manage(discord_conversation_manager);
            app.manage(voice_engine);
            agent_voice::register(agent_voice_manager.clone());
            app.manage(agent_voice_manager);

            // System tray reflecting recording state (idle/recording/transcribing).
            let initial_theme = tray::get_current_theme(&dict_handle);
            let initial_icon_path = tray::get_icon_path(initial_theme, tray::TrayIconState::Idle);
            if let Ok(icon_abs) = dict_handle
                .path()
                .resolve(initial_icon_path, tauri::path::BaseDirectory::Resource)
            {
                if let Ok(image) = tauri::image::Image::from_path(icon_abs) {
                    match tauri::tray::TrayIconBuilder::new()
                        .icon_templated(image)
                        .show_menu_on_left_click(true)
                        .on_menu_event(|app, event| match event.id.as_ref() {
                            "settings" => show_main_window(app),
                            "cancel" => utils::cancel_current_operation(app),
                            "quit" => app.exit(0),
                            _ => {}
                        })
                        .build(&dict_handle)
                    {
                        Ok(tray) => {
                            app.manage(tray);
                            utils::update_tray_menu(
                                &dict_handle,
                                &utils::TrayIconState::Idle,
                                None,
                            );
                        }
                        Err(e) => log::warn!("Failed to build tray icon: {}", e),
                    }
                }
            }

            // Hidden recording overlay window (shown during record/transcribe).
            utils::create_recording_overlay(&dict_handle);

            let teller = app.handle().clone();
            let (sessions, actor) = devops::actor::new(move |event| {
                let _ = match event {
                    Event::Trouble(why) => teller.emit("devops-sessions-trouble", why),
                    Event::Sessions(all) => teller.emit("devops-sessions-updated", all),
                };
            });
            tauri::async_runtime::spawn(actor);
            app.manage(sessions);
            devops::ci_watch::spawn(agent_voice::announce_event);
            devops::worker_snapshot::spawn();
            alert_watch::spawn(app.handle().clone());

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                // The page refreshes the session for the alert watch, so on macOS it outlives its window.
                tauri::WindowEvent::CloseRequested { api, .. } if cfg!(target_os = "macos") => {
                    api.prevent_close();
                    let _ = window.hide();
                }
                tauri::WindowEvent::Focused(true) => alert_watch::nudge(alert_watch::Nudge::Shown),
                _ => {}
            }
        })
        .invoke_handler(builder.invoke_handler())
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, _event| {
            if let tauri::RunEvent::Exit = _event {
                devops::worker_snapshot::stop();
            }
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                show_main_window(_app);
            }
        });
}

#[cfg(test)]
mod bindings_export {
    /// Regenerates src/bindings.ts from the current command set.
    /// Run with `cargo test export_bindings` (or it runs on `cargo test`).
    #[test]
    fn export_bindings() {
        super::specta_builder()
            .export(
                specta_typescript::Typescript::default()
                    .header("// @ts-nocheck — generated file; emits unused helpers this app does not consume.")
                    .bigint(specta_typescript::BigIntExportBehavior::Number),
                "../src/bindings.ts",
            )
            .expect("failed to export typescript bindings");
    }
}
