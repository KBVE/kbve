//! Tauri desktop integration.
//!
//! The desktop path is the same path as mobile: a window arrives as a
//! raw-window-handle and Bevy is handed a device built against it. Tauri's
//! window already implements the 0.6 handle traits, so hosting a game inside a
//! Tauri shell is [`BevyHost::new`] with that window -- no second copy of the
//! render-resource wiring, which is what the desktop and mobile halves of a
//! game otherwise end up maintaining side by side.
//!
//! The shell keeps ownership of its own event loop and calls `render()` on its
//! own timer, exactly as the mobile views do from CADisplayLink or
//! Choreographer.

use tauri::Runtime;

use crate::renderer::bevy_host::{BevyHost, HostConfig};

/// Build a host on a Tauri window.
///
/// The window is cloned into the host, which is what keeps the surface alive:
/// a Tauri window handle is refcounted, and the host outlives the call that
/// created it.
pub fn host_on_window<R, F>(
    window: &tauri::Window<R>,
    config: HostConfig,
    build: F,
) -> Result<BevyHost, String>
where
    R: Runtime,
    F: FnOnce(&mut bevy::app::App),
{
    let size = window
        .inner_size()
        .map_err(|err| format!("failed to read the tauri window size: {err}"))?;
    let scale = window
        .scale_factor()
        .map_err(|err| format!("failed to read the tauri scale factor: {err}"))?;

    let config = HostConfig {
        width: size.width.max(1),
        height: size.height.max(1),
        scale: scale as f32,
        ..config
    };

    Ok(BevyHost::new(window.clone(), config, build))
}
