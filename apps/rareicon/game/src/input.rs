//! Gameplay keys, named by meaning so they can be labelled and rebound.
//!
//! Panel keys live on `ui::Panel`; the rig's animation-harness keys are
//! deliberately not bound here.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::actor::camera::MainCamera;
use crate::ui::PointerOverUi;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    Run,
    Sit,
    /// The one contextual key; acts on whatever is in focus. Read held as well
    /// as pressed -- see `harvest::Deed::held`.
    Work,
    /// Needs nothing in focus: a player being bitten should not have to aim.
    Slash,
    Rage,
    /// Draw or stow the weapon.
    Ready,
    /// Every companion's stance at once; a row on the party bar sets one.
    Stance,
    /// Into stealth or out: a ghost, at half a walk.
    Sneak,
    /// What is in focus opened to look in, beside the work key's deed: a
    /// cart is both taken by the shafts and loaded.
    Open,
    /// One action per slot so rebinding one slot moves only that slot.
    Slot(u8),
}

/// In the order the bar draws them.
pub const SLOT_ACTIONS: [Action; 9] = [
    Action::Slot(0),
    Action::Slot(1),
    Action::Slot(2),
    Action::Slot(3),
    Action::Slot(4),
    Action::Slot(5),
    Action::Slot(6),
    Action::Slot(7),
    Action::Slot(8),
];

/// Every action, in the order the rebinding page lists them.
pub const ACTIONS: [Action; 22] = [
    Action::Up,
    Action::Down,
    Action::Left,
    Action::Right,
    Action::Run,
    Action::Sit,
    Action::Work,
    Action::Open,
    Action::Slash,
    Action::Rage,
    Action::Ready,
    Action::Stance,
    Action::Sneak,
    Action::Slot(0),
    Action::Slot(1),
    Action::Slot(2),
    Action::Slot(3),
    Action::Slot(4),
    Action::Slot(5),
    Action::Slot(6),
    Action::Slot(7),
    Action::Slot(8),
];

/// Why a key cannot be an action's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    /// Another action has it.
    Taken(Action),
    /// Something else answers it whatever is bound.
    Fixed,
    /// No key a binding can be kept as.
    Unkept,
}

impl Action {
    /// What its keys are kept under; renaming one loses a player's binding.
    pub fn name(self) -> String {
        let named = match self {
            Action::Up => "up",
            Action::Down => "down",
            Action::Left => "left",
            Action::Right => "right",
            Action::Run => "run",
            Action::Sit => "sit",
            Action::Work => "work",
            Action::Slash => "slash",
            Action::Rage => "rage",
            Action::Ready => "ready",
            Action::Stance => "stance",
            Action::Sneak => "sneak",
            Action::Open => "open",
            Action::Slot(slot) => return format!("slot{}", u16::from(slot) + 1),
        };
        named.to_owned()
    }
}

/// The first key of each action is the one its label shows.
#[derive(Resource, Debug)]
pub struct Bindings {
    bound: HashMap<Action, Vec<KeyCode>>,
    /// Set while a board steers with the walking keys, so the body stands.
    taken: bool,
    /// Set while the museum is up: its keys overlap play's, and the body
    /// waiting hidden at its spawn would work, slash and walk to them.
    away: bool,
}

