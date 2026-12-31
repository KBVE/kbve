//! Feature `drive`: keys played into the game from the costs port as a
//! player's are, and its state read back, for `play/run.py`'s scenarios.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bevy::ecs::entity_disabling::Disabled;
use bevy::input::ButtonState;
use bevy::input::InputSystems;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input::mouse::MouseButtonInput;
use bevy::prelude::*;
use bevy::render::view::screenshot::ScreenshotCaptured;
use bevy::window::{CursorMoved, PrimaryWindow, WindowEvent};
use serde_json::json;

use crate::actors::camera::Eye;
use crate::actors::figure::Force;
use crate::world::planet::Globe;
use crate::world::space::{Bearing, Bodies, Course, Space, Stowed, nearest_ahead};

/// A key, or a mouse button pressed where the cursor is.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Button {
    Key(KeyCode),
    Mouse(MouseButton),
}

#[derive(Debug, PartialEq)]
enum Ask {
    Press(Button),
    Hold(Button),
    Release(Option<Button>),
    Shot(PathBuf),
    Click(String),
    /// The nearest placed piece whose name holds these words, clicked where
    /// it stands on screen.
    ClickNear(String),
    /// The pointer put on it, and not clicked.
    PointNear(String),
    /// A blow taken by the player, so hard, from radians counter-clockwise
    /// of its facing, or from each side in turn.
    Hurt(Force, Option<f32>),
    /// The player stunned for so many seconds.
    Stun(f32),
    /// The nearest placed piece whose name holds these words, used as a
    /// click on it uses it: clicked at a spot in its frame, if one is given.
    UseNear(String, Option<Vec3>),
    /// The walker put at a spot in the frame of the nearest matching piece
    /// of a station or the starship.
    Put(String, Vec3),
    /// The eye turned so that ahead is toward the nearest placed piece whose
    /// name holds these words.
    Face(String),
    /// The player knocked down, to get up after so many seconds.
    Down(f32),
    /// The player asked to sit, as a story's row asks (`seat::SitPlayer`).
    Sit,
    /// One of `clouds::NAMED` held, or none for the weathers to come round.
    Weather(Option<usize>),
    /// The eye's orbit swung to a yaw and pitch, in degrees, and so far off.
    Look(Option<f32>, Option<f32>, Option<f32>),
    /// The framing eye (Z) moved by, and turned to a yaw and pitch, degrees.
    Eye(Vec3, Option<f32>, Option<f32>),
    /// The mouse moved by so many pixels, right and down.
    Move(Vec2),
}

static ASKED: Mutex<Vec<Ask>> = Mutex::new(Vec::new());
static STATE: Mutex<String> = Mutex::new(String::new());

pub struct DrivePlugin;

impl Plugin for DrivePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Held>()
            .add_systems(
                PreUpdate,
                play.before(InputSystems)
                    .before(bevy::picking::PickingSystems::Input),
            )
            .add_systems(PreUpdate, hush.after(InputSystems))
            .add_systems(
                Update,
                used.after(crate::base::Phase::Pick)
                    .before(crate::base::Phase::React),
            )
            .add_systems(Last, state);
    }
}

/// A piece asked to be used, pointed at and clicked, after the cursor's own
/// pointing and before what a click does is done.
fn used(
    mut held: ResMut<Held>,
    pointed: Option<ResMut<crate::actors::select::Pointed>>,
    press: Option<ResMut<crate::actors::select::Press>>,
    mut walker: Query<&mut Transform, With<crate::actors::people::Player>>,
) {
    if let (Some(spot), Ok(mut at)) = (held.put.take(), walker.single_mut()) {
        at.translation = spot;
    }
    let (Some((piece, at)), Some(mut pointed), Some(mut press)) =
        (held.using.take(), pointed, press)
    else {
        return;
    };
    pointed.0 = Some(crate::actors::select::Prop {
        piece,
        at,
        distance: 0.0,
    });
    press.clicked = true;
}

/// Driven, the hand on the machine's own mouse steers nothing: a run is
/// played by what it sends alone, which `/move` puts here in its place.
fn hush(
    mut held: ResMut<Held>,
    mut motion: ResMut<bevy::input::mouse::AccumulatedMouseMotion>,
    mut scroll: ResMut<bevy::input::mouse::AccumulatedMouseScroll>,
    mut driven: Local<Option<bool>>,
) {
    if *driven.get_or_insert_with(|| crate::base::dev::get("RENTEARTH_COSTS").is_some()) {
        motion.delta = Vec2::ZERO;
        scroll.delta = Vec2::ZERO;
    }
    motion.delta += std::mem::take(&mut held.moved);
}

