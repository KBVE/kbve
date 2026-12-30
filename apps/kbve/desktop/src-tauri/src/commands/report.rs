use crate::settings::{get_settings, write_settings};
use kbve_desktop_core::report;
use tauri::AppHandle;

/// An error nothing in the page caught.
#[tauri::command]
#[specta::specta]
pub fn report_page_error(kind: String, message: String, stack: String) {
    report::from_page(&kind, &message, &stack);
}

#[tauri::command]
#[specta::specta]
pub fn error_reports_enabled(app: AppHandle) -> bool {
    get_settings(&app).error_reports_enabled
}

#[tauri::command]
#[specta::specta]
pub fn set_error_reports_enabled(app: AppHandle, enabled: bool) {
    let mut settings = get_settings(&app);
    settings.error_reports_enabled = enabled;
    write_settings(&app, settings);
    report::set_on(enabled);
}
