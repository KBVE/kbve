//! What the page saw of the player, turned into bevy's own input messages.
//!
//! A worker has no DOM: the page listens on the canvas it handed over and
//! posts each event here, and this writes the messages winit would have. Every
//! reader -- held keys, typed text, clicks on the interface, the wheel, touches
//! -- works from those unchanged. A pointer's is written as a `WindowEvent`
//! too, as winit does, since that is all picking reads, and picking is what
//! presses a button.

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyCode, KeyboardFocusLost, KeyboardInput, NativeKeyCode};
use bevy::input::mouse::{MouseButton, MouseButtonInput, MouseScrollUnit, MouseWheel};
use bevy::input::touch::{TouchInput, TouchPhase};
use bevy::picking::PickingSystems;
use bevy::prelude::*;
use bevy::window::{
    CursorLeft, CursorMoved, PrimaryWindow, WindowEvent, WindowFocused, WindowResized,
};
use js_sys::{Array, Reflect};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = r#"
    export function rareicon_take_input() {
        const taken = globalThis.__rareicon_input ?? [];
        globalThis.__rareicon_input = [];
        return taken;
    }
"#)]
extern "C" {
    fn rareicon_take_input() -> Array;
}

pub struct InputBridgePlugin;

impl Plugin for InputBridgePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(First, take.before(PickingSystems::Input));
    }
}

fn field(event: &JsValue, name: &str) -> JsValue {
    Reflect::get(event, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED)
}

fn text(event: &JsValue, name: &str) -> String {
    field(event, name).as_string().unwrap_or_default()
}

fn number(event: &JsValue, name: &str) -> f32 {
    field(event, name).as_f64().unwrap_or(0.0) as f32
}

#[allow(clippy::too_many_arguments)]
fn take(
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    mut keys: MessageWriter<KeyboardInput>,
    mut lost: MessageWriter<KeyboardFocusLost>,
    mut buttons: MessageWriter<MouseButtonInput>,
    mut wheels: MessageWriter<MouseWheel>,
    mut moved: MessageWriter<CursorMoved>,
    mut touches: MessageWriter<TouchInput>,
    mut focused: MessageWriter<WindowFocused>,
    mut resized: MessageWriter<WindowResized>,
    mut events: MessageWriter<WindowEvent>,
    mut unseen: Option<ResMut<crate::report::Unseen>>,
) {
    let taken = rareicon_take_input();
    if taken.length() == 0 {
        return;
    }
    let Ok((window, mut shown)) = windows.single_mut() else {
        return;
    };
    for event in taken.iter() {
        match text(&event, "kind").as_str() {
            "key" => {
                let state = if field(&event, "down").is_truthy() {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };
                let logical_key = logical(&text(&event, "key"));
                let typed = match (&logical_key, state) {
                    (Key::Character(said), ButtonState::Pressed) => Some(said.clone()),
                    (Key::Space, ButtonState::Pressed) => Some(" ".into()),
                    _ => None,
                };
                keys.write(KeyboardInput {
                    key_code: physical(&text(&event, "code")),
                    logical_key,
                    state,
                    text: typed,
                    repeat: field(&event, "repeat").is_truthy(),
                    window,
                });
            }
            "move" => {
                let position = Vec2::new(number(&event, "x"), number(&event, "y"));
                let delta = shown.cursor_position().map(|was| position - was);
                shown.set_cursor_position(Some(position));
                let event = CursorMoved {
                    window,
                    position,
                    delta,
                };
                events.write(event.clone().into());
                moved.write(event);
            }
            "leave" => {
                shown.set_cursor_position(None);
                events.write(CursorLeft { window }.into());
            }
            "button" => {
                let button = match number(&event, "button") as i32 {
                    0 => MouseButton::Left,
                    1 => MouseButton::Middle,
                    2 => MouseButton::Right,
                    3 => MouseButton::Back,
                    4 => MouseButton::Forward,
                    other => MouseButton::Other(other as u16),
                };
                let event = MouseButtonInput {
                    button,
                    state: if field(&event, "down").is_truthy() {
                        ButtonState::Pressed
                    } else {
                        ButtonState::Released
                    },
                    window,
                };
                events.write(event.into());
                buttons.write(event);
            }
            "wheel" => {
                // Lines from a mouse wheel, pixels from a trackpad; down the
                // page is a negative scroll, as winit has it.
                let unit = match number(&event, "mode") as i32 {
                    0 => MouseScrollUnit::Pixel,
                    _ => MouseScrollUnit::Line,
                };
                let event = MouseWheel {
                    unit,
                    x: -number(&event, "dx"),
                    y: -number(&event, "dy"),
                    window,
                    phase: TouchPhase::Moved,
                };
                events.write(event.into());
                wheels.write(event);
            }
            "touch" => {
                let phase = match text(&event, "phase").as_str() {
                    "start" => TouchPhase::Started,
                    "move" => TouchPhase::Moved,
                    "end" => TouchPhase::Ended,
                    _ => TouchPhase::Canceled,
                };
                let event = TouchInput {
                    phase,
                    position: Vec2::new(number(&event, "x"), number(&event, "y")),
                    window,
                    force: None,
                    id: number(&event, "id") as u64,
                };
                events.write(event.into());
                touches.write(event);
            }
            "focus" => {
                let now = field(&event, "focused").is_truthy();
                shown.focused = now;
                focused.write(WindowFocused {
                    window,
                    focused: now,
                });
                // Keys held as the page lost focus are never released here.
                if !now {
                    lost.write(KeyboardFocusLost);
                }
            }
            "hidden" => {
                if let Some(unseen) = unseen.as_mut() {
                    unseen.0 = true;
                }
            }
            "resize" => {
                let (width, height) = (number(&event, "width"), number(&event, "height"));
                super::resize(width as u32, height as u32);
                shown
                    .resolution
                    .set_physical_resolution(width as u32, height as u32);
                resized.write(WindowResized {
                    window,
                    width,
                    height,
                });
            }
            _ => {}
        }
    }
}