/// Keys held down, those let go of the frame after their press, and a click
/// under way: where, and frames into it (moved, pressed, let go).
#[derive(Resource, Default)]
struct Held {
    down: Vec<Button>,
    tapped: Vec<Button>,
    click: Option<(Vec2, u8)>,
    point: Option<Vec2>,
    /// Pixels the mouse is moved by this frame.
    moved: Vec2,
    /// A piece to be taken as clicked this frame, wherever the cursor is.
    using: Option<(Entity, Vec3)>,
    /// Where the walker is to be put this frame.
    put: Option<Vec3>,
    /// Seconds the player has lain, and lies for, when knocked down.
    lying: Option<(f32, f32)>,
}

/// `<name>.png` in `folder`, if the name is a plain one not yet taken there.
fn shot_named(folder: &Path, name: &str) -> Result<PathBuf, &'static str> {
    let plain = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
    if name.is_empty() || name.len() > 64 || !name.bytes().all(plain) {
        return Err("a shot's name is letters, digits, _ and -");
    }
    let path = folder.join(format!("{name}.png"));
    match path.symlink_metadata() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(path),
        _ => Err("there is a shot of that name"),
    }
}

/// Written as a new file, so neither over one nor through a link.
fn save_new(path: PathBuf) -> impl FnMut(On<ScreenshotCaptured>) {
    move |shot| {
        if let Err(error) = write_new(&path, shot.image.clone()) {
            warn!("drive: {} not written: {error}", path.display());
        }
    }
}

fn write_new(path: &Path, image: Image) -> Result<(), BevyError> {
    let png = bevy::image::ImageFormat::Png
        .as_image_crate_format()
        .ok_or("no PNG in this build")?;
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .try_into_dynamic()?
        .into_rgb8()
        .write_to(&mut bytes, png)?;
    std::fs::File::create_new(path)?.write_all(bytes.get_ref())?;
    Ok(())
}

/// The body for a request to `path`, if it is one of the drive's. Shots go
/// in `folder`.
pub fn answer(path: &str, folder: &Path) -> Option<String> {
    let (route, query) = path.split_once('?').unwrap_or((path, ""));
    let arg = |name: &str| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.to_owned())
    };
    let key = || arg("key").as_deref().and_then(button_named);
    let ask = match route {
        "/state" => return Some(STATE.lock().unwrap().clone()),
        "/record/end" => return Some(super::record::finish().to_string()),
        "/press" => key().map(Ask::Press),
        "/hold" => key().map(Ask::Hold),
        "/release" => match arg("key") {
            Some(_) => key().map(|key| Ask::Release(Some(key))),
            None => Some(Ask::Release(None)),
        },
        "/shot" => match shot_named(folder, &arg("name").unwrap_or_default()) {
            Ok(path) => Some(Ask::Shot(path)),
            Err(why) => return Some(json!({"ok": false, "error": why}).to_string()),
        },
        "/click" => match (arg("text"), arg("near")) {
            (Some(text), _) => Some(Ask::Click(text.replace("%20", " "))),
            (None, Some(near)) => Some(Ask::ClickNear(near.replace("%20", " "))),
            _ => None,
        },
        "/point" => arg("near").map(|near| Ask::PointNear(near.replace("%20", " "))),
        "/use" => arg("near").map(|near| {
            let num = |name| arg(name).and_then(|v| v.parse::<f32>().ok());
            let spot = match (num("x"), num("y"), num("z")) {
                (None, None, None) => None,
                (x, y, z) => Some(Vec3::new(
                    x.unwrap_or(0.0),
                    y.unwrap_or(0.0),
                    z.unwrap_or(0.0),
                )),
            };
            Ask::UseNear(near.replace("%20", " "), spot)
        }),
        "/put" => arg("near").map(|near| {
            let num = |name| arg(name).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
            Ask::Put(
                near.replace("%20", " "),
                Vec3::new(num("x"), num("y"), num("z")),
            )
        }),
        "/face" => arg("near").map(|near| Ask::Face(near.replace("%20", " "))),
        "/sit" => Some(Ask::Sit),
        "/hurt" => Some(Ask::Hurt(
            match arg("force").as_deref() {
                Some("knock") => Force::Knock,
                Some("floor") => Force::Floor,
                _ if arg("hard").is_some_and(|hard| hard == "1") => Force::Hard,
                _ => Force::Light,
            },
            arg("from")
                .and_then(|v| v.parse::<f32>().ok())
                .map(f32::to_radians),
        )),
        "/stun" => Some(Ask::Stun(
            arg("for").and_then(|v| v.parse().ok()).unwrap_or(4.0),
        )),
        "/down" => Some(Ask::Down(
            arg("for").and_then(|v| v.parse().ok()).unwrap_or(4.0),
        )),
        "/look" => {
            let num = |name| arg(name).and_then(|v| v.parse::<f32>().ok());
            Some(Ask::Look(num("yaw"), num("pitch"), num("far")))
        }
        "/move" => {
            let num = |name| match arg(name) {
                Some(v) => v.parse::<f32>().ok().filter(|v| v.is_finite()),
                None => Some(0.0),
            };
            (arg("x").is_some() || arg("y").is_some())
                .then(|| Some(Ask::Move(Vec2::new(num("x")?, num("y")?))))
                .flatten()
        }
        "/eye" => {
            let num = |name| arg(name).and_then(|v| v.parse::<f32>().ok());
            let by = Vec3::new(
                num("x").unwrap_or(0.0),
                num("y").unwrap_or(0.0),
                num("z").unwrap_or(0.0),
            );
            Some(Ask::Eye(by, num("yaw"), num("pitch")))
        }
        "/weather" => match arg("name").as_deref() {
            Some("round") => Some(Ask::Weather(None)),
            Some(name) => crate::world::clouds::named(name).map(|at| Ask::Weather(Some(at))),
            None => None,
        },
        _ => return None,
    };
    Some(match ask {
        Some(ask) => {
            ASKED.lock().unwrap().push(ask);
            json!({"ok": true}).to_string()
        }
        None => json!({"ok": false, "error": format!("not understood: {path}")}).to_string(),
    })
}

