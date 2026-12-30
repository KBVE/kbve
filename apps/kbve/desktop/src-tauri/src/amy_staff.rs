//! Tells the page why someone in Discord is not heard; who is staff is `kbve_desktop_core::amy_staff`.

use crate::auth::Auth;
use kbve_desktop_core::amy_staff::{self as staff, Lookup, Unheard};
pub use kbve_desktop_core::amy_staff::{forget, name_of, set_enabled};
use tauri::{AppHandle, Emitter, Manager};

/// Event saying, without naming them, why someone who spoke is not heard.
const UNHEARD_EVENT: &str = "discord-unheard";

/// Asks kbve.com about a speaker not yet known, off the caller, and tells the app when they are not heard.
pub fn look_up(app: &AppHandle, discord_id: &str) {
    let tell = |app: &AppHandle, why: Option<Unheard>| {
        if let Some(why) = why {
            let _ = app.emit(UNHEARD_EVENT, why);
        }
    };
    match staff::look_up(|| app.state::<Auth>().access(), discord_id) {
        Lookup::Known(why) => tell(app, why),
        Lookup::Asking(answer) => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { tell(&app, answer.await) });
        }
    }
}
