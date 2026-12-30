//! Which screen the main window opens on and how it fills it, applied at every launch.
//! Screens are known by a local id from their vendor, model and serial, so a choice
//! survives a screen being unplugged, renamed or moved.

use crate::settings::{get_settings, write_settings};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, Monitor, WebviewWindow};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum WindowMode {
    /// Opens at its own size, centred on the chosen screen.
    #[default]
    Window,
    /// A window covering the screen's usable area, menu bar and dock left visible.
    Fill,
    /// The OS's own full screen, in a space of its own.
    Fullscreen,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct KnownScreen {
    pub id: String,
    pub name: String,
    pub builtin: bool,
    /// Pixels the screen draws.
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct DisplayPrefs {
    pub mode: WindowMode,
    /// A [`KnownScreen::id`]; `None` leaves the window where it opens.
    pub screen: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct DisplayState {
    pub prefs: DisplayPrefs,
    pub screens: Vec<KnownScreen>,
    pub current: Option<String>,
}

/// One connected screen as the OS describes it, in global points.
#[derive(Debug, Clone, PartialEq)]
struct Hardware {
    id: String,
    builtin: bool,
    x: f64,
    y: f64,
}

#[cfg(target_os = "macos")]
fn hardware() -> Vec<Hardware> {
    #[repr(C)]
    struct Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGGetActiveDisplayList(max: u32, ids: *mut u32, count: *mut u32) -> i32;
        fn CGDisplayBounds(id: u32) -> Rect;
        fn CGDisplayIsBuiltin(id: u32) -> u32;
        fn CGDisplayVendorNumber(id: u32) -> u32;
        fn CGDisplayModelNumber(id: u32) -> u32;
        fn CGDisplaySerialNumber(id: u32) -> u32;
    }
    let mut ids = [0u32; 16];
    let mut count = 0u32;
    // SAFETY: the buffer holds 16 ids and CoreGraphics writes at most `max` of them.
    if unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut count) } != 0 {
        return Vec::new();
    }
    ids[..count as usize]
        .iter()
        .map(|&d| {
            // SAFETY: plain queries on display ids CoreGraphics just returned.
            unsafe {
                let b = CGDisplayBounds(d);
                Hardware {
                    id: format!(
                        "{}:{}:{}",
                        CGDisplayVendorNumber(d),
                        CGDisplayModelNumber(d),
                        CGDisplaySerialNumber(d)
                    ),
                    builtin: CGDisplayIsBuiltin(d) != 0,
                    x: b.x,
                    y: b.y,
                }
            }
        })
        .collect()
}

#[cfg(not(target_os = "macos"))]
fn hardware() -> Vec<Hardware> {
    Vec::new()
}

fn name_of(m: &Monitor) -> String {
    m.name().cloned().unwrap_or_default()
}

/// The maker behind an EDID vendor number, from its three-letter PNP code.
fn maker(vendor: u32) -> Option<&'static str> {
    let letter = |shift: u32| (b'A' - 1 + ((vendor >> shift) & 0x1f) as u8) as char;
    let code: String = [letter(10), letter(5), letter(0)].iter().collect();
    Some(match code.as_str() {
        "APP" => "Apple",
        "GSM" => "LG",
        "DEL" => "Dell",
        "SAM" | "SEC" => "Samsung",
        "ACI" | "AUS" => "ASUS",
        "BNQ" => "BenQ",
        "HWP" => "HP",
        "LEN" => "Lenovo",
        "AOC" => "AOC",
        "MSI" => "MSI",
        "GBT" => "Gigabyte",
        "VSC" => "ViewSonic",
        "PHL" => "Philips",
        "ENC" => "Eizo",
        "SNY" => "Sony",
        _ => return None,
    })
}

/// The OS name, unless it is only a placeholder; then the maker and screen kind.
fn friendly(name: &str, hw: Option<&Hardware>) -> String {
    if !name.is_empty() && !name.starts_with("Monitor #") {
        return name.to_string();
    }
    match hw {
        Some(h) if h.builtin => "Built-in display".to_string(),
        Some(h) => {
            let vendor = h.id.split(':').next().and_then(|v| v.parse().ok());
            match vendor.and_then(maker) {
                Some(m) => format!("{m} display"),
                None => "External display".to_string(),
            }
        }
        None if name.is_empty() => "Unnamed screen".to_string(),
        None => name.to_string(),
    }
}

