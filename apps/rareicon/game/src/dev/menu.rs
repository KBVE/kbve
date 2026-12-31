//! The start menu run with nobody at it, off unless one of these is set
//! (with `RAREICON_PLAY=menu`, since anything else skips the menu):
//!
//! - `RAREICON_FRAME_SHOT=menu.png`: the whole frame, world and interface,
//!   drawn into a picture rather than the window, at `RAREICON_SHOT_AT`
//!   seconds; then the game quits. Not the window shot, which a display that is
//!   asleep or covered hands back black.
//! - `RAREICON_MENU_FOCUS=2`: the keyboard's focus on that line.
//! - `RAREICON_MENU_OPTIONS=1`: the options opened over the menu.
//! - `RAREICON_MENU_PICK=alone@10`: a way taken that many seconds in, as
//!   Enter takes it. The log says when, and when the cover lifts after.
//!   `modes@1` only opens the Game Mode page, for a picture of it.
//! - `RAREICON_MENU_FOR=60`: the game quits that many seconds in, so the hitch
//!   lines over a menu can be read unattended.
//! - `RAREICON_MENU_KEYS=ArrowDown@14,KeyS@15,Enter@18`: those keys pressed at
//!   those seconds, a frame each, into the same `ButtonInput` the window
//!   writes. The log names the focused line after each.
//! - `RAREICON_FRAME_SHOT_AT=14.5,15.5`: a picture at each of those seconds,
//!   numbered after `RAREICON_FRAME_SHOT`'s name, rather than one.

use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::PrimaryWindow;

use crate::ui::options::Showing;
use crate::ui::start::{Choice, Menu};

pub struct MenuDrivePlugin;

impl Plugin for MenuDrivePlugin {
    fn build(&self, app: &mut App) {
        let shot = super::asked("frame_shot").is_some();
        let driven = [
            "menu_focus",
            "menu_options",
            "menu_pick",
            "menu_for",
            "menu_keys",
        ]
        .iter()
        .any(|name| super::asked(name).is_some());
        if shot {
            app.add_systems(Last, (draw_into_the_picture, take));
        }
        if driven {
            app.add_systems(Update, drive).add_systems(Last, tell);
        }
        if shot || driven {
            app.add_systems(
                PreUpdate,
                (deaf, press)
                    .chain()
                    .after(bevy::input::InputSystems)
                    .before(crate::ui::options::escape),
            );
        }
    }
}

#[derive(Resource)]
struct Picture(Handle<Image>, UVec2);

/// Every camera that draws to the window draws to the picture instead, at the
/// window's own size and scale, so the picture is what the window would be.
/// Made again if the window's size moves, as a scale override moves it after
/// the first frame: drawn at the old size, the picture came back black.
fn draw_into_the_picture(
    picture: Option<Res<Picture>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut cameras: Query<&mut RenderTarget, With<Camera>>,
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let size = UVec2::new(window.physical_width(), window.physical_height());
    if size.x == 0 || size.y == 0 {
        return;
    }
    let old = picture.as_ref().map(|picture| picture.0.clone());
    let handle = match picture {
        Some(picture) if picture.1 == size => picture.0.clone(),
        _ => {
            let handle = images.add(Image::new_target_texture(
                size.x,
                size.y,
                TextureFormat::Bgra8UnormSrgb,
                None,
            ));
            commands.insert_resource(Picture(handle.clone(), size));
            handle
        }
    };
    for mut target in &mut cameras {
        let ours = match &*target {
            RenderTarget::Window(_) => true,
            RenderTarget::Image(image) => {
                old.as_ref() == Some(&image.handle) && image.handle != handle
            }
            _ => false,
        };
        if ours {
            *target = RenderTarget::Image(ImageRenderTarget {
                handle: handle.clone(),
                scale_factor: window.scale_factor(),
            });
        }
    }
}

/// The seconds a picture is taken at, in order.
fn shots_at() -> Vec<f32> {
    super::asked("frame_shot_at")
        .map(|at| {
            at.split(',')
                .filter_map(|at| at.trim().parse().ok())
                .collect()
        })
        .unwrap_or_else(|| vec![super::shot::settle()])
}

/// `menu.png` as `menu-03.png` for the fourth of several.
fn numbered(to: &str, nth: usize, of: usize) -> String {
    if of < 2 {
        return to.to_string();
    }
    match to.rsplit_once('.') {
        Some((stem, kind)) => format!("{stem}-{nth:02}.{kind}"),
        None => format!("{to}-{nth:02}"),
    }
}

