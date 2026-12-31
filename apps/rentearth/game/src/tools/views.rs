//! Z frames a picture for the site: the world is held, the eye flies free, and
//! Enter keeps it as a screenshot (`media.rs`) with a still of it. Enter again
//! from there, at another hour or weather, keeps another take of it.
//!
//! - WASD go, Space and Ctrl rise and sink, Shift hurries, a drag turns.
//! - Scroll zooms, `[` and `]` wind the day, `\` takes the next weather, Tab the
//!   next slot.
//! - Z or Escape leaves.
//!
//! Only where there is a `captures` beside the game, so not in a build sent out.
//!
//! `RENTEARTH_VIEW=<ref>[/<take>]` sets its cast down and frames it again: Enter
//! writes what is measured anew. With `RENTEARTH_SHOT` it is a shot of it, and
//! the hour, moon and weather the save's world holds (`world::kept`) are tried
//! in the take's stead.
//! `RENTEARTH_CAPTURES`, `RENTEARTH_MEDIA` and `RENTEARTH_STILLS` are where the
//! slots, the screenshots and the stills are.

use std::path::{Path, PathBuf};

use bevy::camera::RenderTarget;
use bevy::camera::visibility::VisibilitySystems;
use bevy::ecs::system::SystemParam;
use bevy::input::ButtonState;
use bevy::input::InputSystems;
use bevy::input::keyboard::{KeyboardFocusLost, KeyboardInput, keyboard_input_system};
use bevy::input::mouse::{
    AccumulatedMouseMotion, AccumulatedMouseScroll, MouseButtonInput, MouseScrollUnit,
    accumulate_mouse_motion_system, accumulate_mouse_scroll_system, mouse_button_input_system,
};
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot as Capture, save_to_disk};
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use kbve_proto::kbve::media::v1::{
    Camera as Frame, Media, MediaKind, Moment, Scene, Screenshot, Stand, Take,
};
use serde::Deserialize;

use crate::actors::beast::{Beast, Posed};
use crate::actors::camera::{Eye, Orbit};
use crate::actors::figure::Figure;
use crate::actors::people::{Ally, Player};
use crate::craft::ship::{Aboard, Ship, Stilled, embark};
use crate::items::gear::Wears;
use crate::places::scene::Whereabouts;
use crate::places::solid::Body;
use crate::tools::media;
use crate::ui::story::Story;
use crate::world::clouds::{Held, NAMED};
use crate::world::planet::Globe;
use crate::world::sky::Day;
use crate::world::space::Space;

const SLOTS: &str = "slots.json";
/// Metres a second the eye flies, and hurried.
const FLIES: f32 = 12.0;
const HURRIES: f32 = 90.0;
const TILT: f32 = 89.0_f32.to_radians();
/// Degrees the eye's height of view is kept between.
const NARROWEST: f32 = 8.0;
const WIDEST: f32 = 80.0;
/// Hours a second the day is wound.
const WIND: f32 = 3.0;
/// Metres from the eye a beast is of the picture.
const OF_IT: f32 = 150.0;
/// Frames a still is drawn for before it is taken, for TAA to settle in, and
/// frames it is given to reach the disk.
const DRAWN: u32 = 45;
const WRITTEN: u32 = 300;

const LINE: Color = Color::srgb(1.0, 0.9, 0.55);
const BACKING: Color = Color::srgba(0.02, 0.03, 0.05, 0.75);
const CALM: Color = Color::srgba(0.55, 0.9, 1.0, 0.8);

pub struct ViewsPlugin;

impl Plugin for ViewsPlugin {
    fn build(&self, app: &mut App) {
        if let Some(name) = crate::base::dev::get("RENTEARTH_VIEW") {
            match Replay::of(&media::dir(), name) {
                Ok(replay) => {
                    app.insert_resource(replay)
                        .add_systems(PostStartup, wind_to)
                        .add_systems(
                            Update,
                            (stand, pose)
                                .chain()
                                .before(begin)
                                .run_if(resource_exists::<Replay>),
                        );
                }
                Err(why) => error!("views: {why}"),
            }
        }
        use crate::world::anchor::CarryApp;
        app.init_resource::<Framing>()
            .carry_resource::<Framing>()
            .init_resource::<Down>()
            .add_systems(
                PreUpdate,
                listen
                    .in_set(InputSystems)
                    .after(keyboard_input_system)
                    .after(mouse_button_input_system)
                    .after(accumulate_mouse_motion_system)
                    .after(accumulate_mouse_scroll_system)
                    .before(crate::base::Phase::Listen),
            )
            .add_systems(Update, (begin, fly, keep, take, guide).chain())
            .add_systems(
                PostUpdate,
                (
                    place.in_set(crate::base::Phase::Framed),
                    strip.before(VisibilitySystems::VisibilityPropagate),
                ),
            );
    }
}

/// A place on the site a picture goes.
#[derive(Deserialize, Clone, Debug)]
struct Slot {
    name: String,
    width: u32,
    height: u32,
    #[serde(default)]
    calm_min: Option<Corner>,
    #[serde(default)]
    calm_max: Option<Corner>,
}

/// As kbve.media.v1 writes a slot's corners: shares of the frame from its top left.
#[derive(Deserialize, Clone, Copy, Debug)]
struct Corner {
    x: f32,
    y: f32,
}

#[derive(Deserialize)]
struct SlotFile {
    slots: Vec<Slot>,
}

impl Slot {
    fn aspect(&self) -> f32 {
        self.width as f32 / self.height as f32
    }
}

/// A screenshot stood at again, and when its cast was set down.
#[derive(Resource)]
pub struct Replay {
    name: String,
    shot: Screenshot,
    take: Take,
    /// The beasts yet to be stood in their places.
    beasts: Vec<Stand>,
    /// How far over the world's own place for it the picture is (`Space::lift`).
    lift: Vec3,
    pub since: Option<f32>,
}