impl Default for Bindings {
    fn default() -> Self {
        let mut bound = HashMap::default();
        bound.insert(Action::Up, vec![KeyCode::KeyW, KeyCode::ArrowUp]);
        bound.insert(Action::Down, vec![KeyCode::KeyS, KeyCode::ArrowDown]);
        bound.insert(Action::Left, vec![KeyCode::KeyA, KeyCode::ArrowLeft]);
        bound.insert(Action::Right, vec![KeyCode::KeyD, KeyCode::ArrowRight]);
        bound.insert(Action::Run, vec![KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        bound.insert(
            Action::Sit,
            vec![KeyCode::ControlLeft, KeyCode::ControlRight],
        );
        bound.insert(Action::Work, vec![KeyCode::KeyF]);
        bound.insert(Action::Slash, vec![KeyCode::KeyQ]);
        bound.insert(Action::Rage, vec![KeyCode::KeyE]);
        bound.insert(Action::Ready, vec![KeyCode::KeyR]);
        bound.insert(Action::Stance, vec![KeyCode::KeyG]);
        bound.insert(Action::Sneak, vec![KeyCode::CapsLock]);
        bound.insert(Action::Open, vec![KeyCode::KeyX]);
        for (slot, key) in [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
            KeyCode::Digit9,
        ]
        .into_iter()
        .enumerate()
        {
            bound.insert(Action::Slot(slot as u8), vec![key]);
        }
        Self {
            bound,
            taken: false,
            away: false,
        }
    }
}

impl Bindings {
    /// The defaults with what the player kept laid over them.
    fn kept() -> Self {
        let mut bindings = Self::default();
        for (action, keys) in &mut bindings.bound {
            let kept = crate::settings::asked(&format!("bind.{}", action.name()));
            if let Some(kept) = kept.as_deref().and_then(read_keys) {
                *keys = kept;
            }
        }
        bindings
    }

    /// Why `key` cannot be `action`'s, if it cannot.
    pub fn refuses(&self, action: Action, key: KeyCode) -> Option<Refused> {
        if !KEPT_KEYS.contains(&key) {
            return Some(Refused::Unkept);
        }
        if fixed(key) {
            return Some(Refused::Fixed);
        }
        self.bound
            .iter()
            .find(|(other, keys)| **other != action && keys.contains(&key))
            .map(|(other, _)| Refused::Taken(*other))
    }

    /// Every action back on its own keys.
    pub fn reset(&mut self) {
        for (action, keys) in Self::default().bound {
            if self.keys(action) != keys.as_slice() {
                crate::settings::keep(&format!("bind.{}", action.name()), DEFAULT);
                self.bound.insert(action, keys);
            }
        }
    }

    pub fn rebind(&mut self, action: Action, keys: Vec<KeyCode>) {
        crate::settings::keep(&format!("bind.{}", action.name()), &written(&keys));
        self.bound.insert(action, keys);
    }

    /// Empty is allowed: a player may unbind an action.
    fn keys(&self, action: Action) -> &[KeyCode] {
        self.bound.get(&action).map_or(&[], |keys| keys.as_slice())
    }

    pub fn pressed(&self, action: Action, keys: &ButtonInput<KeyCode>) -> bool {
        !self.away && keys.any_pressed(self.keys(action).iter().copied())
    }

    pub fn just_pressed(&self, action: Action, keys: &ButtonInput<KeyCode>) -> bool {
        !self.away && keys.any_just_pressed(self.keys(action).iter().copied())
    }

    pub fn put_away(&mut self, away: bool) {
        self.away = away;
    }

    /// Whether the body is asked to walk `action`'s way: held, and not
    /// taken by a board. Taken rather than released, since a touch stick
    /// presses again every frame and a release would read as a fresh press.
    pub fn walking(&self, action: Action, keys: &ButtonInput<KeyCode>) -> bool {
        !self.taken && self.pressed(action, keys)
    }

    pub fn walking_taken(&self) -> bool {
        self.taken
    }

    pub fn take_walking(&mut self, taken: bool) {
        self.taken = taken;
    }

    /// What `touch` presses on an action's behalf.
    pub fn key(&self, action: Action) -> Option<KeyCode> {
        self.keys(action).first().copied()
    }

    /// For tests guarding keys that are deliberately not actions (dev tools).
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by this module's tests")
    )]
    pub fn is_bound(&self, key: KeyCode) -> bool {
        self.bound.values().any(|keys| keys.contains(&key))
    }

    pub fn label(&self, action: Action) -> &'static str {
        self.keys(action).first().copied().map_or("--", label_of)
    }
}

/// Not `Debug`, which prints `KeyE`. Covers every key a binding is kept as.
pub(crate) fn label_of(key: KeyCode) -> &'static str {
    match key {
        KeyCode::KeyA => "A",
        KeyCode::KeyB => "B",
        KeyCode::KeyC => "C",
        KeyCode::KeyD => "D",
        KeyCode::KeyE => "E",
        KeyCode::KeyF => "F",
        KeyCode::KeyG => "G",
        KeyCode::KeyH => "H",
        KeyCode::KeyI => "I",
        KeyCode::KeyJ => "J",
        KeyCode::KeyK => "K",
        KeyCode::KeyL => "L",
        KeyCode::KeyM => "M",
        KeyCode::KeyN => "N",
        KeyCode::KeyO => "O",
        KeyCode::KeyP => "P",
        KeyCode::KeyQ => "Q",
        KeyCode::KeyR => "R",
        KeyCode::KeyS => "S",
        KeyCode::KeyT => "T",
        KeyCode::KeyU => "U",
        KeyCode::KeyV => "V",
        KeyCode::KeyW => "W",
        KeyCode::KeyX => "X",
        KeyCode::KeyY => "Y",
        KeyCode::KeyZ => "Z",
        KeyCode::ShiftLeft | KeyCode::ShiftRight => "Shift",
        KeyCode::ControlLeft | KeyCode::ControlRight => "Ctrl",
        KeyCode::AltLeft | KeyCode::AltRight => "Alt",
        KeyCode::CapsLock => "Caps",
        KeyCode::Space => "Space",
        KeyCode::Enter => "Enter",
        KeyCode::Escape => "Esc",
        KeyCode::Tab => "Tab",
        KeyCode::Slash => "/",
        KeyCode::ArrowUp => "Up",
        KeyCode::ArrowDown => "Down",
        KeyCode::ArrowLeft => "Left",
        KeyCode::ArrowRight => "Right",
        KeyCode::Digit1 => "1",
        KeyCode::Digit2 => "2",
        KeyCode::Digit3 => "3",
        KeyCode::Digit4 => "4",
        KeyCode::Digit5 => "5",
        KeyCode::Digit6 => "6",
        KeyCode::Digit7 => "7",
        KeyCode::Digit8 => "8",
        KeyCode::Digit9 => "9",
        _ => "?",
    }
}