fn take(
    time: Res<Time<Real>>,
    picture: Option<Res<Picture>>,
    mut taken: Local<usize>,
    mut quit: MessageWriter<AppExit>,
    mut commands: Commands,
) {
    let Some(picture) = picture else { return };
    let at = shots_at();
    let now = time.elapsed_secs();
    let Some(next) = at.get(*taken) else {
        if now > at.last().copied().unwrap_or(0.0) + 1.5 {
            quit.write(AppExit::Success);
        }
        return;
    };
    if now < *next {
        return;
    }
    let to = numbered(
        &super::asked("frame_shot").unwrap_or_default(),
        *taken,
        at.len(),
    );
    info!("frame shot at {now:.1}s to {to}");
    commands
        .spawn(Screenshot::image(picture.0.clone()))
        .observe(save_to_disk(to));
    *taken += 1;
}

/// The keys `RAREICON_MENU_KEYS` names, and the second each is pressed at.
fn keys_asked() -> Vec<(KeyCode, f32)> {
    let Some(said) = super::asked("menu_keys") else {
        return Vec::new();
    };
    said.split(',')
        .filter_map(|one| {
            let (name, at) = one.trim().split_once('@')?;
            let key = match name.trim() {
                "ArrowUp" => KeyCode::ArrowUp,
                "ArrowDown" => KeyCode::ArrowDown,
                "ArrowLeft" => KeyCode::ArrowLeft,
                "ArrowRight" => KeyCode::ArrowRight,
                "KeyW" => KeyCode::KeyW,
                "KeyA" => KeyCode::KeyA,
                "KeyS" => KeyCode::KeyS,
                "KeyD" => KeyCode::KeyD,
                "Enter" => KeyCode::Enter,
                "Space" => KeyCode::Space,
                "Escape" => KeyCode::Escape,
                _ => return None,
            };
            Some((key, at.trim().parse().ok()?))
        })
        .collect()
}

/// Each asked key down for one frame and up the next, as a tap at the
/// keyboard reaches `ButtonInput`.
fn press(
    time: Res<Time<Real>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut next: Local<usize>,
    mut held: Local<Option<KeyCode>>,
) {
    if let Some(key) = held.take() {
        keys.release(key);
    }
    let asked = keys_asked();
    let Some((key, at)) = asked.get(*next) else {
        return;
    };
    if time.elapsed_secs() < *at {
        return;
    }
    info!("menu: {key:?} pressed {:.2}s in", time.elapsed_secs());
    keys.press(*key);
    *held = Some(*key);
    *next += 1;
}

/// What has the keyboard, said whenever it moves.
fn tell(
    menu: Option<Res<Menu>>,
    sheet: Option<Res<crate::ui::options::Sheet>>,
    showing: Res<Showing>,
    way: Option<Res<State<crate::front::Way>>>,
    mut said: Local<String>,
) {
    let way = way.map(|way| *way.get());
    let now = match (showing.0, menu, sheet) {
        (true, _, Some(sheet)) => format!(
            "options: focus on {}",
            sheet.focused(way.unwrap_or(crate::front::Way::Choosing))
        ),
        (false, Some(menu), _) => format!("menu: focus on {:?} ({:?})", menu.focused(), way),
        _ => return,
    };
    if *said != now {
        info!("{now}");
        *said = now;
    }
}

/// `alone@10` as the way and the second it is taken at.
fn pick() -> Option<(Choice, f32)> {
    let said = super::asked("menu_pick")?;
    let (way, at) = said.split_once('@').unwrap_or((said.as_str(), "0"));
    let choice = match way.trim() {
        "modes" => Choice::Modes,
        "alone" => Choice::Alone,
        "lobby" => Choice::Lobby,
        "war" => Choice::WarBegin,
        "museum" => Choice::Museum,
        "adventure" => Choice::Adventure,
        "realm" => Choice::Realm,
        _ => return None,
    };
    Some((choice, at.trim().parse().unwrap_or(0.0)))
}

fn drive(
    time: Res<Time<Real>>,
    menu: Option<ResMut<Menu>>,
    mut showing: ResMut<Showing>,
    mut done: Local<[bool; 3]>,
    mut quit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    let Some(mut menu) = menu else { return };
    if !done[0]
        && now > 0.5
        && let Some(focus) = super::asked("menu_focus").and_then(|at| at.trim().parse().ok())
    {
        menu.focus = focus;
        done[0] = true;
    }
    if !done[1] && now > 0.5 && super::asked("menu_options").is_some() {
        showing.0 = true;
        done[1] = true;
    }
    if !done[2]
        && let Some((choice, at)) = pick()
        && now >= at
    {
        info!("menu: {choice:?} taken {now:.2}s in");
        menu.ask(choice);
        done[2] = true;
    }
    if let Some(after) = super::asked("menu_for").and_then(|at| at.trim().parse::<f32>().ok())
        && now >= after
    {
        info!("menu: {after:.0}s up, quitting");
        quit.write(AppExit::Success);
    }
}

/// A run nobody is at hears no keys: one pressed in another window took a way
/// for a picture of the menu, and joined the live world doing it.
fn deaf(mut keys: ResMut<ButtonInput<KeyCode>>) {
    if keys.get_pressed().next().is_some() || keys.get_just_released().next().is_some() {
        keys.reset_all();
    }
}
