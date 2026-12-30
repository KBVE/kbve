//! Notifies the owner of each alert that starts firing, whether or not the page is awake.
//! The page alone refreshes the session: this only asks it to, by event.

use crate::auth::Auth;
use kbve_desktop_core::alert_watch::{self as watch, Notice, SignedIn};
pub use kbve_desktop_core::alert_watch::{nudge, Nudge};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager};

const REFRESH_EVENT: &str = "alerts://refresh-session";
const WATCHED_EVENT: &str = "alerts://watched";
const FIRING: &str = "/dashboard/clickhouse/v1/alerts/firing";

static WATCHED: AtomicBool = AtomicBool::new(false);

struct App(AppHandle);

impl watch::Outside for App {
    fn now(&self) -> i64 {
        chrono::Utc::now().timestamp_millis()
    }
    fn signed_in(&self) -> Option<SignedIn> {
        self.0.state::<Auth>().signed_in()
    }
    fn firing(&self, token: &str) -> Result<(u16, String), String> {
        let body = r#"{"minutes":60}"#.to_string();
        let json = Some("application/json".to_string());
        kbve_desktop_core::dash::send(reqwest::Method::POST, FIRING, Some(body), json, token)
            .map(|r| (r.status, r.body))
    }
    fn ask_page(&self, force: bool) {
        if let Err(e) = self.0.emit_to("main", REFRESH_EVENT, force) {
            log::warn!("alert watch: the page was not asked to refresh: {e}");
        }
    }
    fn notify(&self, notice: Notice) {
        crate::devops::notify::owner(&notice.title, &notice.body);
    }
    fn watched(&self, watched: bool) {
        if WATCHED.swap(watched, Ordering::Relaxed) != watched {
            let _ = self.0.emit_to("main", WATCHED_EVENT, watched);
        }
    }
}

pub fn spawn(app: AppHandle) {
    watch::spawn(App(app));
}

/// Whether a newly firing alert would be noticed: signed in, allowed, and with a usable token.
#[tauri::command]
#[specta::specta]
pub fn alerts_watched() -> bool {
    WATCHED.load(Ordering::Relaxed)
}

/// The page has refreshed and saved the session as asked, or could not.
#[tauri::command]
#[specta::specta]
pub fn alerts_refresh_done() {
    nudge(Nudge::PageDone);
}