impl Replay {
    fn of(dir: &Path, said: &str) -> Result<Self, String> {
        let (name, wanted) = said.split_once('/').unwrap_or((said, ""));
        let shot = media::read(dir, name)?.screenshot.ok_or("no screenshot")?;
        let take = shot
            .takes
            .iter()
            .find(|take| wanted.is_empty() || take.name == wanted)
            .cloned()
            .ok_or_else(|| format!("{name} has no take named {wanted}"))?;
        let beasts = (shot.cast.iter().filter(|s| s.who == "beast").cloned()).collect();
        Ok(Self {
            name: name.to_owned(),
            shot,
            take,
            beasts,
            lift: Vec3::ZERO,
            since: None,
        })
    }

    pub fn scene(&self) -> Option<&Scene> {
        self.shot.scene.as_ref()
    }

    fn who(&self, who: &str) -> Option<&Stand> {
        self.shot.cast.iter().find(|stand| stand.who == who)
    }

    fn camera(&self) -> Frame {
        self.shot.camera.unwrap_or_default()
    }

    /// Where it is seen from, in the world.
    fn stood(&self) -> Transform {
        let mut at = stood(&self.camera());
        at.translation -= self.lift;
        at
    }
}

/// Where a frame looks from.
fn stood(frame: &Frame) -> Transform {
    let from = frame.from.as_ref().map(media::at).unwrap_or_default();
    Transform::from_translation(from).with_rotation(Quat::from_euler(
        EulerRot::YXZ,
        (frame.yaw as f32).to_radians(),
        (frame.pitch as f32).to_radians(),
        0.0,
    ))
}

/// Whether the ally goes as she will, rather than stands for a picture.
pub fn ally_free(replay: Option<Res<Replay>>) -> bool {
    replay.is_none_or(|replay| replay.since.is_none() || replay.who("ally").is_none())
}

impl crate::world::anchor::Carried for Framing {
    fn carry(&mut self, by: &crate::world::anchor::Rebased) {
        self.at = by.place(self.at);
        self.yaw += by.yaw();
    }
}

#[derive(Resource, Default)]
pub struct Framing {
    open: bool,
    at: Vec3,
    yaw: f32,
    pitch: f32,
    /// Degrees, over the window's height.
    fov: f32,
    /// The eye's own, put back on leaving.
    had_fov: f32,
    /// The world was stopped already, as by a story.
    held: bool,
    slots: Vec<Slot>,
    slot: usize,
    said: String,
    asked: Asked,
    taking: Option<Taking>,
    /// `fov` is the frame's, to be made the window's.
    refit: bool,
    /// The weather it was held at before.
    had_weather: Option<usize>,
    /// The screenshot framed again, and its take.
    of: Option<(String, Take)>,
    /// The one last kept, and from where.
    kept: Option<(String, Frame)>,
}

impl Framing {
    /// The open eye moved by `by`, and turned where asked.
    pub fn aim(&mut self, by: Vec3, yaw: Option<f32>, pitch: Option<f32>) {
        if !self.open {
            return;
        }
        self.at += by;
        self.yaw = yaw.unwrap_or(self.yaw);
        self.pitch = pitch.map_or(self.pitch, |pitch| pitch.clamp(-TILT, TILT));
    }
}

#[derive(Default, Clone, Copy)]
struct Asked {
    toggle: bool,
    leave: bool,
    keep: bool,
    next: bool,
    weather: bool,
    way: Vec3,
    hurried: bool,
    look: Vec2,
    zoom: f32,
    wind: f32,
}

/// A still being taken.
struct Taking {
    path: PathBuf,
    canvas: Handle<Image>,
    had: RenderTarget,
    fov: f32,
    frames: u32,
    asked_at: Option<u32>,
}

#[derive(Component)]
struct Guide;
#[derive(Component)]
struct Edge;
#[derive(Component)]
struct Calm;
#[derive(Component)]
struct Words;
/// On an interface put away for a picture, with how it was seen.
#[derive(Component)]
struct PutAway(Visibility);

/// Whether the screen is the game's own, and not a picture's.
pub fn in_play(framing: Res<Framing>, replay: Option<Res<Replay>>) -> bool {
    !framing.open && replay.is_none()
}

/// What is held, by the events themselves: the game's own record is emptied
/// each frame a picture is framed, and then never hears a key let go.
#[derive(Resource, Default)]
struct Down {
    keys: HashSet<KeyCode>,
    buttons: HashSet<MouseButton>,
}

fn captures() -> PathBuf {
    crate::base::dev::get("RENTEARTH_CAPTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../captures")))
}

fn stills() -> PathBuf {
    crate::base::dev::get("RENTEARTH_STILLS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../target/rentearth-captures"
            ))
        })
}

fn still(name: &str, take: &str) -> PathBuf {
    stills().join(format!("{name}--{take}.png"))
}

fn slots(dir: &Path) -> Vec<Slot> {
    let read = crate::base::kept::read::<SlotFile>(&dir.join(SLOTS));
    match read {
        Some(file) if !file.slots.is_empty() => file.slots,
        _ => vec![Slot {
            name: "free".into(),
            width: 1920,
            height: 1080,
            calm_min: None,
            calm_max: None,
        }],
    }
}