/// The keys a binding can be kept as: those `label_of` names, Escape aside.
const KEPT_KEYS: [KeyCode; 50] = [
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
    KeyCode::ShiftLeft,
    KeyCode::ShiftRight,
    KeyCode::ControlLeft,
    KeyCode::ControlRight,
    KeyCode::AltLeft,
    KeyCode::AltRight,
    KeyCode::CapsLock,
    KeyCode::Space,
    KeyCode::Enter,
    KeyCode::Tab,
    KeyCode::Slash,
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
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

/// Kept for an action put back on its own keys: no key's name, so it reads
/// back as the default.
const DEFAULT: &str = "default";

/// Whether `key` is read as itself rather than through [`Bindings`].
fn fixed(key: KeyCode) -> bool {
    use crate::world::daylight::{FREEZE_KEY, STEP_KEY};
    [crate::ui::map::TOGGLE, STEP_KEY, FREEZE_KEY].contains(&key)
        || crate::ui::Panel::ALL
            .iter()
            .any(|panel| panel.key() == Some(key))
}

/// Kept by `Debug` name, which for these is the W3C `code` (`KeyW`,
/// `ShiftLeft`), so left and right stay apart where `label_of` merges them.
fn written(keys: &[KeyCode]) -> String {
    keys.iter()
        .map(|key| format!("{key:?}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn key_of(name: &str) -> Option<KeyCode> {
    KEPT_KEYS.into_iter().find(|key| format!("{key:?}") == name)
}

/// `None` if any key is unknown, so the action keeps its default rather than
/// half a binding.
fn read_keys(text: &str) -> Option<Vec<KeyCode>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    text.split(',').map(|name| key_of(name.trim())).collect()
}

/// `None` also when the cursor is over a panel. Shared so focus, aiming and
/// the aim line all agree.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct Pointing(pub Option<Vec2>);

/// A finger standing in for the mouse, in the window's logical pixels; set by
/// `touch` while one is down on neither the stick nor a button. Winit cannot
/// move a browser's cursor, so the window's own position is left alone.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct Finger(pub Option<Vec2>);

/// Set once a finger lands, so what is sized for a mouse can grow for a thumb.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct Touched(pub bool);

/// Whether stealth can be asked for: only a connected client can, so a phone
/// draws its button only then.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct CanSneak(pub bool);

/// Every reader of the cursor goes through this, or a phone has none.
pub fn cursor(window: &Window, finger: &Finger) -> Option<Vec2> {
    window.cursor_position().or(finger.0)
}

/// Must run after [`crate::ui::note_pointer`], which decides whether the
/// cursor is over a panel.
fn where_the_cursor_is(
    mut pointing: ResMut<Pointing>,
    over_ui: Res<PointerOverUi>,
    finger: Res<Finger>,
    windows: Query<&Window>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
) {
    let Ok((camera, camera_at)) = camera.single() else {
        pointing.0 = None;
        return;
    };
    pointing.0 = (!over_ui.0)
        .then(|| {
            windows
                .single()
                .ok()
                .and_then(|window| cursor(window, &finger))
                .and_then(|at| crate::actor::camera::from_window(camera, camera_at, at))
        })
        .flatten();
}

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Bindings::kept())
            .init_resource::<Pointing>()
            .init_resource::<Finger>()
            .init_resource::<Touched>()
            .add_systems(
                Update,
                where_the_cursor_is
                    .after(crate::ui::note_pointer)
                    .in_set(crate::GameSet::Input),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_born_unbound() {
        let bindings = Bindings::default();
        for action in [
            Action::Up,
            Action::Down,
            Action::Left,
            Action::Right,
            Action::Run,
            Action::Sit,
            Action::Work,
            Action::Slash,
            Action::Rage,
            Action::Ready,
            Action::Stance,
            Action::Sneak,
        ] {
            assert!(
                !bindings.keys(action).is_empty(),
                "{action:?} is bound to nothing"
            );
            assert_ne!(
                bindings.label(action),
                "?",
                "{action:?} is bound to a key with no name"
            );
        }
    }

    #[test]
    fn no_two_actions_want_the_same_key() {
        let bindings = Bindings::default();
        let mut seen: HashMap<KeyCode, Action> = HashMap::default();
        for (action, keys) in &bindings.bound {
            for key in keys {
                if let Some(already) = seen.insert(*key, *action) {
                    panic!("{key:?} is bound to both {already:?} and {action:?}");
                }
            }
        }
    }

    #[test]
    fn an_unbound_action_says_so_rather_than_drawing_a_blank() {
        let bindings = Bindings {
            bound: HashMap::default(),
            taken: false,
            away: false,
        };
        assert_eq!(bindings.label(Action::Work), "--");
        assert!(!bindings.pressed(Action::Work, &ButtonInput::default()));
    }

    #[test]
    fn the_label_is_the_first_key_rather_than_whichever_one_turns_up() {
        let bindings = Bindings::default();
        assert_eq!(bindings.label(Action::Up), "W");
        assert_eq!(bindings.label(Action::Sit), "Ctrl");
        assert_eq!(bindings.label(Action::Run), "Shift");
    }

    #[test]
    fn every_default_binding_reads_back_as_it_was_kept() {
        for (action, keys) in &Bindings::default().bound {
            assert_eq!(read_keys(&written(keys)).as_ref(), Some(keys), "{action:?}");
        }
    }

    #[test]
    fn every_key_that_can_be_kept_has_a_label_and_a_name() {
        for key in KEPT_KEYS {
            assert_ne!(label_of(key), "?", "{key:?}");
            assert_eq!(key_of(&written(&[key])), Some(key));
        }
    }

    #[test]
    fn a_kept_binding_is_laid_over_the_default() {
        Bindings::default().rebind(Action::Work, vec![KeyCode::KeyH, KeyCode::Space]);
        Bindings::default().rebind(Action::Slot(2), vec![]);
        let kept = Bindings::kept();
        assert_eq!(kept.keys(Action::Work), [KeyCode::KeyH, KeyCode::Space]);
        assert!(kept.keys(Action::Slot(2)).is_empty());
        assert_eq!(kept.label(Action::Run), "Shift");
    }

    #[test]
    fn every_action_is_listed_once() {
        let bound = Bindings::default().bound;
        assert_eq!(bound.len(), ACTIONS.len());
        for (at, action) in ACTIONS.iter().enumerate() {
            assert!(bound.contains_key(action), "{action:?} has no keys");
            assert!(!ACTIONS[..at].contains(action), "{action:?} twice");
        }
    }

    #[test]
    fn a_key_in_use_is_refused_and_says_whose_it_is() {
        let mut bindings = Bindings::default();
        let work = Action::Work;
        assert_eq!(
            bindings.refuses(work, KeyCode::KeyQ),
            Some(Refused::Taken(Action::Slash))
        );
        assert_eq!(
            bindings.refuses(work, KeyCode::ArrowUp),
            Some(Refused::Taken(Action::Up)),
            "a second key is a key"
        );
        for key in [
            KeyCode::KeyM,
            KeyCode::KeyI,
            KeyCode::Slash,
            KeyCode::KeyT,
            KeyCode::KeyY,
        ] {
            assert_eq!(bindings.refuses(work, key), Some(Refused::Fixed), "{key:?}");
        }
        for key in [KeyCode::Escape, KeyCode::F3] {
            assert_eq!(
                bindings.refuses(work, key),
                Some(Refused::Unkept),
                "{key:?}"
            );
        }
        assert_eq!(bindings.refuses(work, KeyCode::KeyH), None);
        assert_eq!(bindings.refuses(work, KeyCode::KeyF), None, "its own key");
        bindings.rebind(work, vec![KeyCode::KeyH]);
        assert_eq!(bindings.refuses(Action::Slash, KeyCode::KeyF), None);
    }

    #[test]
    fn no_default_is_a_key_the_page_would_refuse() {
        let bindings = Bindings::default();
        for (action, keys) in &bindings.bound {
            for key in keys {
                assert_eq!(bindings.refuses(*action, *key), None, "{action:?} {key:?}");
            }
        }
    }

    #[test]
    fn a_reset_is_kept() {
        let mut bindings = Bindings::default();
        bindings.rebind(Action::Run, vec![KeyCode::KeyH]);
        assert_eq!(Bindings::kept().keys(Action::Run), [KeyCode::KeyH]);
        bindings.reset();
        let usual = Bindings::default();
        assert_eq!(bindings.keys(Action::Run), usual.keys(Action::Run));
        assert_eq!(Bindings::kept().keys(Action::Run), usual.keys(Action::Run));
    }

    #[test]
    fn an_unknown_key_name_keeps_the_default() {
        crate::settings::keep("bind.slash", "KeyH,NoSuchKey");
        assert_eq!(Bindings::kept().keys(Action::Slash), [KeyCode::KeyQ]);
    }
}