fn button_named(name: &str) -> Option<Button> {
    match name {
        "MouseLeft" => Some(Button::Mouse(MouseButton::Left)),
        "MouseRight" => Some(Button::Mouse(MouseButton::Right)),
        _ => key_named(name).map(Button::Key),
    }
}

fn key_named(name: &str) -> Option<KeyCode> {
    if let Some(letter) = name.strip_prefix("Key")
        && let [c @ b'A'..=b'Z'] = letter.as_bytes()
    {
        return Some(LETTERS[(c - b'A') as usize]);
    }
    if let Some(digit) = name.strip_prefix("Digit")
        && let [c @ b'0'..=b'9'] = digit.as_bytes()
    {
        return Some(DIGITS[(c - b'0') as usize]);
    }
    Some(match name {
        "Space" => KeyCode::Space,
        "ShiftLeft" => KeyCode::ShiftLeft,
        "ControlLeft" => KeyCode::ControlLeft,
        "Period" => KeyCode::Period,
        "Backslash" => KeyCode::Backslash,
        "AltLeft" => KeyCode::AltLeft,
        "Tab" => KeyCode::Tab,
        "Enter" => KeyCode::Enter,
        "Escape" => KeyCode::Escape,
        "ArrowUp" => KeyCode::ArrowUp,
        "ArrowDown" => KeyCode::ArrowDown,
        "ArrowLeft" => KeyCode::ArrowLeft,
        "ArrowRight" => KeyCode::ArrowRight,
        _ => return None,
    })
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

/// What was asked, as the window's own key messages. A held key is pressed
/// again each frame, so a lost focus does not let it go.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn play(
    mut commands: Commands,
    time: Res<Time>,
    mut held: ResMut<Held>,
    mut window: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    (mut keys, mut window_events, mut buttons): (
        MessageWriter<KeyboardInput>,
        MessageWriter<WindowEvent>,
        MessageWriter<MouseButtonInput>,
    ),
    labels: Query<(&Text, &ComputedNode, &UiGlobalTransform)>,
    pieces: Query<(
        Entity,
        &crate::places::scene::pieces::Placed,
        &GlobalTransform,
    )>,
    eye: Query<(&Camera, &GlobalTransform), With<Eye>>,
    (parents, stations, canvas, mut pointer): (
        Query<&ChildOf>,
        Query<
            (),
            Or<(
                With<crate::places::station::Station>,
                With<crate::craft::starship::Starship>,
            )>,
        >,
        Option<Res<super::record::Canvas>>,
        MessageWriter<bevy::picking::pointer::PointerInput>,
    ),
    (mut sit, mut frames): (
        MessageWriter<crate::craft::seat::SitPlayer>,
        MessageWriter<crate::actors::camera::Frame>,
    ),
    mut player: Query<
        (
            &GlobalTransform,
            &mut crate::actors::figure::Figure,
            &Transform,
        ),
        With<crate::actors::people::Player>,
    >,
) {
    let Ok((window, mut cursor)) = window.single_mut() else {
        return;
    };
    let mut send = |button, state| match button {
        Button::Key(key_code) => {
            keys.write(KeyboardInput {
                key_code,
                logical_key: Key::Unidentified(NativeKey::Unidentified),
                state,
                text: None,
                repeat: false,
                window,
            });
        }
        Button::Mouse(button) => {
            let input = MouseButtonInput {
                button,
                state,
                window,
            };
            buttons.write(input);
            window_events.write(WindowEvent::MouseButtonInput(input));
        }
    };
    for button in std::mem::take(&mut held.tapped) {
        send(button, ButtonState::Released);
    }
    let asked = std::mem::take(&mut *ASKED.lock().unwrap());
    for ask in asked {
        match ask {
            Ask::Press(button) => {
                send(button, ButtonState::Pressed);
                held.tapped.push(button);
            }
            Ask::Hold(button) => {
                if !held.down.contains(&button) {
                    held.down.push(button);
                }
            }
            Ask::Release(Some(button)) => {
                held.down.retain(|down| *down != button);
                send(button, ButtonState::Released);
            }
            Ask::Release(None) => {
                for button in std::mem::take(&mut held.down) {
                    send(button, ButtonState::Released);
                }
            }
            Ask::ClickNear(ref words) | Ask::PointNear(ref words) => {
                let near = player
                    .single()
                    .map(|(at, ..)| at.translation())
                    .unwrap_or_default();
                let spot = pieces
                    .iter()
                    .filter(|(_, placed, _)| placed.piece.contains(words))
                    .map(|(_, _, at)| at.translation())
                    .min_by(|a, b| {
                        a.distance_squared(near)
                            .total_cmp(&b.distance_squared(near))
                    })
                    .zip(eye.single().ok())
                    .and_then(|(at, (camera, eye))| camera.world_to_viewport(eye, at).ok());
                match (spot, &ask) {
                    (Some(spot), Ask::PointNear(_)) => held.point = Some(spot),
                    (Some(spot), _) => held.click = Some((spot, 0)),
                    (None, _) => warn!("drive: no {words:?} in sight to click"),
                }
            }
            Ask::Put(words, spot) => {
                let near = player
                    .single()
                    .map(|(at, ..)| at.translation())
                    .unwrap_or_default();
                held.put = pieces
                    .iter()
                    .filter(|(_, placed, _)| placed.piece.contains(&words))
                    .filter(|(piece, ..)| {
                        parents
                            .iter_ancestors(*piece)
                            .any(|up| stations.contains(up))
                    })
                    .min_by(|(_, _, a), (_, _, b)| {
                        a.translation()
                            .distance_squared(near)
                            .total_cmp(&b.translation().distance_squared(near))
                    })
                    .map(|(_, _, there)| there.transform_point(spot));
            }
            Ask::UseNear(words, spot) => {
                let near = player
                    .single()
                    .map(|(at, ..)| at.translation())
                    .unwrap_or_default();
                held.using = pieces
                    .iter()
                    .filter(|(_, placed, _)| placed.piece.contains(&words))
                    .min_by(|(_, _, a), (_, _, b)| {
                        a.translation()
                            .distance_squared(near)
                            .total_cmp(&b.translation().distance_squared(near))
                    })
                    .map(|(piece, _, there)| {
                        let at = spot.map_or(there.translation(), |s| there.transform_point(s));
                        (piece, at)
                    });
                if held.using.is_none() {
                    warn!("drive: no {words:?} to use");
                }
            }
            Ask::Face(words) => {
                let Ok((.., at)) = player.single() else {
                    continue;
                };
                let piece = pieces
                    .iter()
                    .filter(|(_, placed, _)| placed.piece.contains(&words))
                    .map(|(_, _, there)| there.translation())
                    .min_by(|a, b| {
                        a.distance_squared(at.translation)
                            .total_cmp(&b.distance_squared(at.translation))
                    });
                let Some(piece) = piece else {
                    warn!("drive: no {words:?} to face");
                    continue;
                };
                let way = (piece - at.translation)
                    .with_y(0.0)
                    .normalize_or(Vec3::NEG_Z);
                frames.write(crate::actors::camera::Frame {
                    yaw: Some((-way.x).atan2(-way.z)),
                    ..default()
                });
            }
            Ask::Hurt(force, from) => {
                if let Ok((_, mut figure, _)) = player.single_mut() {
                    let from = from.unwrap_or(figure.blows as f32 * std::f32::consts::FRAC_PI_2);
                    figure.struck_by(from, force);
                }
            }
            Ask::Stun(seconds) => {
                if let Ok((_, mut figure, _)) = player.single_mut() {
                    figure.stun(seconds);
                }
            }
            Ask::Sit => {
                sit.write(default());
            }
            Ask::Down(lies) => {
                if let Ok((_, mut figure, _)) = player.single_mut() {
                    figure.fallen = Some(0.0);
                    held.lying = Some((0.0, lies));
                }
            }
            Ask::Click(text) => {
                let spot = labels
                    .iter()
                    .find(|(said, ..)| said.0.eq_ignore_ascii_case(&text))
                    .map(|(_, node, at)| at.translation * node.inverse_scale_factor());
                match spot {
                    Some(spot) => held.click = Some((spot, 0)),
                    None => warn!("drive: nothing reads {text:?} to click"),
                }
            }
            Ask::Shot(path) => {
                commands
                    .spawn(super::record::screenshot(canvas.as_deref()))
                    .observe(save_new(path));
            }
            Ask::Move(by) => held.moved += by,
            Ask::Weather(at) => commands.insert_resource(crate::world::clouds::Held(at)),
            Ask::Look(yaw, pitch, far) => {
                frames.write(crate::actors::camera::Frame {
                    yaw: yaw.map(f32::to_radians),
                    pitch: pitch.map(f32::to_radians),
                    distance: far,
                    reach: far.map(|far| Vec2::new(far, far)),
                    ..default()
                });
            }
            Ask::Eye(by, yaw, pitch) => commands.queue(move |world: &mut World| {
                if let Some(mut framing) = world.get_resource_mut::<crate::tools::views::Framing>()
                {
                    framing.aim(by, yaw.map(f32::to_radians), pitch.map(f32::to_radians));
                }
            }),
        }
    }
    for button in held.down.clone() {
        send(button, ButtonState::Pressed);
    }
    if let Some(position) = held.point.take() {
        cursor.set_cursor_position(Some(position));
    }
    if let Some((position, stage)) = held.click {
        if let Some(canvas) = &canvas {
            super::record::click(&mut pointer, canvas, position, stage);
        }
        match stage {
            0 => {
                // What reads the window's own cursor, not its messages.
                cursor.set_cursor_position(Some(position));
                window_events.write(WindowEvent::CursorMoved(CursorMoved {
                    window,
                    position,
                    delta: None,
                }));
            }
            1 => send(Button::Mouse(MouseButton::Left), ButtonState::Pressed),
            _ => send(Button::Mouse(MouseButton::Left), ButtonState::Released),
        }
        held.click = (stage < 2).then_some((position, stage + 1));
    }
    if let Some((lain, lies)) = held.lying {
        let lain = lain + time.delta_secs();
        held.lying = (lain < lies).then_some((lain, lies));
        if held.lying.is_none()
            && let Ok((_, mut figure, _)) = player.single_mut()
        {
            figure.fallen = None;
        }
    }
}