fn slug(text: &str) -> String {
    text.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// The place, and the first number not taken.
fn named(place: Option<&str>, taken: &[String]) -> String {
    let stem = slug(place.unwrap_or("open"));
    numbered(&stem, true, taken)
}

/// `stem`, with the first number not taken: from the start, or where it is taken.
fn numbered(stem: &str, always: bool, taken: &[String]) -> String {
    let free = |name: &String| !taken.contains(name);
    std::iter::once(stem.to_owned())
        .filter(|_| !always)
        .chain((1 + usize::from(!always)..).map(|n| format!("{stem}-{n}")))
        .find(free)
        .unwrap_or_default()
}

/// The largest frame of `aspect` in a window.
fn fit(window: Vec2, aspect: f32) -> Vec2 {
    match window.x / window.y > aspect {
        true => Vec2::new(window.y * aspect, window.y),
        false => Vec2::new(window.x, window.x / aspect),
    }
}

/// Degrees high a frame `share` of the window's height sees.
fn seen(fov: f32, share: f32) -> f32 {
    2.0 * ((fov.to_radians() / 2.0).tan() * share).atan().to_degrees()
}

type Events<'w, 's> = (
    MessageReader<'w, 's, KeyboardInput>,
    MessageReader<'w, 's, MouseButtonInput>,
    MessageReader<'w, 's, KeyboardFocusLost>,
);

#[allow(clippy::too_many_arguments)]
fn listen(
    mut framing: ResMut<Framing>,
    mut down: ResMut<Down>,
    replay: Option<Res<Replay>>,
    (mut typed, mut clicked, mut lost): Events,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut motion: ResMut<AccumulatedMouseMotion>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
    cursor: Query<&CursorOptions, With<PrimaryWindow>>,
) {
    let mut pressed = HashSet::new();
    for event in typed.read() {
        match event.state {
            ButtonState::Pressed => {
                if down.keys.insert(event.key_code) {
                    pressed.insert(event.key_code);
                }
            }
            ButtonState::Released => {
                down.keys.remove(&event.key_code);
            }
        }
    }
    for event in clicked.read() {
        match event.state {
            ButtonState::Pressed => down.buttons.insert(event.button),
            ButtonState::Released => down.buttons.remove(&event.button),
        };
    }
    if lost.read().next().is_some() {
        down.keys.clear();
        down.buttons.clear();
    }
    framing.asked = Asked::default();
    // A shot hears nothing: what is typed elsewhere must not reach it.
    if replay.is_some() || crate::base::dev::set("RENTEARTH_SHOT") {
        return;
    }
    framing.asked.toggle =
        pressed.contains(&KeyCode::KeyZ) && (framing.open || captures().is_dir());
    if !framing.open {
        return;
    }
    let held = |any: &[KeyCode]| any.iter().any(|key| down.keys.contains(key)) as u8 as f32;
    let grabbed = cursor
        .single()
        .is_ok_and(|cursor| cursor.grab_mode != CursorGrabMode::None);
    framing.asked = Asked {
        toggle: framing.asked.toggle,
        leave: pressed.contains(&KeyCode::Escape),
        keep: pressed.contains(&KeyCode::Enter),
        next: pressed.contains(&KeyCode::Tab),
        weather: pressed.contains(&KeyCode::Backslash),
        way: Vec3::new(
            held(&[KeyCode::KeyD]) - held(&[KeyCode::KeyA]),
            held(&[KeyCode::Space]) - held(&[KeyCode::ControlLeft, KeyCode::ControlRight]),
            held(&[KeyCode::KeyS]) - held(&[KeyCode::KeyW]),
        ),
        hurried: held(&[KeyCode::ShiftLeft, KeyCode::ShiftRight]) > 0.0,
        look: match grabbed || !down.buttons.is_empty() {
            true => motion.delta,
            false => Vec2::ZERO,
        },
        zoom: match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        },
        wind: held(&[KeyCode::BracketRight]) - held(&[KeyCode::BracketLeft]),
    };
    keys.reset_all();
    buttons.reset_all();
    motion.delta = Vec2::ZERO;
    scroll.delta = Vec2::ZERO;
}

type HeldStill = Or<(With<Posed>, With<Stilled>)>;

/// Opened and left: the world stops, and goes on unless it was stopped before.
#[allow(clippy::too_many_arguments)]
fn begin(
    mut commands: Commands,
    mut framing: ResMut<Framing>,
    mut world: ResMut<Time<Virtual>>,
    mut held: ResMut<Held>,
    replay: Option<Res<Replay>>,
    eye: Query<(&Transform, &Projection), With<Eye>>,
    held_still: Query<Entity, HeldStill>,
) {
    if framing.taking.is_some() {
        return;
    }
    // One framed again opens where it was framed, its beasts in their places.
    let again = replay.filter(|replay| {
        !crate::base::dev::set("RENTEARTH_SHOT")
            && (replay.since)
                .is_some_and(|since| replay.beasts.is_empty() || world.elapsed_secs() > since + 6.0)
    });
    let asked = framing.asked;
    if framing.open && (asked.toggle || asked.leave) {
        framing.open = false;
        *held = Held(framing.had_weather);
        for still in &held_still {
            commands.entity(still).remove::<(Posed, Stilled)>();
        }
        if !framing.held {
            world.unpause();
        }
    } else if !framing.open && (asked.toggle || again.is_some()) {
        let Ok((at, Projection::Perspective(lens))) = eye.single() else {
            return;
        };
        let at = again.as_ref().map_or(*at, |again| again.stood());
        let (yaw, pitch, _) = at.rotation.to_euler(EulerRot::YXZ);
        *framing = Framing {
            open: true,
            at: at.translation,
            yaw,
            pitch,
            fov: lens.fov.to_degrees(),
            had_fov: lens.fov,
            held: world.is_paused(),
            slots: slots(&captures()),
            slot: framing.slot,
            had_weather: held.0,
            of: again.as_ref().map(|a| (a.name.clone(), a.take.clone())),
            ..default()
        };
        framing.slot = framing.slot.min(framing.slots.len() - 1);
        if let Some(slot) = again.as_ref().and_then(|again| again.take.slot.as_deref()) {
            framing.slot = (framing.slots.iter())
                .position(|s| s.name == *slot)
                .unwrap_or(0);
        }
        if let Some(again) = again {
            // Its fov is the frame's height, which a wider window's is more than.
            framing.fov = again.camera().fov as f32;
            framing.refit = true;
            commands.remove_resource::<Replay>();
        }
        *held = Held(Some(held.nearest(world.elapsed_secs())));
    }
    if framing.open && !world.is_paused() {
        world.pause();
    }
}