/// The hardware behind a monitor: the one at the same origin in points, else none.
fn match_hardware<'a>(m: &Monitor, hw: &'a [Hardware]) -> Option<&'a Hardware> {
    let s = m.scale_factor();
    let (x, y) = (m.position().x as f64 / s, m.position().y as f64 / s);
    hw.iter()
        .find(|h| (h.x - x).abs() < 1.0 && (h.y - y).abs() < 1.0)
}

fn describe(m: &Monitor, hw: &[Hardware]) -> KnownScreen {
    let raw = name_of(m);
    let found = match_hardware(m, hw);
    let name = friendly(&raw, found);
    KnownScreen {
        id: found
            .map(|h| h.id.clone())
            .unwrap_or_else(|| format!("name:{raw}")),
        builtin: found.is_some_and(|h| h.builtin),
        width: m.size().width,
        height: m.size().height,
        scale: m.scale_factor(),
        connected: true,
        name,
    }
}

/// Every screen seen so far, the connected ones refreshed, newest facts winning.
fn merge(known: &[KnownScreen], now: &[KnownScreen]) -> Vec<KnownScreen> {
    let mut out: Vec<KnownScreen> = now.to_vec();
    for k in known {
        if !out.iter().any(|n| n.id == k.id) {
            out.push(KnownScreen {
                connected: false,
                ..k.clone()
            });
        }
    }
    out
}

/// Centres `win` on a screen's usable area, in global points.
fn centred(area: (f64, f64, f64, f64), win: (f64, f64)) -> (f64, f64) {
    let off = |a: f64, w: f64| ((a - w) / 2.0).max(0.0);
    (area.0 + off(area.2, win.0), area.1 + off(area.3, win.1))
}

fn usable_area(m: &Monitor) -> (f64, f64, f64, f64) {
    let s = m.scale_factor();
    let a = m.work_area();
    (
        a.position.x as f64 / s,
        a.position.y as f64 / s,
        a.size.width as f64 / s,
        a.size.height as f64 / s,
    )
}

fn monitor_for(window: &WebviewWindow, id: &str) -> Option<Monitor> {
    let hw = hardware();
    window
        .available_monitors()
        .ok()?
        .into_iter()
        .find(|m| describe(m, &hw).id == id)
}

fn place(window: &WebviewWindow, prefs: &DisplayPrefs) -> Result<(), String> {
    let err = |e: tauri::Error| e.to_string();
    if window.is_fullscreen().unwrap_or(false) && prefs.mode != WindowMode::Fullscreen {
        window.set_fullscreen(false).map_err(err)?;
    }
    let target = match prefs.screen.as_deref() {
        Some(id) => monitor_for(window, id).or_else(|| {
            log::info!("screen {id} not connected; using the window's own screen");
            None
        }),
        None => None,
    }
    .or_else(|| window.current_monitor().ok().flatten());
    let Some(m) = target else {
        return Ok(());
    };
    let area = usable_area(&m);
    match prefs.mode {
        WindowMode::Fill => {
            window
                .set_position(LogicalPosition::new(area.0, area.1))
                .map_err(err)?;
            window
                .set_size(LogicalSize::new(area.2, area.3))
                .map_err(err)?;
        }
        WindowMode::Window | WindowMode::Fullscreen => {
            let s = window.scale_factor().map_err(err)?;
            let size = window.outer_size().map_err(err)?;
            let (x, y) = centred(area, (size.width as f64 / s, size.height as f64 / s));
            window
                .set_position(LogicalPosition::new(x, y))
                .map_err(err)?;
            if prefs.mode == WindowMode::Fullscreen {
                window.set_fullscreen(true).map_err(err)?;
            }
        }
    }
    Ok(())
}

fn prefs(app: &AppHandle) -> DisplayPrefs {
    let s = get_settings(app);
    DisplayPrefs {
        mode: s.window_mode,
        screen: s.window_screen,
    }
}

/// Lists the connected screens and records them beside those seen before.
fn refresh(app: &AppHandle, window: &WebviewWindow) -> Vec<KnownScreen> {
    let hw = hardware();
    let now: Vec<KnownScreen> = window
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| describe(m, &hw))
        .collect();
    let mut s = get_settings(app);
    let all = merge(&s.known_screens, &now);
    let screen = by_id(s.window_screen.as_deref(), &all, &hw, window);
    if all != s.known_screens || screen != s.window_screen {
        s.known_screens = all.clone();
        s.window_screen = screen;
        write_settings(app, s);
    }
    all
}

