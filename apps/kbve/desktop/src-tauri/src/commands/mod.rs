pub mod agent_voice;
pub mod audio;
pub mod devops;
pub mod discord;
pub mod iot;
pub mod memory;
pub mod models;
pub mod onichan;
pub mod report;
pub mod sidecar_config;
pub mod transcription;

use crate::settings::{get_settings, AppSettings, SETTINGS_STORE_PATH};
use crate::utils::cancel_current_operation;
use log::info;
use std::fs;
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_store::StoreExt;

/// Runs blocking work (subprocesses, locks, sidecar IPC, disk) on tokio's blocking pool,
/// off both the main thread and the async workers.
pub(crate) async fn blocking<R: Send + 'static>(work: impl FnOnce() -> R + Send + 'static) -> R {
    match tokio::task::spawn_blocking(work).await {
        Ok(value) => value,
        Err(err) => std::panic::resume_unwind(err.into_panic()),
    }
}

#[tauri::command]
#[specta::specta]
pub fn cancel_operation(app: AppHandle) {
    cancel_current_operation(&app);
}

#[tauri::command]
#[specta::specta]
pub fn get_app_dir_path(app: AppHandle) -> Result<String, String> {
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed to get app data directory: {}", e))?;

    Ok(app_data_dir.to_string_lossy().to_string())
}

#[tauri::command]
#[specta::specta]
pub fn get_app_settings(app: AppHandle) -> Result<AppSettings, String> {
    Ok(get_settings(&app))
}

#[tauri::command]
#[specta::specta]
pub fn get_default_settings() -> Result<AppSettings, String> {
    Ok(crate::settings::get_default_settings())
}

#[tauri::command]
#[specta::specta]
pub fn get_log_dir_path(app: AppHandle) -> Result<String, String> {
    let log_dir = app
        .path()
        .app_log_dir()
        .map_err(|e| format!("Failed to get log directory: {}", e))?;

    Ok(log_dir.to_string_lossy().to_string())
}

#[specta::specta]
#[tauri::command]
pub fn open_recordings_folder(app: AppHandle) -> Result<(), String> {
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed to get app data directory: {}", e))?;

    let recordings_dir = app_data_dir.join("recordings");
    let path = recordings_dir.to_string_lossy().as_ref().to_string();
    app.opener()
        .open_path(path, None::<String>)
        .map_err(|e| format!("Failed to open recordings folder: {}", e))?;

    Ok(())
}

#[specta::specta]
#[tauri::command]
pub fn open_log_dir(app: AppHandle) -> Result<(), String> {
    let log_dir = app
        .path()
        .app_log_dir()
        .map_err(|e| format!("Failed to get log directory: {}", e))?;

    let path = log_dir.to_string_lossy().as_ref().to_string();
    app.opener()
        .open_path(path, None::<String>)
        .map_err(|e| format!("Failed to open log directory: {}", e))?;

    Ok(())
}

#[specta::specta]
#[tauri::command]
pub fn open_app_data_dir(app: AppHandle) -> Result<(), String> {
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed to get app data directory: {}", e))?;

    let path = app_data_dir.to_string_lossy().as_ref().to_string();
    app.opener()
        .open_path(path, None::<String>)
        .map_err(|e| format!("Failed to open app data directory: {}", e))?;

    Ok(())
}

/// Reset the app to a fresh state by deleting all data, models, and settings.
#[specta::specta]
#[tauri::command]
pub async fn reset_app_data(app: AppHandle) -> Result<(), String> {
    blocking(move || {
        let app_data_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| format!("Failed to get app data directory: {}", e))?;

        info!("Resetting app data at {:?}", app_data_dir);

        let models_dir = app_data_dir.join("models");
        if models_dir.exists() {
            fs::remove_dir_all(&models_dir)
                .map_err(|e| format!("Failed to delete models directory: {}", e))?;
        }

        let recordings_dir = app_data_dir.join("recordings");
        if recordings_dir.exists() {
            fs::remove_dir_all(&recordings_dir)
                .map_err(|e| format!("Failed to delete recordings directory: {}", e))?;
        }

        let store = app
            .store(SETTINGS_STORE_PATH)
            .map_err(|e| format!("Failed to access settings store: {}", e))?;
        store.clear();
        let _ = store.save();

        info!("App data reset complete. App should be restarted.");
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::blocking;
    use std::time::{Duration, Instant};

    #[tokio::test(flavor = "current_thread")]
    async fn blocking_work_leaves_the_async_worker_free() {
        let started = Instant::now();
        let slow = blocking(|| {
            std::thread::sleep(Duration::from_millis(200));
            7
        });
        let ticks = async {
            let mut n = 0;
            while started.elapsed() < Duration::from_millis(150) {
                tokio::time::sleep(Duration::from_millis(10)).await;
                n += 1;
            }
            n
        };
        let (value, ticks) = tokio::join!(slow, ticks);
        assert_eq!(value, 7);
        assert!(ticks >= 5, "the only async worker stalled: {ticks} ticks");
    }
}