fn fly(
    mut framing: ResMut<Framing>,
    mut day: ResMut<Day>,
    mut held: ResMut<Held>,
    real: Res<Time<Real>>,
    eye: Query<&Camera, With<Eye>>,
) {
    if !framing.open || framing.taking.is_some() {
        return;
    }
    if framing.refit
        && let Some(window) = eye.single().ok().and_then(Camera::logical_viewport_size)
    {
        let share = fit(window, framing.slots[framing.slot].aspect()).y / window.y;
        framing.fov = seen(framing.fov, 1.0 / share);
        framing.refit = false;
    }
    let dt = real.delta_secs().min(0.1);
    let asked = framing.asked;
    framing.yaw -= asked.look.x * 0.003;
    framing.pitch = (framing.pitch - asked.look.y * 0.003).clamp(-TILT, TILT);
    let turned = Quat::from_euler(EulerRot::YXZ, framing.yaw, framing.pitch, 0.0);
    let way = turned * (asked.way * Vec3::new(1.0, 0.0, 1.0)) + Vec3::Y * asked.way.y;
    let pace = match asked.hurried {
        true => HURRIES,
        false => FLIES,
    };
    framing.at += way.normalize_or_zero() * pace * dt;
    framing.fov = (framing.fov * (-asked.zoom * 0.04).exp()).clamp(NARROWEST, WIDEST);
    if asked.wind != 0.0 {
        day.hour = (day.hour + asked.wind * WIND * dt).rem_euclid(24.0);
    }
    if asked.weather {
        held.0 = held.0.map(|at| (at + 1) % NAMED.len());
    }
    if asked.next {
        framing.slot = (framing.slot + 1) % framing.slots.len();
    }
}