/// A screen saved by its OS name, as early versions did, turned into its id.
fn by_id(
    saved: Option<&str>,
    known: &[KnownScreen],
    hw: &[Hardware],
    window: &WebviewWindow,
) -> Option<String> {
    let saved = saved?;
    if known.iter().any(|k| k.id == saved) {
        return Some(saved.to_string());
    }
    window
        .available_monitors()
        .ok()
        .and_then(|ms| {
            ms.iter()
                .find(|m| name_of(m) == saved)
                .map(|m| describe(m, hw).id)
        })
        .or(Some(saved.to_string()))
}

/// Called once the main window exists.
pub fn apply_at_launch(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else {
        return;
    };
    refresh(app, &w);
    let p = prefs(app);
    if p.mode == WindowMode::Window && p.screen.is_none() {
        return;
    }
    if let Err(e) = place(&w, &p) {
        log::warn!("display preferences not applied: {e}");
    }
}

#[tauri::command]
#[specta::specta]
pub fn display_state(app: AppHandle) -> Result<DisplayState, String> {
    let w = app.get_webview_window("main").ok_or("no main window")?;
    let screens = refresh(&app, &w);
    let hw = hardware();
    let current = w
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| describe(&m, &hw).id);
    Ok(DisplayState {
        prefs: prefs(&app),
        screens,
        current,
    })
}

#[tauri::command]
#[specta::specta]
pub fn display_set(app: AppHandle, prefs: DisplayPrefs) -> Result<(), String> {
    let prefs = DisplayPrefs {
        screen: prefs.screen.filter(|n| !n.is_empty()),
        ..prefs
    };
    let mut s = get_settings(&app);
    s.window_mode = prefs.mode;
    s.window_screen = prefs.screen.clone();
    write_settings(&app, s);
    let w = app.get_webview_window("main").ok_or("no main window")?;
    place(&w, &prefs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(id: &str, connected: bool) -> KnownScreen {
        KnownScreen {
            id: id.into(),
            name: id.into(),
            builtin: false,
            width: 1,
            height: 1,
            scale: 1.0,
            connected,
        }
    }

    #[test]
    fn a_window_is_centred_on_the_usable_area() {
        assert_eq!(
            centred((0.0, 25.0, 2056.0, 1304.0), (1000.0, 700.0)),
            (528.0, 327.0)
        );
        assert_eq!(
            centred((2056.0, -759.0, 3840.0, 2160.0), (1000.0, 700.0)),
            (3476.0, -29.0)
        );
        assert_eq!(
            centred((0.0, 0.0, 800.0, 600.0), (1000.0, 700.0)),
            (0.0, 0.0)
        );
    }

    #[test]
    fn unplugged_screens_are_remembered() {
        let known = vec![screen("mac", true), screen("lg", true)];
        let now = vec![screen("mac", true)];
        let all = merge(&known, &now);
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|s| s.id == "lg" && !s.connected));
        assert!(all.iter().any(|s| s.id == "mac" && s.connected));
    }

    #[test]
    fn a_placeholder_name_gives_way_to_the_maker() {
        let hw = |id: &str, builtin| Hardware {
            id: id.into(),
            builtin,
            x: 0.0,
            y: 0.0,
        };
        assert_eq!(maker(7789), Some("LG"));
        assert_eq!(maker(1552), Some("Apple"));
        assert_eq!(
            friendly("Monitor #30543", Some(&hw("7789:30543:547155", false))),
            "LG display"
        );
        assert_eq!(
            friendly("Monitor #41055", Some(&hw("1552:41055:1", true))),
            "Built-in display"
        );
        assert_eq!(
            friendly("LG HDR 4K", Some(&hw("7789:1:1", false))),
            "LG HDR 4K"
        );
        assert_eq!(
            friendly("Monitor #9", Some(&hw("1:9:1", false))),
            "External display"
        );
    }

    #[test]
    fn modes_read_as_words() {
        assert_eq!(
            serde_json::to_string(&WindowMode::Fill).unwrap(),
            "\"fill\""
        );
        assert_eq!(WindowMode::default(), WindowMode::Window);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn this_mac_names_its_screens() {
        let hw = hardware();
        assert!(!hw.is_empty());
        assert!(hw.iter().all(|h| h.id.split(':').count() == 3));
    }
}