/// The key as the layout gives it: a character, or one of the named keys the
/// game reads.
fn logical(key: &str) -> Key {
    match key {
        " " => Key::Space,
        "Enter" => Key::Enter,
        "Escape" => Key::Escape,
        "Backspace" => Key::Backspace,
        "Tab" => Key::Tab,
        "Delete" => Key::Delete,
        "ArrowUp" => Key::ArrowUp,
        "ArrowDown" => Key::ArrowDown,
        "ArrowLeft" => Key::ArrowLeft,
        "ArrowRight" => Key::ArrowRight,
        "Shift" => Key::Shift,
        "Control" => Key::Control,
        "Alt" => Key::Alt,
        "Meta" => Key::Super,
        said if said.chars().count() == 1 => Key::Character(said.into()),
        _ => Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
    }
}

/// The key by where it sits, from the DOM's `code`, which names keys the way
/// [`KeyCode`] does.
fn physical(code: &str) -> KeyCode {
    if let Some(letter) = code.strip_prefix("Key")
        && let [c] = letter.as_bytes()
    {
        return LETTERS[(c - b'A') as usize];
    }
    if let Some(digit) = code.strip_prefix("Digit")
        && let [d] = digit.as_bytes()
    {
        return DIGITS[(d - b'0') as usize];
    }
    match code {
        "Space" => KeyCode::Space,
        "Enter" => KeyCode::Enter,
        "Escape" => KeyCode::Escape,
        "Backspace" => KeyCode::Backspace,
        "Tab" => KeyCode::Tab,
        "Delete" => KeyCode::Delete,
        "ArrowUp" => KeyCode::ArrowUp,
        "ArrowDown" => KeyCode::ArrowDown,
        "ArrowLeft" => KeyCode::ArrowLeft,
        "ArrowRight" => KeyCode::ArrowRight,
        "ShiftLeft" => KeyCode::ShiftLeft,
        "ShiftRight" => KeyCode::ShiftRight,
        "ControlLeft" => KeyCode::ControlLeft,
        "ControlRight" => KeyCode::ControlRight,
        "AltLeft" => KeyCode::AltLeft,
        "AltRight" => KeyCode::AltRight,
        "CapsLock" => KeyCode::CapsLock,
        "MetaLeft" => KeyCode::SuperLeft,
        "MetaRight" => KeyCode::SuperRight,
        "Slash" => KeyCode::Slash,
        "Minus" => KeyCode::Minus,
        "Equal" => KeyCode::Equal,
        "Comma" => KeyCode::Comma,
        "Period" => KeyCode::Period,
        "Semicolon" => KeyCode::Semicolon,
        "Quote" => KeyCode::Quote,
        "Backquote" => KeyCode::Backquote,
        "BracketLeft" => KeyCode::BracketLeft,
        "BracketRight" => KeyCode::BracketRight,
        "Backslash" => KeyCode::Backslash,
        "F1" => KeyCode::F1,
        "F2" => KeyCode::F2,
        "F3" => KeyCode::F3,
        "F4" => KeyCode::F4,
        "F5" => KeyCode::F5,
        "F6" => KeyCode::F6,
        "F7" => KeyCode::F7,
        "F8" => KeyCode::F8,
        "F9" => KeyCode::F9,
        "F10" => KeyCode::F10,
        "F11" => KeyCode::F11,
        "F12" => KeyCode::F12,
        _ => KeyCode::Unidentified(NativeKeyCode::Unidentified),
    }
}

const LETTERS: [KeyCode; 26] = [
    KeyCode::KeyA,
    KeyCode::KeyB,
    KeyCode::KeyC,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyH,
    KeyCode::KeyI,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::KeyM,
    KeyCode::KeyN,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyQ,
    KeyCode::KeyR,
    KeyCode::KeyS,
    KeyCode::KeyT,
    KeyCode::KeyU,
    KeyCode::KeyV,
    KeyCode::KeyW,
    KeyCode::KeyX,
    KeyCode::KeyY,
    KeyCode::KeyZ,
];

const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];