/// All that stands in a picture.
#[derive(SystemParam)]
#[allow(clippy::type_complexity)]
struct Cast<'w, 's> {
    player:
        Query<'w, 's, (&'static Transform, &'static Figure, Option<&'static Wears>), With<Player>>,
    allies: Query<
        'w,
        's,
        (&'static Transform, &'static Figure, Option<&'static Wears>),
        (With<Ally>, Without<Player>),
    >,
    ships: Query<'w, 's, (Entity, &'static Transform, &'static Ship)>,
    beasts: Query<'w, 's, (Entity, &'static Transform, &'static Beast)>,
    pilots: Query<'w, 's, &'static Aboard>,
    globe: Res<'w, Globe>,
    space: Res<'w, Space>,
}

impl Cast<'_, '_> {
    /// How far over the world's place for it the ship being flown is.
    fn lift(&self) -> Vec3 {
        let flown = self.pilots.iter().next().map(Aboard::ship);
        flown
            .and_then(|ship| self.ships.get(ship).ok())
            .map_or(Vec3::ZERO, |(_, at, _)| {
                self.space.lift(&self.globe, at.translation)
            })
    }

    /// Told from `eye`: the beasts near it, and whoever else there is.
    fn told(&self, eye: Vec3) -> Vec<Stand> {
        let figure = |who, (at, figure, wears): (&Transform, &Figure, Option<&Wears>)| Stand {
            outfit: wears.map(Wears::said).filter(|said| !said.is_empty()),
            ..media::stand(who, at.translation, figure.yaw)
        };
        let aboard = self.pilots.iter().next().map(Aboard::ship);
        let mut cast = Vec::new();
        if aboard.is_none() {
            cast.extend(self.player.iter().map(|player| figure("player", player)));
        }
        cast.extend(self.allies.iter().map(|ally| figure("ally", ally)));
        for (entity, at, ship) in &self.ships {
            let mut stand = media::stand("ship", at.translation, ship.heading);
            stand.r#ref = Some(ship.frame.to_owned());
            if aboard == Some(entity) {
                let (_, pitch, roll) = at.rotation.to_euler(EulerRot::YXZ);
                stand.at = Some(media::vec(at.translation + self.lift()));
                stand.pitch = Some(pitch.to_degrees() as f64);
                stand.roll = Some(roll.to_degrees() as f64);
                stand.velocity = Some(media::way(ship.velocity));
            }
            cast.push(stand);
        }
        let mut beasts: Vec<_> = (self.beasts.iter())
            .filter(|(_, at, _)| at.translation.distance(eye) < OF_IT)
            .collect();
        beasts.sort_by_key(|(entity, ..)| *entity);
        cast.extend(beasts.into_iter().map(|(_, at, beast)| Stand {
            outfit: Some(skin(beast.skin())),
            ..media::stand("beast", at.translation, beast.yaw())
        }));
        cast
    }
}

fn skin(skin: u8) -> String {
    format!("skin-{skin}")
}

/// What Enter keeps: the screenshot's name, and its take's.
fn kept(
    dir: &Path,
    framing: &Framing,
    place: Option<(&str, &str)>,
    shot: Screenshot,
    mut take: Take,
) -> Result<(String, String), String> {
    let frame = shot.camera.unwrap_or_default();
    let again = framing.of.as_ref().map(|(name, _)| name);
    let same = (framing.kept.as_ref()).and_then(|(name, at)| (*at == frame).then_some(name));
    let Some(name) = again.or(same) else {
        let name = named(place.map(|(of, _)| of), &media::names(dir));
        let called = take.name.clone();
        media::add(
            dir,
            &Media {
                r#ref: name.clone(),
                title: place.map_or("In the open", |(_, name)| name).to_owned(),
                project: "rentearth".into(),
                kind: MediaKind::Screenshot as i32,
                screenshot: Some(Screenshot {
                    takes: vec![take],
                    ..shot
                }),
                ..Media::default()
            },
        )?;
        return Ok((name, called));
    };
    if again.is_some() {
        media::again(dir, name, &shot)?;
    }
    let had = media::read(dir, name)?.screenshot.unwrap_or_default().takes;
    if let Some((_, of)) = &framing.of
        && of
            .moment
            .as_ref()
            .zip(take.moment.as_ref())
            .is_some_and(|(a, b)| alike(a, b))
    {
        return Ok((name.clone(), of.name.clone()));
    }
    let names: Vec<String> = had.into_iter().map(|take| take.name).collect();
    take.name = numbered(&take.name, false, &names);
    media::another(dir, name, &take)?;
    Ok((name.clone(), take.name))
}

/// Whether two moments are one, as near as they are written.
fn alike(a: &Moment, b: &Moment) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < 0.002;
    near(a.hour, b.hour)
        && near(a.moon.unwrap_or(0.5), b.moon.unwrap_or(0.5))
        && a.weather == b.weather
}

#[allow(clippy::too_many_arguments)]
fn keep(
    mut commands: Commands,
    mut framing: ResMut<Framing>,
    mut images: ResMut<Assets<Image>>,
    day: Res<Day>,
    held: Res<Held>,
    whereabouts: Res<Whereabouts>,
    (story, script): (Res<Story>, Res<crate::ui::story::script::Script>),
    cast: Cast,
    eye: Query<(Entity, &Camera, Option<&RenderTarget>), With<Eye>>,
) {
    if !framing.open || !framing.asked.keep || framing.taking.is_some() {
        return;
    }
    let Ok((eye, camera, had)) = eye.single() else {
        return;
    };
    let Some(window) = camera.logical_viewport_size() else {
        return;
    };
    let slot = framing.slots[framing.slot].clone();
    let frame = Frame {
        from: Some(media::vec(framing.at + cast.lift())),
        yaw: framing.yaw.to_degrees() as f64,
        pitch: framing.pitch.to_degrees() as f64,
        fov: seen(framing.fov, fit(window, slot.aspect()).y / window.y) as f64,
    };
    let moment = Moment {
        hour: day.hour.rem_euclid(24.0) as f64,
        moon: Some(day.month.rem_euclid(1.0) as f64),
        weather: (held.0)
            .and_then(|at| media::weather(NAMED[at].0))
            .unwrap_or_default() as i32,
    };
    let take = Take {
        name: media::called(&moment),
        moment: Some(moment),
        slot: Some(slot.name.clone()),
        ..Take::default()
    };
    let landmark = whereabouts.0.as_ref();
    let shot = Screenshot {
        place_ref: landmark.map(|at| at.r#ref.clone()),
        place_version: landmark.and_then(|_| media::version(&crate::assets_dir())),
        camera: Some(frame),
        cast: cast.told(framing.at),
        scene: story.0.as_ref().map(|playing| Scene {
            dialogue_ref: script
                .book
                .graph(playing.graph)
                .map_or_else(String::new, |graph| graph.r#ref.to_string()),
            step: playing.said.saturating_sub(1),
            picks: playing.picks.clone(),
        }),
        takes: Vec::new(),
    };
    let place = landmark.map(|at| (at.r#ref.as_str(), at.name.as_str()));
    let done = std::fs::create_dir_all(stills())
        .map_err(|e| e.to_string())
        .and_then(|()| kept(&media::dir(), &framing, place, shot, take))
        .and_then(|(name, take)| {
            // A still left from one since taken out would pass for this one's.
            match std::fs::remove_file(still(&name, &take)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok((name, take)),
            }
        });
    let (name, take) = match done {
        Ok(done) => done,
        Err(why) => {
            error!("views: {why}");
            framing.said = why;
            return;
        }
    };
    let path = still(&name, &take);
    let canvas = images.add(Image::new_target_texture(
        slot.width,
        slot.height,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    commands
        .entity(eye)
        .insert(RenderTarget::Image(canvas.clone().into()));
    info!("views: {name}/{take} kept for {}", slot.name);
    framing.said = format!("{name}/{take} kept");
    framing.kept = Some((name, frame));
    framing.taking = Some(Taking {
        path,
        canvas,
        had: had.cloned().unwrap_or_default(),
        fov: frame.fov as f32,
        frames: 0,
        asked_at: None,
    });
}

fn take(mut commands: Commands, mut framing: ResMut<Framing>, eye: Query<Entity, With<Eye>>) {
    let Some(taking) = framing.taking.as_mut() else {
        return;
    };
    taking.frames += 1;
    match taking.asked_at {
        None if taking.frames >= DRAWN => {
            commands
                .spawn(Capture::image(taking.canvas.clone()))
                .observe(save_to_disk(taking.path.clone()));
            taking.asked_at = Some(taking.frames);
        }
        Some(asked) if taking.path.is_file() || taking.frames > asked + WRITTEN => {
            let lost = !taking.path.is_file();
            let had = taking.had.clone();
            let path = taking.path.display().to_string();
            if let Ok(eye) = eye.single() {
                commands.entity(eye).insert(had);
            }
            framing.taking = None;
            if lost {
                framing.said = format!("no still written at {path}");
                error!("views: no still written at {path}");
            }
        }
        _ => {}
    }
}

/// The eye where the picture is from, after the orbit has had it.
fn place(
    framing: Res<Framing>,
    replay: Option<Res<Replay>>,
    mut eye: Query<(&mut Transform, &mut Projection), With<Eye>>,
    mut was_open: Local<bool>,
) {
    let Ok((mut at, mut lens)) = eye.single_mut() else {
        return;
    };
    let left = std::mem::replace(&mut *was_open, framing.open) && !framing.open;
    let (put, fov) = if framing.open {
        let turned = Quat::from_euler(EulerRot::YXZ, framing.yaw, framing.pitch, 0.0);
        let fov = framing.taking.as_ref().map_or(framing.fov, |t| t.fov);
        (
            Some(Transform::from_translation(framing.at).with_rotation(turned)),
            fov.to_radians(),
        )
    } else if let Some(replay) = replay.as_deref() {
        let frame = replay.camera();
        (Some(replay.stood()), (frame.fov as f32).to_radians())
    } else if left {
        (None, framing.had_fov)
    } else {
        return;
    };
    if let Some(put) = put {
        *at = put;
    }
    if let Projection::Perspective(lens) = &mut *lens
        && lens.fov != fov
    {
        lens.fov = fov;
    }
}

/// The interface is put away for a picture, all but a story's own panel, and
/// the guide while a still is drawn.
#[allow(clippy::type_complexity)]
fn strip(
    mut commands: Commands,
    framing: Res<Framing>,
    replay: Option<Res<Replay>>,
    mut roots: Query<
        (Entity, &mut Visibility, Option<&PutAway>),
        (
            With<UiTargetCamera>,
            Without<Guide>,
            Without<crate::ui::story::panel::Root>,
        ),
    >,
    mut guide: Query<&mut Visibility, With<Guide>>,
) {
    let away = framing.open || replay.is_some();
    for (root, mut seen, put) in &mut roots {
        match (away, put) {
            (true, put) => {
                if put.is_none() {
                    commands.entity(root).insert(PutAway(*seen));
                }
                seen.set_if_neq(Visibility::Hidden);
            }
            (false, Some(put)) => {
                *seen = put.0;
                commands.entity(root).remove::<PutAway>();
            }
            (false, None) => {}
        }
    }
    let shown = match framing.taking.is_some() {
        true => Visibility::Hidden,
        false => Visibility::Inherited,
    };
    for mut guide in &mut guide {
        guide.set_if_neq(shown);
    }
}

fn whole() -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    }
}

/// The slot's frame over the window, where its words lie, and the keys.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn guide(
    mut commands: Commands,
    framing: Res<Framing>,
    day: Res<Day>,
    held: Res<Held>,
    eye: Query<(Entity, &Camera), With<Eye>>,
    up: Query<Entity, With<Guide>>,
    mut frame: Query<&mut Node, (With<Edge>, Without<Calm>)>,
    mut calm: Query<(&mut Node, &mut Visibility), (With<Calm>, Without<Edge>)>,
    mut words: Query<&mut Text, With<Words>>,
) {
    if !framing.open {
        for up in &up {
            commands.entity(up).despawn();
        }
        return;
    }
    let Ok((eye, camera)) = eye.single() else {
        return;
    };
    if up.is_empty() {
        commands
            .spawn((Guide, UiTargetCamera(eye), GlobalZIndex(90), whole()))
            .with_children(|root| {
                root.spawn((
                    Edge,
                    Node {
                        position_type: PositionType::Absolute,
                        border: UiRect::all(Val::Px(2.0)),
                        ..default()
                    },
                    BorderColor::all(LINE),
                ))
                .with_children(|frame| {
                    frame.spawn((
                        Calm,
                        Node {
                            position_type: PositionType::Absolute,
                            border: UiRect::all(Val::Px(1.0)),
                            ..default()
                        },
                        BorderColor::all(CALM),
                    ));
                });
                root.spawn((
                    Words,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(14.0),
                        top: Val::Px(12.0),
                        padding: UiRect::all(Val::Px(8.0)),
                        ..default()
                    },
                    BackgroundColor(BACKING),
                    Text::new(""),
                    TextFont {
                        font_size: FontSize::Px(15.0),
                        ..default()
                    },
                    TextColor(LINE),
                ));
            });
        return;
    }
    let Some(window) = camera.logical_viewport_size() else {
        return;
    };
    let slot = &framing.slots[framing.slot];
    let size = fit(window, slot.aspect());
    let corner = (window - size) / 2.0;
    for mut node in &mut frame {
        let (left, top) = (Val::Px(corner.x), Val::Px(corner.y));
        let (width, height) = (Val::Px(size.x), Val::Px(size.y));
        if (node.left, node.top, node.width, node.height) != (left, top, width, height) {
            (node.left, node.top, node.width, node.height) = (left, top, width, height);
        }
    }
    for (mut node, mut seen) in &mut calm {
        let (Some(min), Some(max)) = (slot.calm_min, slot.calm_max) else {
            seen.set_if_neq(Visibility::Hidden);
            continue;
        };
        seen.set_if_neq(Visibility::Inherited);
        let (left, top) = (Val::Percent(min.x * 100.0), Val::Percent(min.y * 100.0));
        let (width, height) = (
            Val::Percent((max.x - min.x) * 100.0),
            Val::Percent((max.y - min.y) * 100.0),
        );
        if (node.left, node.top, node.width, node.height) != (left, top, width, height) {
            (node.left, node.top, node.width, node.height) = (left, top, width, height);
        }
    }
    let (hour, minute) = (day.hour as u32, (day.hour.fract() * 60.0) as u32);
    let said = format!(
        "{}{} {}x{}   {hour:02}:{minute:02} {}   {:.0} deg\n\
         WASD go, Space Ctrl up down, Shift fast, drag turn, scroll zoom\n\
         [ ] hour, \\ weather, Tab slot, Enter keep, Z leave\n{}",
        framing
            .of
            .as_ref()
            .map_or(String::new(), |(name, _)| format!("{name} again   ")),
        slot.name,
        slot.width,
        slot.height,
        held.0.map_or("", |at| NAMED[at].0),
        framing.fov,
        framing.said,
    );
    for mut words in &mut words {
        if words.0 != said {
            words.0.clone_from(&said);
        }
    }
}

fn wind_to(replay: Res<Replay>, mut day: ResMut<Day>, mut held: ResMut<Held>) {
    let tried = crate::base::dev::set("RENTEARTH_SHOT");
    let kept = crate::world::kept::loaded();
    let moment = replay.take.moment.unwrap_or_default();
    if !(tried && kept.hour.is_some()) {
        day.hour = moment.hour as f32;
    }
    if let Some(moon) = moment.moon.filter(|_| !(tried && kept.moon.is_some())) {
        day.month = moon as f32;
    }
    if !(tried && kept.weather != 0) {
        held.0 = crate::world::clouds::named(&media::word(moment.weather()));
    }
    day.running = false;
}

type Posable = (Or<(With<Player>, With<Ally>)>, Without<Ship>);

type Standing = (
    Entity,
    &'static mut Transform,
    &'static mut Figure,
    &'static mut Visibility,
    Option<&'static Body>,
    Has<Player>,
);

/// What a cast is set down among.
#[derive(SystemParam)]
struct Ground<'w> {
    orbit: Res<'w, Orbit>,
    frames: MessageWriter<'w, crate::actors::camera::Frame>,
    globe: Res<'w, Globe>,
    space: ResMut<'w, Space>,
}

/// The cast is set down, once the city is there to stand on.
fn stand(
    mut commands: Commands,
    time: Res<Time>,
    arrival: Option<Res<crate::places::city::Arrival>>,
    mut replay: ResMut<Replay>,
    mut ground: Ground,
    mut figures: Query<Standing, Posable>,
    mut ships: Query<(Entity, &mut Transform, &mut Ship), Without<Figure>>,
) {
    if replay.since.is_some() || arrival.is_some_and(|arrival| !arrival.here()) {
        return;
    }
    if !figures.iter().any(|(.., player)| player) {
        return;
    }
    for (entity, mut at, mut figure, .., player) in &mut figures {
        let who = match player {
            true => "player",
            false => "ally",
        };
        let Some((stand, stood)) = replay.who(who).and_then(|s| Some((s, s.at.as_ref()?))) else {
            continue;
        };
        at.translation = media::at(stood);
        // Stood at its ease, whatever it was in the middle of.
        *figure = Figure {
            yaw: (stand.yaw as f32).to_radians(),
            on: Some(at.translation.y),
            relaxed: figure.relaxed,
            rounds: figure.rounds,
            grenades: figure.grenades,
            ..Figure::default()
        };
        if let Some(outfit) = &stand.outfit {
            commands.entity(entity).insert(Wears::parse(outfit));
        }
    }
    // The one flown first: it is the ship there is, where there is but one.
    let mut stands: Vec<Stand> = (replay.shot.cast.iter())
        .filter(|s| s.who == "ship")
        .cloned()
        .collect();
    stands.sort_by_key(|s| s.velocity.is_none());
    for ((ship, mut at, mut flying), stand) in ships.iter_mut().zip(stands) {
        let Some(over) = stand.at.as_ref().map(media::at) else {
            continue;
        };
        let turned = |degrees: Option<f64>| (degrees.unwrap_or_default() as f32).to_radians();
        flying.heading = (stand.yaw as f32).to_radians();
        at.translation = over;
        at.rotation = Quat::from_euler(
            EulerRot::YXZ,
            flying.heading,
            turned(stand.pitch),
            turned(stand.roll),
        );
        let Some(velocity) = &stand.velocity else {
            continue;
        };
        flying.velocity = media::way_of(velocity);
        at.translation = ground.space.enter(&ground.globe, over);
        replay.lift = over - at.translation;
        commands.entity(ship).insert(Stilled);
        for (pilot, .., mut seen, body, player) in &mut figures {
            if let (true, Some(body)) = (player, body) {
                *seen = Visibility::Hidden;
                embark(
                    &mut commands,
                    &mut ground.frames,
                    &ground.orbit,
                    pilot,
                    body,
                    ship,
                    &flying,
                );
            }
        }
    }
    replay.since = Some(time.elapsed_secs());
}

/// Beasts are stood in their places as they come: each skin in one of its own,
/// while there are any.
fn pose(
    mut commands: Commands,
    mut replay: ResMut<Replay>,
    beasts: Query<(Entity, &Beast), Without<Posed>>,
) {
    if replay.since.is_none() || replay.beasts.is_empty() {
        return;
    }
    let mut free: Vec<(Entity, u8)> = beasts.iter().map(|(e, b)| (e, b.skin())).collect();
    free.sort();
    for own in [true, false] {
        free.retain(|(entity, worn)| {
            let worn = skin(*worn);
            let place = (replay.beasts.iter())
                .position(|s| !own || s.outfit.as_deref() == Some(worn.as_str()));
            let Some(stand) = place.map(|at| replay.beasts.remove(at)) else {
                return true;
            };
            let at = stand.at.as_ref().map(media::at).unwrap_or_default();
            commands
                .entity(*entity)
                .insert(Posed(at, (stand.yaw as f32).to_radians()));
            false
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::tools::media::tests::{dir, media as made, take};
    use kbve_proto::kbve::media::v1::Weather;

    #[test]
    fn the_framing_eye_moves_with_the_world() {
        use crate::world::anchor::Carried;
        let mut framing = Framing {
            at: Vec3::new(4_200.0, 30.0, 0.0),
            ..default()
        };
        let from = crate::world::planet::Globe::starter();
        let to = crate::world::anchor::next(&from, framing.at).unwrap();
        framing.carry(&crate::world::anchor::Rebased { from, to });
        // Not left where it was, to move the world again the next frame.
        assert!(crate::world::anchor::next(&to, framing.at).is_none());
    }

    #[test]
    fn a_view_is_named_for_its_place_and_never_twice() {
        assert_eq!(named(Some("cirrus-grand-deck"), &[]), "cirrus-grand-deck-1");
        assert_eq!(named(None, &["open-1".into()]), "open-2");
        assert_eq!(numbered("day-fair", false, &[]), "day-fair");
        assert_eq!(
            numbered("day-fair", false, &["day-fair".into()]),
            "day-fair-2"
        );
    }

    #[test]
    fn enter_keeps_a_new_one_then_takes_of_it_until_the_eye_moves() {
        let dir = dir("enter");
        let shot = made("x").screenshot.unwrap();
        let shot = Screenshot {
            takes: Vec::new(),
            ..shot
        };
        let mut framing = Framing::default();
        let place = Some(("deck", "The Deck"));
        let day = take("day-fair", 10.0, Weather::Fair);
        let night = take("night-rain", 23.0, Weather::Rain);
        let first = kept(&dir, &framing, place, shot.clone(), day.clone()).unwrap();
        assert_eq!(first, ("deck-1".into(), "day-fair".into()));
        framing.kept = Some(("deck-1".into(), shot.camera.unwrap()));
        for (take, called) in [(&night, "night-rain"), (&night, "night-rain-2")] {
            let another = kept(&dir, &framing, place, shot.clone(), take.clone()).unwrap();
            assert_eq!(another, ("deck-1".into(), called.into()));
        }
        let mut moved = shot.clone();
        moved.camera.as_mut().unwrap().yaw += 1.0;
        let next = kept(&dir, &framing, place, moved.clone(), day.clone()).unwrap();
        assert_eq!(next.0, "deck-2");
        // Framed again: the same moment is the take's own, another is another take.
        framing.of = Some(("deck-1".into(), day.clone()));
        let again = kept(&dir, &framing, place, moved.clone(), day).unwrap();
        assert_eq!(again, first);
        let read = media::read(&dir, "deck-1").unwrap().screenshot.unwrap();
        assert_eq!((read.camera, read.takes.len()), (moved.camera, 3));
        let storm = take("night-storm", 23.0, Weather::Storm);
        let other = kept(&dir, &framing, place, moved, storm).unwrap();
        assert_eq!(other, ("deck-1".into(), "night-storm".into()));
    }

    #[test]
    fn the_games_weathers_are_the_protos() {
        for (name, _) in NAMED {
            assert_eq!(media::word(media::weather(name).unwrap()), name);
        }
    }

    #[test]
    fn a_still_sees_what_its_frame_in_the_window_saw() {
        // Sixteen by ten, the MacBook's: a wide slot's frame is the window's
        // whole width and less than its height.
        let window = Vec2::new(1600.0, 1000.0);
        let frame = fit(window, 16.0 / 9.0);
        assert_eq!(frame, Vec2::new(1600.0, 900.0));
        let fov = seen(30.0, frame.y / window.y);
        let across = |fov: f32, aspect: f32| (fov.to_radians() / 2.0).tan() * aspect;
        assert!((across(fov, 16.0 / 9.0) - across(30.0, 1.6)).abs() < 1e-5);
        assert_eq!(fit(window, 4.0 / 3.0).y, 1000.0);
        assert!((seen(30.0, 1.0) - 30.0).abs() < 1e-4);
    }

    #[test]
    fn a_key_held_flies_the_eye_and_never_reaches_the_game_until_let_go() {
        use bevy::input::keyboard::{Key, NativeKey};
        let mut app = App::new();
        app.add_message::<KeyboardInput>()
            .add_message::<MouseButtonInput>()
            .add_message::<KeyboardFocusLost>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<Framing>()
            .init_resource::<Down>()
            .add_systems(Update, listen);
        app.world_mut().resource_mut::<Framing>().open = true;
        let event = |state| KeyboardInput {
            key_code: KeyCode::KeyW,
            logical_key: Key::Unidentified(NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        };
        let way = |app: &App| app.world().resource::<Framing>().asked.way.z;
        app.world_mut().write_message(event(ButtonState::Pressed));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        app.update();
        assert_eq!(way(&app), -1.0);
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!keys.pressed(KeyCode::KeyW) && !keys.just_pressed(KeyCode::KeyW));
        app.update();
        assert_eq!(way(&app), -1.0);
        app.world_mut().write_message(event(ButtonState::Released));
        app.update();
        assert_eq!(way(&app), 0.0);
    }

    #[test]
    fn the_interface_is_put_away_for_a_picture_and_is_back_as_it_was() {
        let mut app = App::new();
        app.init_resource::<Framing>().add_systems(Update, strip);
        let mut root = |seen| {
            let world = app.world_mut();
            let eye = world.spawn_empty().id();
            world.spawn((UiTargetCamera(eye), seen)).id()
        };
        let roots = [Visibility::Inherited, Visibility::Hidden].map(|was| (root(was), was));
        let seen = |app: &App, root| *app.world().get::<Visibility>(root).unwrap();
        app.world_mut().resource_mut::<Framing>().open = true;
        app.update();
        app.update();
        for (root, _) in roots {
            assert_eq!(seen(&app, root), Visibility::Hidden);
        }
        app.world_mut().resource_mut::<Framing>().open = false;
        app.update();
        for (root, was) in roots {
            assert_eq!(seen(&app, root), was);
        }
    }

    #[test]
    fn the_slots_the_site_has_are_read() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../captures"));
        let slots = slots(dir);
        assert!(slots.iter().any(|slot| slot.name == "hero"));
    }
}