fn named(bearing: Bearing, bodies: &Bodies) -> String {
    match bearing {
        Bearing::Body(n) => bodies
            .0
            .get(n)
            .map_or(String::new(), |body| body.key.to_owned()),
        Bearing::Station => "station".to_owned(),
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn state(
    time: Res<Time<Real>>,
    (spatial, parts, placings, packs, hands, allies, drones): (
        Option<avian3d::prelude::SpatialQuery>,
        Query<&crate::places::scene::pieces::Part>,
        Query<&crate::places::scene::pieces::Placed>,
        Query<(&Name, &GlobalTransform)>,
        Query<
            (
                Has<crate::items::tabletop::Carrying>,
                Has<crate::items::tabletop::RifleLaid>,
            ),
            With<crate::actors::people::Player>,
        >,
        Query<
            &crate::actors::figure::Figure,
            (
                With<crate::actors::people::Ally>,
                With<crate::craft::seat::Sitting>,
            ),
        >,
        Query<&GlobalTransform, With<crate::craft::drone::Drone>>,
    ),
    screen: Option<Res<State<crate::base::Screen>>>,
    arrival: Option<Res<crate::places::city::Arrival>>,
    loading: Query<(), With<crate::places::city::Loading>>,
    (space, globe, bodies, course, drive, flight, orbit): (
        Option<Res<Space>>,
        Option<Res<Globe>>,
        Option<Res<Bodies>>,
        Option<Res<Course>>,
        Option<Res<crate::world::space::Drive>>,
        Option<Res<crate::craft::ship::MouseFlight>>,
        Option<Res<crate::actors::camera::Orbit>>,
    ),
    eye: Query<&GlobalTransform, With<Eye>>,
    pilots: Query<(), With<crate::craft::ship::Aboard>>,
    ships: Query<
        (&GlobalTransform, &crate::craft::ship::Ship),
        With<crate::actors::camera::Followed>,
    >,
    stowed: Query<(), (With<Stowed>, Allow<Disabled>)>,
    docking: Option<Res<crate::places::station::Docking>>,
    weather: Option<Res<crate::world::clouds::Held>>,
    hobs: Query<(&crate::places::scene::pieces::Placed, &GlobalTransform)>,
    (mode, seated, parked, walker, starship, fleet, snapped): (
        Option<Res<State<crate::base::Mode>>>,
        Query<
            (),
            (
                With<crate::actors::people::Player>,
                With<crate::craft::seat::Sitting>,
            ),
        >,
        Query<
            (),
            (
                With<crate::craft::starship::Starship>,
                With<crate::craft::ship::Parked>,
            ),
        >,
        Query<
            (
                &GlobalTransform,
                Option<&crate::items::cooking::Skills>,
                Has<crate::items::cooking::Cooking>,
            ),
            With<crate::actors::people::Player>,
        >,
        Query<&GlobalTransform, With<crate::craft::starship::Starship>>,
        Option<Res<crate::craft::aboard::Ships>>,
        Option<Res<crate::craft::aboard::snap::Snapped>>,
    ),
) {
    let (Some(space), Some(globe), Some(course)) = (space, globe, course) else {
        return;
    };
    // What is below a place, how far and which piece.
    let under = |at: Vec3| {
        let hit = spatial.as_ref()?.cast_ray(
            at + Vec3::Y,
            Dir3::NEG_Y,
            200.0,
            true,
            &avian3d::prelude::SpatialQueryFilter::from_mask(crate::places::solid::Layer::Prop),
        )?;
        let piece = (parts.get(hit.entity).ok())
            .and_then(|part| placings.get(part.0).ok())
            .map(|placed| placed.piece.clone());
        Some(json!({ "m": hit.distance - 1.0, "piece": piece }))
    };
    // A piece set down by a sitter: what it stands on, and how far from them.
    let set_down = |name: &str, foot: Vec3| {
        let (_, at) = packs.iter().find(|(named, _)| named.as_str() == name)?;
        let foot = at.transform_point(foot);
        let mut on = under(foot)?;
        on["from_walker"] = json!(
            walker
                .single()
                .ok()
                .map(|(who, ..)| who.translation().distance(foot))
        );
        Some(on)
    };
    let ready = matches!(
        arrival.as_deref(),
        Some(crate::places::city::Arrival::Arrived)
    ) && loading.is_empty();
    let ship = ships.iter().next();
    // Flying in the air, the marks are read from where the ship is over the planet.
    let place = (space.at).or_else(|| ship.map(|(at, _)| globe.out(at.translation())));
    let ahead = match (place, bodies.as_deref(), eye.single()) {
        (Some(at), Some(bodies), Ok(eye)) => {
            nearest_ahead(bodies, &globe, at, eye.forward().as_vec3()).map(|b| named(b, bodies))
        }
        _ => None,
    };
    let clear_km = match (space.at, bodies.as_deref()) {
        (Some(at), Some(bodies)) => bodies
            .0
            .iter()
            .map(|body| ((at - body.centre).length() - body.radius) / 1000.0)
            .reduce(f64::min),
        _ => None,
    };
    let marks: serde_json::Map<String, serde_json::Value> =
        match (place, bodies.as_deref(), eye.single()) {
            (Some(at), Some(bodies), Ok(eye)) => Bearing::all(bodies)
                .filter(|bearing| space.at.is_some() || *bearing != Bearing::Body(globe.body))
                .filter_map(|bearing| {
                    let (centre, _) = bearing.lies(bodies)?;
                    let way = globe.turned((centre - at).try_normalize()?);
                    let seen = eye.rotation().inverse() * way;
                    let across = seen.x.atan2(-seen.z).to_degrees();
                    let up = seen.y.clamp(-1.0, 1.0).asin().to_degrees();
                    Some((named(bearing, bodies), json!([across.round(), up.round()])))
                })
                .collect(),
            _ => default(),
        };
    let course = course
        .0
        .zip(bodies.as_deref())
        .map(|(bearing, bodies)| named(bearing, bodies));
    let mut said = json!({
        "t": time.elapsed_secs(),
        "screen": screen.map(|screen| format!("{:?}", screen.get())),
        "ready": ready,
        "aboard": !pilots.is_empty(),
        "body": globe.body,
        "out": space.at.is_some(),
        "clear_km": clear_km,
        "course": course,
        "drive": drive.is_some_and(|drive| drive.0),
        "mouse_flight": flight.is_some_and(|flight| flight.0),
        "aim": orbit.map(|orbit| orbit.pitch.to_degrees().round()),
        "docked": docking.is_some_and(|docking| docking.zone.is_some()),
        "ahead": ahead,
        "marks": marks,
        "heading": ship.map(|(_, ship)| ship.heading.to_degrees().round()),
        "speed": ship.map(|(_, ship)| ship.velocity.length()),
        "clear_m": ship.map(|(_, ship)| ship.clearance()),
        "hull_lost": ship.map(|(_, ship)| ship.hull.most - ship.hull.now),
        "assist": ship.map(|(_, ship)| ship.assist),
        "pitch": ship.map(|(_, ship)| ship.attitude().0.to_degrees().round()),
        "upright": ship.map(|(at, _)| (at.rotation() * Vec3::Y).y),
        "free": ship.is_some_and(|(_, ship)| ship.free.is_some()),
        "climb": ship.map(|(_, ship)| ship.velocity.y),
        "mode": mode.map(|mode| format!("{:?}", mode.get())),
        "seated": !seated.is_empty(),
        "parked": !parked.is_empty(),
        "borne": walker
            .single()
            .ok()
            .zip(starship.single().ok())
            .map(|((who, ..), ship)| who.translation().distance(ship.translation())),
        "walker": walker.single().ok().map(|(who, ..)| who.translation().to_array()),
        "under": walker
            .single()
            .ok()
            .and_then(|(who, ..)| under(who.translation())),
        "pack": set_down(crate::items::gear::SET_DOWN, crate::items::gear::PACK_FOOT),
        "rifle": set_down(crate::items::gear::RIFLE_DOWN, crate::items::gear::RIFLE_FOOT),
        "aboard_at": walker
            .single()
            .ok()
            .zip(starship.single().ok())
            .map(|((who, ..), ship)| {
                let local = ship.affine().inverse().transform_point3(who.translation());
                [local.x, local.y, local.z]
            }),
        "hob_m": walker.single().ok().and_then(|(who, ..)| {
            hobs.iter()
                .filter(|(placed, _)| placed.piece.contains(crate::items::cooking::HOB))
                .map(|(_, at)| at.translation().distance(who.translation()))
                .min_by(f32::total_cmp)
        }),
        "berthed": fleet.is_some_and(|fleet| fleet.at("berth-fore").is_some()),
        "snapped": snapped
            .and_then(|snapped| snapped.0.as_ref().map(|aim| aim.mount.clone())),
        "cooking": walker.single().is_ok_and(|(_, _, cooking)| cooking),
        "cook_xp": walker
            .single()
            .ok()
            .and_then(|(_, skills, _)| skills)
            .map_or(0, |skills| skills.xp("cooking")),
        "ship": ship.map(|(at, _)| at.translation().to_array()),
        "stowed": stowed.iter().count(),
        "dust": weather.map(|held| held.weather_on(time.elapsed_secs(), globe.land.rain <= 0.0).dust),
    });
    said["carrying"] = json!(hands.single().is_ok_and(|(carrying, _)| carrying));
    said["rifle_laid"] = json!(hands.single().is_ok_and(|(_, laid)| laid));
    said["ally_sat"] = json!(allies.iter().any(|ally| ally.seated));
    said["drone_m"] = json!(walker.single().ok().and_then(|(who, ..)| {
        drones
            .iter()
            .map(|d| d.translation().distance(who.translation()))
            .min_by(f32::total_cmp)
    }));
    said["poured"] = json!(
        packs
            .iter()
            .filter(|(name, _)| name.as_str() == crate::items::tabletop::POURED)
            .count()
    );
    *STATE.lock().unwrap() = said.to_string();
}

#[cfg(test)]
mod tests {
    use bevy::render::render_resource::TextureFormat;

    use super::super::costs::tests::Port;
    use super::*;

    /// What is asked is one queue, which a test's app takes whole.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn driven() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin, DrivePlugin));
        app.add_message::<WindowEvent>()
            .add_message::<crate::craft::seat::SitPlayer>()
            .add_message::<crate::actors::camera::Frame>()
            .add_message::<bevy::picking::pointer::PointerInput>();
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app
    }

    #[test]
    fn a_move_reaches_the_motion_the_game_reads_for_one_frame() {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = driven();
        let motion = |app: &App| {
            app.world()
                .resource::<bevy::input::mouse::AccumulatedMouseMotion>()
                .delta
        };
        for path in ["/move?x=120&y=-40", "/move?x=5"] {
            assert!(answer(path, Path::new(".")).is_some_and(|said| said.contains("true")));
        }
        app.update();
        assert_eq!(motion(&app), Vec2::new(125.0, -40.0));
        app.update();
        assert_eq!(motion(&app), Vec2::ZERO);
    }

    #[test]
    fn a_move_or_look_is_read_from_its_query_and_a_bad_move_refused() {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        ASKED.lock().unwrap().clear();
        answer("/look?yaw=90&far=6.5", Path::new("."));
        answer("/move?y=3", Path::new("."));
        assert_eq!(
            std::mem::take(&mut *ASKED.lock().unwrap()),
            [
                Ask::Look(Some(90.0), None, Some(6.5)),
                Ask::Move(Vec2::new(0.0, 3.0))
            ]
        );
        for path in ["/move", "/move?x=far", "/move?x=1&y=", "/move?x=NaN"] {
            assert!(answer(path, Path::new(".")).is_some_and(|said| said.contains("false")));
        }
        assert!(ASKED.lock().unwrap().is_empty());
    }

    #[test]
    fn keys_are_named_as_the_browser_names_them() {
        assert_eq!(key_named("KeyW"), Some(KeyCode::KeyW));
        assert_eq!(key_named("KeyZ"), Some(KeyCode::KeyZ));
        assert_eq!(key_named("Digit1"), Some(KeyCode::Digit1));
        assert_eq!(key_named("ShiftLeft"), Some(KeyCode::ShiftLeft));
        assert_eq!(key_named("Keyw"), None);
        assert_eq!(key_named("KeyWW"), None);
        assert_eq!(
            button_named("MouseLeft"),
            Some(Button::Mouse(MouseButton::Left))
        );
    }

    #[test]
    fn a_held_key_reaches_the_keys_the_game_reads_and_is_let_go() {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = driven();
        assert!(answer("/hold?key=KeyW", Path::new(".")).is_some_and(|said| said.contains("true")));
        app.update();
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(keys.pressed(KeyCode::KeyW));
        answer("/release", Path::new("."));
        app.update();
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        );
        answer("/press?key=KeyC", Path::new("."));
        app.update();
        assert!(
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::KeyC)
        );
        app.update();
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyC)
        );
        assert!(
            answer("/hold?key=Nope", Path::new(".")).is_some_and(|said| said.contains("false"))
        );
        assert_eq!(answer("/sweep", Path::new(".")), None);
    }

    #[test]
    fn a_web_page_plays_nothing_and_the_runner_does() {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        ASKED.lock().unwrap().clear();
        let port = Port::open("driven");
        for headers in port.forged() {
            for line in [
                "GET /hold?key=KeyW",
                "POST /hold?key=KeyW",
                "OPTIONS /hold?key=KeyW",
                "POST /shot?name=a",
                "GET /state",
            ] {
                assert_eq!(port.asked_with(line, &headers).0, "403", "{line} {headers}");
            }
        }
        for line in ["GET /hold?key=KeyW", "GET /shot?name=a", "OPTIONS /release"] {
            assert_eq!(port.asked(line).0, "405", "{line}");
        }
        assert!(ASKED.lock().unwrap().is_empty());
        assert!(port.asked("POST /move?x=far").1.contains("not understood"));
        assert_eq!(port.asked("GET /state").0, "200");
        assert_eq!(port.asked("POST /hold?key=KeyW").0, "200");
        assert_eq!(
            std::mem::take(&mut *ASKED.lock().unwrap()),
            [Ask::Hold(Button::Key(KeyCode::KeyW))]
        );
    }

    #[test]
    fn a_shot_is_asked_for_only_by_a_plain_new_name_in_the_runs_folder() {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        ASKED.lock().unwrap().clear();
        let port = Port::open("shots");
        std::fs::write(port.folder.join("taken.png"), "kept").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/nowhere/at/all.png", port.folder.join("link.png")).unwrap();
        for query in [
            "",
            "?name=",
            "?path=/tmp/a.png",
            "?name=../a",
            "?name=..",
            "?name=/tmp/a",
            "?name=%2e%2e%2fa",
            "?name=sub/a",
            "?name=sub\\a",
            "?name=C:a",
            "?name=a.png",
            "?name=taken",
            #[cfg(unix)]
            "?name=link",
        ] {
            let said = port.asked(&format!("POST /shot{query}")).1;
            assert!(said.contains("false"), "{query}: {said}");
        }
        assert!(ASKED.lock().unwrap().is_empty());
        assert!(port.asked("POST /shot?name=rain_5s").1.contains("true"));
        assert_eq!(
            std::mem::take(&mut *ASKED.lock().unwrap()),
            [Ask::Shot(port.folder.join("rain_5s.png"))]
        );
    }

    #[test]
    fn a_shot_is_written_new_and_never_over_a_file_or_through_a_link() {
        let port = Port::open("written");
        let image = || Image::new_target_texture(2, 2, TextureFormat::Rgba8UnormSrgb, None);
        let path = port.folder.join("a.png");
        write_new(&path, image()).unwrap();
        assert!(std::fs::read(&path).unwrap().starts_with(b"\x89PNG"));
        std::fs::write(&path, "kept").unwrap();
        assert!(write_new(&path, image()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"kept");
        #[cfg(unix)]
        {
            let (link, target) = (port.folder.join("b.png"), port.folder.join("elsewhere"));
            std::os::unix::fs::symlink(&target, &link).unwrap();
            assert!(write_new(&link, image()).is_err());
            assert!(!target.exists());
        }
    }
}
