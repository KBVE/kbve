//! The isometric view, drawn by a 3D camera looking down at a 2:1 diamond;
//! the 2D camera draws only the interface. This module alone turns world
//! pixels, y north, into a scene where a tile is one unit, north is -z and a
//! level is [`LEVEL_RISE`] tiles high.

mod canopy;
pub(crate) mod cards;
mod curtain;
pub mod globals;
pub(crate) mod ground;
pub mod outline;
pub mod packed;
mod shadow;
mod shown;
pub use shown::{FOG_CELL, Fog, fog_image};
pub mod smoke;
mod sprite;
pub(crate) mod table;
mod tufts;
pub mod weather;

pub use cards::{
    Aloft, Broad, Indexed, Lies, Nearer, Overhangs, Perched, Rides, SeenThrough, Turns,
};
pub(crate) use ground::{Building as GroundBuilding, Laid as GroundLaid};
pub use shown::Overhead;
pub(crate) use shown::SkyView;
pub use sprite::Sprite;

use bevy::camera::visibility::{RenderLayers, VisibilitySystems};
use bevy::camera::{RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::image::ImageSampler;
use bevy::light::cluster::ClusterConfig;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureFormat};
use rareicon_world::Descent;
use rareicon_world::height::LEVEL_RISE;
use rareicon_world::structures::Storey;
use std::sync::RwLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::actor::camera::{CameraAnchor, MainCamera, PixelZoom};
use crate::actor::player::{Player, Velocity};
use crate::world::chunk::TILE_SIZE;
use rareicon_world::transport::vehicle::Run;

pub(crate) const PITCH: f32 = 30.0;
pub(crate) const YAW: f32 = 45.0;

/// Screen pixels per tile along the ground's screen-horizontal axis: a tile is
/// a 32 x 16 diamond, the area of the 16 x 16 square it was.
pub const K: f32 = 32.0 / std::f32::consts::SQRT_2;

/// The layer only the canvas's own camera draws.
const SHOWN: usize = 1;
/// The layer the 2D camera is moved to, which nothing is on: it keeps drawing
/// the interface and stops drawing the world over the top of this one.
const NOTHING: usize = 31;

pub struct IsoPlugin;

impl Plugin for IsoPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            globals::GlobalsPlugin,
            table::TablePlugin,
            ground::GroundPlugin,
            cards::CardsPlugin,
            canopy::CanopyPlugin,
            tufts::TuftsPlugin,
            shadow::ShadowPlugin,
            outline::OutlinePlugin,
            shown::ShownPlugin,
            weather::WeatherPlugin,
            smoke::SmokePlugin,
            packed::PackedPlugin,
        ))
        .init_resource::<Headings>()
        .add_systems(
            Update,
            keep_now
                .after(crate::world::clock::tick)
                .before(crate::GameSet::Input),
        )
        .configure_sets(
            PostUpdate,
            Placing
                .after(TransformSystems::Propagate)
                .after(VisibilitySystems::VisibilityPropagate)
                .before(VisibilitySystems::CheckVisibility)
                // What is placed is placed on the ground, laid over the drainage.
                .run_if(crate::world::ground_ready),
        )
        .add_systems(
            PostUpdate,
            catch_up
                .after(Placing)
                .before(VisibilitySystems::CheckVisibility),
        )
        .add_systems(Startup, spawn_canvas)
        .add_systems(
            Update,
            head.after(crate::GameSet::Movement)
                .before(crate::GameSet::Camera),
        )
        .add_systems(
            Update,
            (
                quiet_the_flat_camera,
                fit_canvas,
                // Where the camera stands is the ground's height there.
                follow.run_if(crate::world::ground_ready),
            )
                .chain()
                .after(crate::GameSet::Camera),
        )
        .add_systems(Update, light.in_set(crate::GameSet::Present));
    }

    /// Nothing drawn is lit, yet bevy clusters on the GPU for every 3D view:
    /// 0.7 ms a frame. On the CPU, one empty cluster costs nothing. Here
    /// rather than at `Startup`, which can run before the renderer's settings
    /// exist.
    fn finish(&self, app: &mut App) {
        if let Some(mut settings) = app
            .world_mut()
            .get_resource_mut::<bevy::light::cluster::GlobalClusterSettings>()
        {
            settings.gpu_clustering = None;
        }
    }
}

/// What stands the game's sprites and figures up in the scene: after their
/// places for the frame are known, which is after propagation.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Placing;

/// What [`Placing`] moved, moved this frame: propagation has already run, and
/// left to the next one a walker is drawn a frame behind the camera following
/// them, which at an uneven frame rate wobbles them a texel against the ground.
fn catch_up(
    mut placed: Query<
        (&Transform, &mut GlobalTransform),
        (Changed<Transform>, With<Mesh3d>, Without<ChildOf>),
    >,
) {
    for (transform, mut global) in &mut placed {
        *global = GlobalTransform::from(*transform);
    }
}

pub fn view() -> Quat {
    Quat::from_rotation_y(YAW.to_radians()) * Quat::from_rotation_x(-PITCH.to_radians())
}

/// Turned to face along the ground the way the camera does.
pub fn along_the_ground() -> Quat {
    Quat::from_rotation_y(YAW.to_radians())
}

/// A ground length reads this much shorter down the screen than across it.
pub fn squash() -> f32 {
    PITCH.to_radians().sin()
}

/// The canvas alpha the kit writes where it draws the inside of a building
/// cut open, so no cloud's shadow falls on it. Everything else is opaque.
const SHELTERED: f32 = 0.5;

/// The canvas alpha the kit writes everywhere else, less [`STANDING_SHADE`]
/// times how far the craft's shadow falls on it there. Well under one: a
/// figure's shadow blended over a street lifts it toward one, and from 0.95
/// that crossed into the lawn's shades and laid a second shadow in the first.
const STANDING: f32 = 0.75;
const STANDING_SHADE: f32 = 0.1;

/// world pixels, and the camera's own axes.
pub(crate) fn shader_constants() -> String {
    let v = |name: &str, at: Vec3| {
        format!(
            "const {name} = vec3<f32>({:?}, {:?}, {:?});\n",
            at.x, at.y, at.z
        )
    };
    format!(
        "const ISO_K: f32 = {:?};\nconst ISO_SQUASH: f32 = {:?};\nconst ISO_TILE: f32 = {:?};\nconst ISO_SHELTERED: f32 = {:?};\nconst ISO_STANDING: f32 = {:?};\nconst ISO_STANDING_SHADE: f32 = {:?};\nconst ISO_SUNK: f32 = {:?};\n{}{}{}{}",
        K,
        squash(),
        TILE_SIZE as f32,
        SHELTERED,
        STANDING,
        STANDING_SHADE,
        sunk_by(1.0),
        v("ACROSS", view() * Vec3::X),
        v("UPWARD", view() * Vec3::Y),
        v("TOWARD", along_the_ground() * Vec3::Z),
        v("BACK", view() * Vec3::Z),
    )
}

/// A shader of `source`, its imports hoisted over the constants put in front
/// of it: WESL takes no import after a declaration.
pub(crate) fn wesl(source: impl AsRef<str>, path: &str) -> Shader {
    let (mut imports, mut rest) = (String::new(), String::new());
    let mut lines = source.as_ref().lines();
    while let Some(line) = lines.next() {
        let import =
            line.starts_with("import ") || line.starts_with("@if(") && line.contains(") import ");
        if !import {
            rest.push_str(line);
            rest.push('\n');
            continue;
        }
        let mut last = line;
        imports.push_str(line);
        imports.push('\n');
        while !last.trim_end().ends_with(';') {
            let Some(next) = lines.next() else { break };
            imports.push_str(next);
            imports.push('\n');
            last = next;
        }
    }
    Shader::from_wesl(imports + &rest, path.to_owned())
}

/// North goes up and right, east down and right, and down the screen the
/// ground is foreshortened.
pub fn on_screen(direction: Vec2) -> Vec2 {
    Vec2::new(
        direction.x + direction.y,
        (direction.y - direction.x) * squash(),
    ) / std::f32::consts::SQRT_2
}

/// A world point in tiles, raised by `h` tiles.
pub fn scene(tiles: Vec2, h: f32) -> Vec3 {
    Vec3::new(tiles.x, h, -tiles.y)
}

/// Where a world position stands, ground and all, on whatever is built there:
/// for a spot, or a body with no [`Storey`] of its own.
pub fn standing(world: Vec2) -> Vec3 {
    match sites_known(world) {
        true => standing_on_here(world, rareicon_world::structures::storey_at(world)),
        false => on_the_level(world),
    }
}

/// Where a body on `storey` at a world position stands.
pub fn standing_on(world: Vec2, storey: Storey) -> Vec3 {
    match sites_known(world) {
        true => standing_on_here(world, storey),
        false => on_the_level(world),
    }
}

/// Whether what is built round `world` can be asked after without the frame
/// working it out: the sites round it, and every house raised on a worker.
fn sites_known(world: Vec2) -> bool {
    rareicon_world::structures::houses_raised() && rareicon_world::generated::sites_known(world, 0)
}

/// Where a world position stands on its tile's level alone, for the frame or
/// two before the sites round it are known: the ground's corners ask after
/// decks, and decks the places round them, which a frame never works out.
fn on_the_level(world: Vec2) -> Vec3 {
    let tiles = world / TILE_SIZE as f32;
    let level = rareicon_world::height(tiles.floor().as_ivec2());
    scene(tiles, level as f32 * LEVEL_RISE as f32)
}

/// Where a world position stands on the bare ground, decks and stairs and
/// all, but on nothing built.
pub fn on_the_ground(world: Vec2) -> Vec3 {
    let tiles = world / TILE_SIZE as f32;
    scene(tiles, ground_at(tiles))
}

fn standing_on_here(world: Vec2, storey: Storey) -> Vec3 {
    let storey = rareicon_world::structures::drawn_on(world, storey, now());
    let tiles = world / TILE_SIZE as f32;
    let built = rareicon_world::structures::elevation(world, storey, now());
    let ground = match storey == Storey::ABOARD {
        true => rareicon_world::structures::floor(world, now()).unwrap_or_else(|| {
            ground_at(rareicon_world::structures::footing(world, now()) / TILE_SIZE as f32)
        }),
        false => ground_at(tiles),
    };
    let deck = match storey == Storey::GROUND && rareicon_world::bridge::on_deck(world) {
        true => DECK_OVER_WATER,
        false => 0.0,
    };
    scene(tiles, ground + built + deck)
}

/// [`standing_on`] the storey of the body `at` belongs to, or [`standing`]
/// for what belongs to none: a sprite's own storey, else its nearest parent's.
pub fn standing_of(
    world: Vec2,
    mut at: Entity,
    parents: &Query<&ChildOf>,
    storeys: &Query<&Storey>,
) -> Vec3 {
    loop {
        if let Ok(storey) = storeys.get(at) {
            return standing_on(world, *storey);
        }
        match parents.get(at) {
            Ok(parent) => at = parent.parent(),
            Err(_) => return standing(world),
        }
    }
}

/// The world's clock as of this frame, for how high a lift's car is: every
/// question [`standing`] is asked is answered off it, and it is asked from
/// everywhere, so it cannot take the resource.
static NOW: AtomicU64 = AtomicU64::new(0);

pub(crate) fn now() -> rareicon_world::WorldTime {
    rareicon_world::WorldTime {
        elapsed: f64::from_bits(NOW.load(Ordering::Relaxed)),
    }
}

fn keep_now(clock: Res<crate::world::clock::Clock>) {
    NOW.store(clock.0.elapsed.to_bits(), Ordering::Relaxed);
}

/// Moved along the view, which nothing sees, onto a whole art pixel: a sprite
/// between two samples drops or doubles rows of its pixels as it moves.
pub fn on_the_grid(at: Vec3) -> Vec3 {
    let (right, up, back) = (view() * Vec3::X, view() * Vec3::Y, view() * Vec3::Z);
    let k = K * fine();
    let snap = |v: f32| (v * k).round() / k;
    right * snap(at.dot(right)) + up * snap(at.dot(up)) + back * at.dot(back)
}

/// [`on_the_grid`] for a walker, stepped at its [`Walk::pace`]. Snapped each
/// way on its own a diagonal zigzags, so it is kept to one of the grid's
/// lines along its way, a quarter pixel off so every other step across is one
/// down.
pub fn on_the_grid_heading(at: Vec3, walk: Option<Walk>) -> Vec3 {
    walked(at, walk, K * fine())
}

fn walked(at: Vec3, walk: Option<Walk>, k: f32) -> Vec3 {
    let (right, up, back) = (view() * Vec3::X, view() * Vec3::Y, view() * Vec3::Z);
    let snap = |v: f32| (v * k).round() / k;
    let Some(walk) = walk else {
        return right * snap(at.dot(right)) + up * snap(at.dot(up)) + back * at.dot(back);
    };
    // Stepped once, where the walker stands, and everything of it keeps its
    // offset from there: snapped apart, its parts cross a step on different
    // frames.
    let from = walk.from;
    let rest = at - from;
    let offset = right * snap(rest.dot(right)) + up * snap(rest.dot(up));
    let step = |v: f32, pace: f32| (v / pace).round() * pace;
    let (across, down) = (from.dot(right) * k, from.dot(up) * k);
    let diagonal = Some(walk.heading)
        .filter(|h| h.x != 0.0)
        .map(|h| h.y / h.x)
        .filter(|slope| (slope.abs() - squash()).abs() < 0.05);
    let (x, y) = match diagonal {
        Some(slope) => {
            let x = step(across, walk.pace.x);
            let line = (down - slope * across - 0.25).round() + 0.25;
            (x, (x * slope + line).round())
        }
        None => (step(across, walk.pace.x), step(down, walk.pace.y)),
    };
    (right * x + up * y) / k + offset + back * at.dot(back)
}

/// How a walker goes on the screen: which way, and how many canvas texels its
/// drawn place steps at a time on each axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Walk {
    pub heading: Vec2,
    pub pace: Vec2,
    /// Where the walker itself stands, in the scene: the one place it is
    /// stepped from.
    pub from: Vec3,
}

impl Default for Walk {
    fn default() -> Self {
        Self {
            heading: Vec2::ZERO,
            pace: Vec2::ONE,
            from: Vec3::ZERO,
        }
    }
}

/// Texels a frame from which a walker steps every frame: a step of two or
/// three against one of three is too small a difference to read as uneven.
const EVEN_ENOUGH: f32 = 2.0;
/// The largest step a slow walker is held to, in texels, and the longest it
/// waits between two, in seconds rather than frames so a fast display is not
/// held to fewer of its own: past either, it reads as stopping and starting
/// rather than as walking.
const MOST_PACE: u32 = 6;
const LONGEST_WAIT: f32 = 0.1;
/// A step whose wait comes out a frame off this often or less is even enough.
const EVEN_WAITS: f32 = 0.15;

/// The step, in texels, that lands a walker covering `per_frame` texels a
/// frame on the same number of frames every time: at one and a half it would
/// step one, two, one, two, and the view lurch. `was` is kept while it still
/// divides evenly, so a wavering speed does not flip it.
fn pace(per_frame: f32, frame: f32, was: f32) -> f32 {
    let speed = per_frame.abs();
    let longest = LONGEST_WAIT / frame.max(1e-4);
    if speed < 0.05 {
        return was;
    }
    if speed >= EVEN_ENOUGH {
        return 1.0;
    }
    // How far the frames between two steps fall from a whole number: as often
    // as that, the wait comes out a frame shorter or longer than the rest.
    let off = |step: f32| {
        let frames = step / speed;
        (frames - frames.round()).abs()
    };
    if was >= speed && was / speed <= longest && off(was) <= EVEN_WAITS {
        return was;
    }
    // One texel is always a candidate: just past a texel a frame, it moves
    // every frame and now and then by two, which is as even as it gets.
    let steps = (1..=MOST_PACE)
        .map(|s| s as f32)
        .filter(|&s| s == 1.0 || (s >= speed * 0.95 && s / speed <= longest));
    steps
        .clone()
        .find(|&s| off(s) <= EVEN_WAITS)
        .or_else(|| steps.min_by(|a, b| off(*a).total_cmp(&off(*b))))
        .unwrap_or(1.0)
}

/// How each walker last went on the screen, and where it was then.
#[derive(Resource, Default)]
pub struct Headings(HashMap<Entity, (Walk, Vec2)>);

impl Headings {
    pub fn of(&self, walker: Entity) -> Option<Walk> {
        self.0.get(&walker).map(|(walk, _)| *walk)
    }

    /// For what stands where a walker does but is not one of its own.
    pub fn near(&self, world: Vec2) -> Option<Walk> {
        self.0
            .values()
            .find(|(_, at)| at.distance(world) < 1.0)
            .map(|(walk, _)| *walk)
    }
}

/// The last way a walker went, and its pace, are kept once they stop, or they
/// would step a pixel aside as they came to rest.
fn head(
    time: Res<Time>,
    mut frame: Local<f32>,
    mut headings: ResMut<Headings>,
    walkers: Query<(Entity, &Velocity, &Transform, Option<&Storey>)>,
    vehicles: Query<(Entity, &Run)>,
) {
    // Smoothed, so one long frame does not change every walker's step.
    let dt = time.delta_secs();
    if dt > 0.0 {
        *frame = if *frame > 0.0 {
            *frame + (dt - *frame) * 0.1
        } else {
            dt
        };
    }
    let (right, up) = (view() * Vec3::X, view() * Vec3::Y);
    let k = K * fine();
    let frame = *frame;
    let step = |walk: &mut Walk, going: Vec2| {
        if going.length_squared() > 1e-4 {
            walk.heading = on_screen(going);
            let moving = scene(going / TILE_SIZE as f32, 0.0) * k * frame;
            walk.pace = Vec2::new(
                pace(moving.dot(right), frame, walk.pace.x),
                pace(moving.dot(up), frame, walk.pace.y),
            );
        }
    };
    headings
        .0
        .retain(|walker, _| walkers.contains(*walker) || vehicles.contains(*walker));
    let now = now();
    let mut flying = HashMap::new();
    for (vehicle, run) in &vehicles {
        // Its pose for the hour `steer` places it at later this frame.
        let pose = run.pose(now);
        let entry = headings.0.entry(vehicle).or_default();
        let going = match dt > 0.0 {
            true => (pose.at - entry.1) / dt,
            false => Vec2::ZERO,
        };
        step(&mut entry.0, going);
        entry.0.from = scene(pose.at / TILE_SIZE as f32, pose.floor);
        entry.1 = pose.at;
        let Run::Airship(ship) = *run;
        if pose.tied.is_none() {
            flying.insert(ship, entry.0);
        }
    }
    for (walker, velocity, at, storey) in &walkers {
        let entry = headings.0.entry(walker).or_default();
        let here = at.translation.truncate();
        let aboard = storey == Some(&Storey::ABOARD);
        // Aboard, a body goes where the ship carries it as well as where it
        // walks: stepped by its walking pace alone it lagged the ship a few
        // texels and caught up, over and over.
        let going = match aboard && dt > 0.0 {
            true => (here - entry.1) / dt,
            false => goes(velocity.0, here - entry.1),
        };
        step(&mut entry.0, going);
        entry.0.from = storey.map_or_else(|| standing(here), |storey| standing_on(here, *storey));
        entry.1 = here;
        // Aboard a ship in flight it is stepped from the ship's own place, as
        // the hull and everyone else on its deck are: each stepped at its own
        // pace, the deck wobbled a few texels against the view and the
        // bodies on it.
        if let Some(walk) = aboard
            .then(|| rareicon_world::transport::airship::aboard(here, now))
            .flatten()
            .and_then(|ship| flying.get(&ship))
        {
            entry.0 = *walk;
        }
    }
}

/// Which way, and how fast, a walker on the ground is going: the way it
/// moved, at as much of the pace it asked for as lies that way, so it slides
/// along a wall. A frame it did not move says nothing.
fn goes(asked: Vec2, moved: Vec2) -> Vec2 {
    if moved.length_squared() < 1e-8 {
        return Vec2::ZERO;
    }
    let way = moved.normalize();
    way * asked.dot(way).max(0.0)
}

/// What stands on a ground of its own rather than on what is under it, in
/// tiles: a ship, on the floor its timetable reckons its height from.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Floored(pub f32);

/// Where `at`, at `world`, stands if it or a parent is [`Floored`].
pub fn floored_of(
    world: Vec2,
    mut at: Entity,
    parents: &Query<&ChildOf>,
    floors: &Query<&Floored>,
) -> Option<Vec3> {
    loop {
        if let Ok(floor) = floors.get(at) {
            return Some(scene(world / TILE_SIZE as f32, floor.0));
        }
        at = parents.get(at).ok()?.parent();
    }
}

/// Canvas texels to an art pixel: the scene is drawn at the screen's own
/// resolution, so a walk moves a screen pixel at a time rather than a whole art
/// pixel, which at a walking pace lands on some frames and not others.
static FINE: AtomicU32 = AtomicU32::new(1);

pub fn fine() -> f32 {
    FINE.load(Ordering::Relaxed) as f32
}

/// What the window shows of the scene: where the camera is, a pixel of art in
/// logical pixels, and the window's middle. Kept where the 2D camera's
/// callers can reach it without asking for this one.
#[derive(Clone, Copy)]
struct Eye {
    at: Vec3,
    art: f32,
    middle: Vec2,
}

static EYE: RwLock<Option<Eye>> = RwLock::new(None);

fn eye() -> Option<Eye> {
    #[cfg(test)]
    if let Some(eye) = EYE_HERE.get() {
        return Some(eye);
    }
    *EYE.read().ok()?
}

// One thread's, so a test standing a view leaves the tests beside it with none.
#[cfg(test)]
thread_local! {
    static EYE_HERE: std::cell::Cell<Option<Eye>> = const { std::cell::Cell::new(None) };
}

/// A view on this thread alone: the camera at `at`, `art` window pixels to a
/// pixel of art, the window's middle at `middle`.
#[cfg(test)]
pub fn look_here(view: Option<(Vec3, f32, Vec2)>) {
    EYE_HERE.set(view.map(|(at, art, middle)| Eye { at, art, middle }));
}

pub fn to_window(world: Vec2, up: f32) -> Option<Vec2> {
    scene_to_window(standing(world), up)
}

/// [`to_window`] of what already stands at `scene`, its ground asked for once
/// by a caller wanting both.
pub fn scene_to_window(scene: Vec3, up: f32) -> Option<Vec2> {
    let eye = eye()?;
    let (right, upward) = (view() * Vec3::X, view() * Vec3::Y);
    let from = scene - eye.at;
    let art = Vec2::new(from.dot(right), from.dot(upward)) * K + Vec2::Y * up;
    Some(eye.middle + Vec2::new(art.x, -art.y) * eye.art)
}

/// Where the view stands on the world in art pixels, rightward and upward,
/// and window pixels to an art pixel: what is drawn over the picture and
/// should stay put as the view pans is laid from it.
pub fn view_on_the_world() -> Option<(Vec2, f32)> {
    let eye = eye()?;
    let (right, upward) = (view() * Vec3::X, view() * Vec3::Y);
    let art = Vec2::new(eye.at.dot(right), eye.at.dot(upward)) * K;
    Some((art, eye.art))
}

/// Window pixels to an art pixel, as the view stands.
pub fn art_pixel() -> Option<f32> {
    Some(eye()?.art)
}

/// [`to_window`] on the art pixels a sprite at `world` is drawn on, so what
/// is placed over a body moves with it a whole pixel at a time.
pub fn to_window_on_grid(world: Vec2, up: f32) -> Option<Vec2> {
    let eye = eye()?;
    let (right, upward) = (view() * Vec3::X, view() * Vec3::Y);
    let from = standing(world) - eye.at;
    let art = (Vec2::new(from.dot(right), from.dot(upward)) * K + Vec2::Y * up).round();
    Some(eye.middle + Vec2::new(art.x, -art.y) * eye.art)
}

/// Down the view onto the ground, which a few steps settle on wherever it
/// slopes.
pub fn from_window(at: Vec2) -> Option<Vec2> {
    let eye = eye()?;
    let (right, upward, back) = (view() * Vec3::X, view() * Vec3::Y, view() * Vec3::Z);
    let art = (at - eye.middle) / eye.art;
    let on_the_view = eye.at + (right * art.x - upward * art.y) / K;
    let mut height = 0.0;
    let mut ground = on_the_view;
    for _ in 0..4 {
        ground = on_the_view + back * ((height - on_the_view.y) / back.y);
        height = ground_at(Vec2::new(ground.x, -ground.z));
    }
    Some(Vec2::new(ground.x, -ground.z) * TILE_SIZE as f32)
}

/// A tile corner's height in tiles, `cx`/`cy` 0 or 1 for west/east and
/// south/north. A flight slopes from the level above its top row to the level
/// below its bottom one.
pub fn corner(t: IVec2, cx: i32, cy: i32) -> f32 {
    laid(t).corners[(cy * 2 + cx) as usize]
}

/// The tile's diagonal cut, if it is a plateau's outer corner: its corners
/// are the high half's, and the low half is at the cut's own level.
pub fn cut_at(t: IVec2) -> Option<rareicon_world::chamfer::Cut> {
    laid(t).cut
}

/// Tiles kept per thread before starting again: a screenful many times over.
const CORNERS_KEPT: usize = 16_384;

thread_local! {
    // A corner under water reads the pond round it to know how deep it is,
    // eighty-one tiles of noise, and every card, reflection and shadow asks
    // under its feet every frame.
    static CORNERS: std::cell::RefCell<rareicon_world::memo::TileMap<IVec2, Laid>> =
        std::cell::RefCell::new(rareicon_world::memo::TileMap::default());
}

/// Every thread's corners: the ground's workers and the frame ask after the
/// same tiles.
static CORNERS_SHARED: rareicon_world::memo::Shared<IVec2, Laid> =
    rareicon_world::memo::Shared::new(CORNERS_KEPT * 4);

#[derive(Clone, Copy)]
struct Laid {
    corners: [f32; 4],
    cut: Option<rareicon_world::chamfer::Cut>,
}

/// Tiles round a body's tile whose ground [`warm_ground`] works out: past
/// the view's edge at the widest zoom, and the carts and bodies in it.
pub(crate) const WARMED: i32 = 48;

/// The ground of every tile within [`WARMED`] of `at`, in world units,
/// worked out and kept for every thread: on a worker, from the spawn and a
/// region ahead, so a frame finds it rather than work out each corner's
/// roads and stairs itself, which held the first frame in play.
pub(crate) fn warm_ground(at: Vec2) {
    let middle = rareicon_world::world_to_tile(at);
    for y in -WARMED..=WARMED {
        for x in -WARMED..=WARMED {
            laid(middle + IVec2::new(x, y));
        }
    }
}

fn laid(t: IVec2) -> Laid {
    CORNERS_SHARED.recall(&CORNERS, CORNERS_KEPT, t, || Laid {
        corners: [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(cx, cy)| worked_corner(t, cx, cy)),
        cut: rareicon_world::chamfer::cut(t),
    })
}

fn worked_corner(t: IVec2, cx: i32, cy: i32) -> f32 {
    let rise = LEVEL_RISE as f32;
    let Some(stair) = rareicon_world::flight_at(t) else {
        let level = rareicon_world::height(t);
        // A settlement's pit or ramp lowers the tile's own corners, so its
        // rim stands as the stone face the mesh raises between two heights.
        let dug = rareicon_world::settlement::dug_corner(t, IVec2::new(cx, cy));
        let floor = level as f32 * rise - dug;
        let corner = t + IVec2::new(cx, cy);
        return match level {
            0 if !of_a_deck(corner) => floor - sunk(corner.as_vec2() * TILE_SIZE as f32),
            _ => floor,
        };
    };
    let d = stair.descent.down();
    let row = stair.down as i32;
    let high = rareicon_world::height(t - d * (row + 1)) as f32;
    let low = rareicon_world::height(t + d * (2 - row)) as f32;
    let frac = match stair.descent {
        Descent::South => 1 - cy,
        Descent::North => cy,
        Descent::East => cx,
        Descent::West => 1 - cx,
    } as f32;
    (high + (low - high) * (row as f32 + frac) / 2.0) * rise
}

/// Whether a corner is any deck tile's, a bridge's or a pier's: its far edge
/// is off the deck to [`rareicon_world::bridge::on_deck`], and sunk, leans
/// the ground under it.
fn of_a_deck(corner: IVec2) -> bool {
    [(0, 0), (1, 0), (0, 1), (1, 1)].into_iter().any(|(x, y)| {
        let tile = corner - IVec2::new(x, y);
        rareicon_world::bridge::deck(tile).is_some() || rareicon_world::settlement::footway(tile)
    })
}

/// How far a deck is drawn over the ground it stands on, in tiles: what a
/// body on one stands on too, or the planks cover its feet.
pub(crate) const DECK_OVER_WATER: f32 = 0.06;

/// How far the pond bed lies under the surface at a world position: deep
/// enough that the surface crosses a figure standing there where the flat
/// view's waterline does. Read at the point rather than per tile, so the two
/// tiles either side of a corner agree and no wall stands at the shore.
fn sunk(world: Vec2) -> f32 {
    sunk_by(crate::world::wade::depth_at(world))
}

/// [`sunk`] for a depth already sounded, in a figure's pixels.
pub(crate) fn sunk_by(depth: f32) -> f32 {
    // A figure's pixel is 1/K up its card, which leans back by the pitch.
    depth * PITCH.to_radians().cos() / K
}

pub fn ground_at(tiles: Vec2) -> f32 {
    if let Some(floor) = crate::museum::floor() {
        return floor;
    }
    realm_ground_at(tiles)
}

/// [`ground_at`] in the realm even while the museum is up: what a chunk is
/// laid on, wherever it lies, the museum's stretch of cliff among them.
pub(crate) fn realm_ground_at(tiles: Vec2) -> f32 {
    let t = tiles.floor().as_ivec2();
    let f = tiles - tiles.floor();
    let laid = laid(t);
    if let Some(cut) = laid.cut.filter(|cut| cut.holds(f)) {
        return cut.to as f32 * LEVEL_RISE as f32;
    }
    let c = |x: i32, y: i32| laid.corners[(y * 2 + x) as usize];
    let south = c(0, 0) + (c(1, 0) - c(0, 0)) * f.x;
    let north = c(0, 1) + (c(1, 1) - c(0, 1)) * f.x;
    south + (north - south) * f.y
}

#[derive(Component)]
pub(crate) struct IsoCamera;

/// The world drawn one texel an art pixel, and the quad that shows it scaled
/// by a whole number so no pixel lands between two.
#[derive(Resource)]
pub(crate) struct Canvas {
    pub(crate) image: Handle<Image>,
    quad: Entity,
    shows: Handle<shown::ShownMaterial>,
}

fn target(width: u32, height: u32) -> Image {
    let mut image = Image::new_target_texture(width, height, TextureFormat::Bgra8UnormSrgb, None);
    image.sampler = ImageSampler::nearest();
    image
}

fn spawn_canvas(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<shown::ShownMaterial>>,
) {
    let image = images.add(target(64, 64));
    commands.spawn((
        Camera3d::default(),
        Camera {
            order: -2,
            clear_color: ClearColorConfig::Custom(Color::srgb_u8(28, 40, 34)),
            ..default()
        },
        RenderTarget::Image(image.clone().into()),
        Msaa::Off,
        Tonemapping::None,
        DebandDither::Disabled,
        // Nothing drawn is lit: clustering the lights was a pass a frame. Not
        // `None`, whose dummy texture bevy 0.19 made invalid and quit on.
        ClusterConfig::Single,
        Projection::from(OrthographicProjection {
            scaling_mode: ScalingMode::WindowSize,
            scale: 1.0 / K,
            near: -500.0,
            far: 500.0,
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_rotation(view()),
        IsoCamera,
    ));
    commands.spawn((
        Camera3d::default(),
        Camera {
            order: -1,
            ..default()
        },
        Msaa::Off,
        Tonemapping::None,
        DebandDither::Disabled,
        ClusterConfig::Single,
        Projection::from(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 1.0,
            },
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_xyz(0.0, 0.0, 10.0),
        RenderLayers::layer(SHOWN),
        shown::SkyView,
        // The interface's, as it is drawn anyway: an unmarked interface goes
        // to the highest camera, and went dark with the menu's.
        IsDefaultUiCamera,
        bevy::ui::picking_backend::UiPickingCamera,
    ));
    let shows = materials.add(shown::ShownMaterial {
        tint: LinearRgba::WHITE,
        eye: Vec4::new(0.0, 0.0, 0.0, 1.0),
        size: Vec4::new(64.0, 64.0, 0.0, 0.0),
        canvas: image.clone(),
        craft: Vec4::ZERO,
        sky: Handle::default(),
        fog: Handle::default(),
    });
    let quad = commands
        .spawn((
            Mesh3d(meshes.add(Rectangle::new(1.0, 1.0))),
            MeshMaterial3d(shows.clone()),
            Transform::default(),
            RenderLayers::layer(SHOWN),
        ))
        .id();
    commands.insert_resource(Canvas { image, quad, shows });
}

/// The 2D camera draws nothing: the interface is drawn by the sky view, which
/// is drawn anyway. Drawn by the 2D camera, it was a view of its own a frame.
/// Its place, zoom and anchor are still what play reads.
fn quiet_the_flat_camera(
    mut commands: Commands,
    mut flat: Query<(Entity, &mut Camera), (With<MainCamera>, Without<RenderLayers>)>,
) {
    for (entity, mut camera) in &mut flat {
        camera.is_active = false;
        commands.entity(entity).insert(RenderLayers::layer(NOTHING));
    }
}

/// The time of day, multiplied over the picture as the flat view's quad
/// multiplies it: that quad hangs from the 2D camera, which draws nothing here.
/// The interface is drawn by its own camera after, so it is not darkened.
fn light(
    clock: Res<crate::world::daylight::TimeOfDay>,
    canvas: Res<Canvas>,
    camera: Query<&Transform, With<IsoCamera>>,
    mut materials: ResMut<Assets<shown::ShownMaterial>>,
) {
    let light = crate::world::daylight::light_at(clock.clock);
    let tint = LinearRgba::rgb(light.x, light.y, light.z);
    let eye = camera
        .single()
        .map_or(Vec3::ZERO, |camera| camera.translation)
        .extend(fine());
    if let Some(shows) = materials.get(&canvas.shows)
        && (shows.tint != tint || shows.eye != eye)
        && let Some(mut shows) = materials.get_mut(&canvas.shows)
    {
        shows.tint = tint;
        shows.eye = eye;
    }
}

/// A new image rather than a resized one: resizing in place left the shown
/// quad bound to the old texture, which reads as the game freezing.
fn fit_canvas(
    mut canvas: ResMut<Canvas>,
    zoom: Res<PixelZoom>,
    windows: Query<&Window>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<shown::ShownMaterial>>,
    mut quads: Query<&mut Transform>,
    mut cameras: Query<(&mut RenderTarget, &mut Projection), With<IsoCamera>>,
) {
    let Ok(window) = windows.single() else { return };
    let art = zoom.drawn() * window.scale_factor();
    let texels = art.floor().max(1.0);
    FINE.store(texels as u32, Ordering::Relaxed);
    // Screen pixels to a canvas texel: one, unless the screen's scale is not
    // a whole number.
    let px = art / texels;
    if let Ok(mut eye) = EYE.write() {
        let at = eye.map_or(Vec3::ZERO, |seen| seen.at);
        *eye = Some(Eye {
            at,
            art: art / window.scale_factor(),
            middle: Vec2::new(window.width(), window.height()) / 2.0,
        });
    }
    let (w, h) = (
        window.physical_width() as f32,
        window.physical_height() as f32,
    );
    if w < 1.0 || h < 1.0 {
        return;
    }
    // Even, or the camera's middle falls mid-texel and every sprite with it.
    let even = |v: f32| ((v / px / 2.0).ceil() as u32) * 2;
    let size = Extent3d {
        width: even(w),
        height: even(h),
        depth_or_array_layers: 1,
    };
    let stale = images
        .get(&canvas.image)
        .is_none_or(|image| image.texture_descriptor.size != size);
    if stale {
        let fresh = images.add(target(size.width, size.height));
        images.remove(&canvas.image);
        canvas.image = fresh.clone();
        if let Ok((mut target, _)) = cameras.single_mut() {
            *target = RenderTarget::Image(fresh.clone().into());
        }
        if let Some(mut shows) = materials.get_mut(&canvas.shows) {
            shows.canvas = fresh;
            let fog = shows.size.zw();
            shows.size = Vec4::new(size.width as f32, size.height as f32, fog.x, fog.y);
        }
    }
    if let Ok((_, mut projection)) = cameras.single_mut()
        && let Projection::Orthographic(ortho) = &mut *projection
        && ortho.scale != 1.0 / (K * texels)
    {
        ortho.scale = 1.0 / (K * texels);
    }
    if let Ok(mut quad) = quads.get_mut(canvas.quad) {
        let shown = Vec2::new(size.width as f32, size.height as f32) * px;
        let scale = (shown / h).extend(1.0);
        // A canvas rounded up to even overhangs an odd window by one pixel;
        // centred, texel edges fall mid-pixel and rows swim as the scene scrolls.
        let overhang = (shown - Vec2::new(w, h)) / 2.0;
        let along = (overhang - overhang.floor()) / h;
        let translation = along.extend(0.0);
        if quad.scale != scale {
            quad.scale = scale;
        }
        if quad.translation != translation {
            quad.translation = translation;
        }
    }
}

/// After the 2D camera's own easing, so the two views agree. The camera
/// stands a whole number of pixels off the player's snapped place, moved only
/// once the easing has drifted well past it, only on a frame a paced player
/// steps, and by no more than the step.
fn follow(
    time: Res<Time>,
    mut held: Local<Vec2>,
    mut placed: Local<Vec2>,
    mut was: Local<Option<Vec3>>,
    mut scale: Local<f32>,
    mut height: Local<Option<f32>>,
    headings: Res<Headings>,
    anchor: Query<&CameraAnchor>,
    player: Query<(Entity, &Transform, Option<&Storey>), With<Player>>,
    mut camera: Query<&mut Transform, (With<IsoCamera>, Without<Player>)>,
    flyover: Option<Res<crate::flyover::Flyover>>,
    way: Option<Res<State<crate::front::Way>>>,
) {
    let (Ok(anchor), Ok(mut camera)) = (anchor.single(), camera.single_mut()) else {
        return;
    };
    // The museum's cameras drive the anchor; the body that waits for play is
    // still in the world, at its spawn.
    let fixed_on = match flyover {
        Some(flyover) => Some(flyover.at),
        None if crate::museum::open(way) => Some(anchor.0),
        None => None,
    };
    if let Some(at) = fixed_on {
        camera.translation = on_the_grid(standing(at));
        if let Ok(mut eye) = EYE.write()
            && let Some(seen) = eye.as_mut()
        {
            seen.at = camera.translation;
        }
        return;
    }
    let Ok((walker, player, storey)) = player.single() else {
        camera.translation = on_the_grid(standing(anchor.0));
        return;
    };
    // The anchor trails the player, so it is reckoned on the player's floor.
    let storey = storey
        .copied()
        .unwrap_or_else(|| rareicon_world::structures::storey_at(player.translation.truncate()));
    let ground = player.translation.truncate();
    let player = standing_on(ground, storey);
    // Aboard, on the player's own height: reckoned where it trails, it fell
    // off the deck on a turn and took the ground's height, a tower's below.
    let risen = match storey == Storey::ABOARD {
        true => player.y,
        false => rise(*height, player.y, time.delta_secs()),
    };
    *height = Some(risen);
    let lag = lag_of(anchor.0, ground, player.y, risen);
    let (right, up, back) = (view() * Vec3::X, view() * Vec3::Y, view() * Vec3::Z);
    let k = K * fine();
    // Both are counted in texels, which a zoom makes larger or smaller: kept
    // as they were, the lag stood two or three times as far off and the
    // player's last place read as a step of half the screen.
    if *scale > 0.0 && *scale != k {
        *held = (*held * k / *scale).round();
        *placed *= k / *scale;
    }
    *scale = k;
    let drift = Vec2::new(lag.dot(right), lag.dot(up)) * k;
    let stepped = on_the_grid_heading(player, headings.of(walker));
    let now = Vec2::new(stepped.dot(right), stepped.dot(up)) * k;
    // Which way the player goes on the screen, carried as well as walking.
    let going = was.replace(player).map_or(Vec3::ZERO, |was| player - was);
    let going = Vec2::new(going.dot(right), going.dot(up)) * k;
    *held = hold(*held, drift, (now - *placed).round(), going);
    *placed = now;
    camera.translation = stepped + (right * held.x + up * held.y) / k + back * lag.dot(back);
    if let Ok(mut eye) = EYE.write()
        && let Some(seen) = eye.as_mut()
    {
        seen.at = camera.translation;
    }
}

/// How fast the view takes up a change of height, a second: slower than it
/// follows along the ground. Taken up where the anchor trailed, a stair moved
/// the view at three times a walk's pace on the screen and stopped dead at the
/// top in four frames.
const RISE_RATE: f32 = 6.0;

/// Further than this, in tiles, a height is taken at once: a gate, a fall.
const RISES_AT_ONCE: f32 = 4.0;

/// The height the view is at, eased from `was` toward `to` over `dt`.
fn rise(was: Option<f32>, to: f32, dt: f32) -> f32 {
    match was {
        Some(was) if (to - was).abs() < RISES_AT_ONCE => {
            was + (to - was) * (1.0 - (-RISE_RATE * dt).exp())
        }
        _ => to,
    }
}

/// How far the view stands off the player: along the ground to where the
/// anchor trails, and up or down to the height it has risen to.
fn lag_of(anchor: Vec2, ground: Vec2, standing: f32, risen: f32) -> Vec3 {
    scene((anchor - ground) / TILE_SIZE as f32, risen - standing)
}

/// How far, in pixels, the easing drifts from the held lag before it moves.
const STICK: f32 = 0.75;

/// `moved` is how far the player's snapped place stepped this frame and
/// `going` which way it walks, both on the screen.
fn hold(held: Vec2, drift: Vec2, moved: Vec2, going: Vec2) -> Vec2 {
    let axis = |held: f32, drift: f32, moved: f32, going: f32| {
        let wanted = match (drift - held).abs() > STICK {
            true => drift.round(),
            false => held,
        };
        if going.abs() < 1e-3 {
            return wanted;
        }
        if moved == 0.0 {
            return held;
        }
        match (moved + wanted - held) * going < 0.0 {
            true => held - moved,
            false => wanted,
        }
    };
    Vec2::new(
        axis(held.x, drift.x, moved.x, going.x),
        axis(held.y, drift.y, moved.y, going.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::camera::from_screen;
    use crate::actor::player::{RUN_SPEED, WALK_SPEED};

    /// Feet on a deck stand on its planks wherever they are on it: each
    /// plank is drawn level at its tile's middle, and the ground under a
    /// deck's far edge once sank into the pond and took them with it.
    #[test]
    fn a_body_on_a_deck_stands_on_its_planks() {
        let spans: Vec<_> = (-2..=2)
            .flat_map(|y| (-2..=2).map(move |x| IVec2::new(x, y)))
            .flat_map(rareicon_world::bridge::seeded_in)
            .filter(|span| span.tiles().any(rareicon_world::terrain::is_water))
            .collect();
        assert!(!spans.is_empty(), "a country bridge over the water");
        let tile = TILE_SIZE as f32;
        for span in spans {
            for t in span.tiles() {
                let middle = t.as_vec2() + Vec2::splat(0.5);
                let plank = ground_at(middle) + DECK_OVER_WATER;
                for f in [0.05, 0.5, 0.95] {
                    for g in [0.05, 0.5, 0.95] {
                        let at = t.as_vec2() + Vec2::new(f, g);
                        let feet = standing_on(at * tile, Storey::GROUND).y;
                        let drawn = plank + span.height_at(at);
                        assert!(
                            (feet - drawn).abs() < 0.001,
                            "{at} on {span:?}: feet at {feet}, planks at {drawn}"
                        );
                    }
                }
            }
        }
    }

    /// A ship tied up stands on its tower's floor, and up a stair the view's
    /// pace neither lurches nor stops dead.
    #[test]
    fn the_view_climbing_a_stair_changes_pace_gently() {
        use rareicon_world::structures::houses;
        let (house, stair) = houses()
            .find_map(|house| {
                let stair = house.plan.stairs.iter().find(|stair| stair.from == 0)?;
                Some((house, *stair))
            })
            .expect("a house with a stair");
        let tile = TILE_SIZE as f32;
        let up_the_stair = stair.climbs.out().as_vec2();
        let across = -up_the_stair.perp();
        let foot = (house.corner + stair.foot).as_vec2()
            + Vec2::splat(0.5)
            + across * (stair.wide as f32 - 1.0) / 2.0;
        let mut at = (foot - up_the_stair) * tile;
        let mut storey = Storey::GROUND;
        let mut anchor = at;
        let mut height = None;
        let up = view() * Vec3::Y;
        let hz = 60.0;
        let t = 1.0 - (-crate::actor::camera::FOLLOW_RATE / hz).exp();
        let now = rareicon_world::WorldTime::default();
        let mut views = Vec::new();
        for _ in 0..(hz * 3.0) as usize {
            let to = at + up_the_stair * rareicon_world::sheet::WALK_SPEED / hz;
            (at, storey) = rareicon_world::structures::step_on(at, to, storey, 4.0, now);
            anchor = anchor.lerp(at, t);
            let standing = standing_on(at, storey);
            let risen = rise(height, standing.y, 1.0 / hz);
            height = Some(risen);
            views.push((standing + lag_of(anchor, at, standing.y, risen)).dot(up) * K);
        }
        assert!(storey != Storey::GROUND, "never got up the stair");
        let paces: Vec<f32> = views.windows(2).map(|w| w[1] - w[0]).collect();
        let worst = paces
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(
            worst < 0.2,
            "the view's pace changed {worst} pixels a frame in a frame"
        );
    }

    /// Pressed slantwise into a wall, a walker slides along it, and is
    /// stepped one way along the screen only.
    #[test]
    fn a_walker_sliding_along_a_wall_never_steps_back() {
        let (right, up) = (view() * Vec3::X, view() * Vec3::Y);
        let hz = 60.0;
        let asked =
            from_screen(Vec2::new(1.0, 1.0)).normalize() * rareicon_world::sheet::WALK_SPEED;
        let wall = Vec2::new(1.0, -1.0).normalize();
        let slides = asked - wall * asked.dot(wall);
        let mut at = Vec2::new(648.137, 651.29);
        let mut walk = Walk::default();
        let mut track = Vec::new();
        for _ in 0..(hz * 4.0) as usize {
            let was = at;
            at += slides / hz;
            let going = goes(asked, at - was);
            walk.heading = on_screen(going);
            let moving = scene(going / TILE_SIZE as f32, 0.0) * K / hz;
            walk.pace = Vec2::new(
                pace(moving.dot(right), 1.0 / hz, walk.pace.x),
                pace(moving.dot(up), 1.0 / hz, walk.pace.y),
            );
            walk.from = scene(at / TILE_SIZE as f32, 0.0);
            let p = walked(walk.from, Some(walk), K);
            track.push(Vec2::new(p.dot(right), p.dot(up)) * K);
        }
        let back = |axis: usize| {
            let steps: Vec<f32> = track
                .windows(2)
                .map(|w| w[1][axis] - w[0][axis])
                .filter(|d| d.abs() > 1e-3)
                .collect();
            steps.windows(2).filter(|w| w[0] * w[1] < 0.0).count()
        };
        assert_eq!((back(0), back(1)), (0, 0));
    }

    #[test]
    fn a_towers_floor_is_the_ground_it_is_drawn_on() {
        use rareicon_world::transport::airship;
        for dock in airship::docks() {
            let drawn = ground_at(dock.stands / TILE_SIZE as f32);
            let floor = airship::floor_at(dock.stands);
            assert!(
                (drawn - floor).abs() < 1e-3,
                "{}: {drawn} drawn, {floor} floor",
                dock.named
            );
        }
    }

    /// Where a walker is drawn on one screen axis, frame by frame, walking
    /// `screen` at `speed` on a `hz` display with `texels` canvas texels to an
    /// art pixel, its pace worked out as `head` does or held at one texel.
    fn drawn(screen: Vec2, speed: f32, hz: f32, texels: f32, paced: bool) -> [Vec<f32>; 2] {
        let (right, up) = (view() * Vec3::X, view() * Vec3::Y);
        let k = K * texels;
        let velocity = from_screen(screen).normalize() * speed;
        let moving = scene(velocity / TILE_SIZE as f32, 0.0) * k / hz;
        // Off any whole fraction of a texel: started on one, a speed like three
        // quarters lands exactly between two steps and rounds both ways.
        let mut at = Vec2::new(648.137, 651.29);
        let mut walk = Walk {
            heading: on_screen(velocity),
            ..default()
        };
        let mut track = [Vec::new(), Vec::new()];
        for _ in 0..(hz * 4.0) as usize {
            // Whole refreshes, as `beat` hands them out.
            at += velocity / hz;
            if paced {
                walk.pace = Vec2::new(
                    pace(moving.dot(right), 1.0 / hz, walk.pace.x),
                    pace(moving.dot(up), 1.0 / hz, walk.pace.y),
                );
            }
            walk.from = scene(at / TILE_SIZE as f32, 0.0);
            let p = walked(walk.from, Some(walk), k);
            track[0].push(p.dot(right) * k);
            track[1].push(p.dot(up) * k);
        }
        track.map(|axis| axis[hz as usize..].to_vec())
    }

    /// How often a slow axis moves the same distance after the same wait as
    /// it most often does.
    fn evenness(track: &[f32]) -> f32 {
        let mut moves = HashMap::new();
        let (mut since, mut total) = (0, 0);
        for pair in track.windows(2) {
            since += 1;
            let step = (pair[1] - pair[0]).abs().round() as i32;
            if step > 0 {
                *moves.entry((since, step)).or_insert(0) += 1;
                total += 1;
                since = 0;
            }
        }
        moves.values().copied().max().unwrap_or(0) as f32 / total.max(1) as f32
    }

    /// Every screen axis a walker moves on, at every refresh rate, density
    /// and zoom. A slow axis is never less even than snapping, and lands the
    /// same step after the same wait at least four times in five; a fast one
    /// moves every frame.
    #[test]
    fn a_walk_steps_evenly_on_every_screen() {
        let (right, up) = (view() * Vec3::X, view() * Vec3::Y);
        let mut uneven = Vec::new();
        for hz in [60.0_f32, 90.0, 120.0, 144.0] {
            for texels in [1.0_f32, 2.0, 3.0, 4.0, 6.0, 9.0] {
                for speed in [WALK_SPEED, RUN_SPEED] {
                    for (sx, sy) in [
                        (0, 1),
                        (0, -1),
                        (1, 0),
                        (-1, 0),
                        (1, 1),
                        (-1, 1),
                        (1, -1),
                        (-1, -1),
                    ] {
                        let screen = Vec2::new(sx as f32, sy as f32);
                        let velocity = from_screen(screen).normalize() * speed;
                        let per_frame = scene(velocity / TILE_SIZE as f32, 0.0) * K * texels / hz;
                        let paced = drawn(screen, speed, hz, texels, true);
                        let snapped = drawn(screen, speed, hz, texels, false);
                        // On a diagonal the step down follows the step across
                        // along the diamond's own line; only across is paced.
                        let axes = if sx != 0 && sy != 0 { 1 } else { 2 };
                        for axis in 0..axes {
                            let speed = [per_frame.dot(right), per_frame.dot(up)][axis].abs();
                            if speed < 0.05 {
                                continue;
                            }
                            let case = format!(
                                "{hz}Hz texels={texels} {speed:.2}/frame axis={axis} ({sx},{sy})"
                            );
                            let steps: Vec<f32> = paced[axis]
                                .windows(2)
                                .map(|w| (w[1] - w[0]).abs().round())
                                .collect();
                            if speed >= EVEN_ENOUGH {
                                let lo = steps.iter().copied().fold(f32::MAX, f32::min);
                                let hi = steps.iter().copied().fold(0.0, f32::max);
                                if lo < 1.0 || hi - lo > 1.0 {
                                    uneven.push(format!("{case}: steps {lo}..{hi}"));
                                }
                                continue;
                            }
                            let (now, was) = (evenness(&paced[axis]), evenness(&snapped[axis]));
                            if now < was || now < 0.8 {
                                uneven.push(format!("{case}: {now:.2} even, {was:.2} snapped"));
                            }
                        }
                    }
                }
            }
        }
        assert!(
            uneven.is_empty(),
            "{} uneven:\n{}",
            uneven.len(),
            uneven.join("\n")
        );
    }

    /// A Retina screen at 120 Hz, the canvas at three texels to the art
    /// pixel, walking up: snapped to the nearest texel it steps none, one,
    /// one.
    #[test]
    fn walking_up_a_retina_screen_at_120hz_steps_evenly() {
        let paced = drawn(Vec2::Y, WALK_SPEED, 120.0, 3.0, true);
        let snapped = drawn(Vec2::Y, WALK_SPEED, 120.0, 3.0, false);
        assert!(evenness(&snapped[1]) < 0.8, "the case no longer reproduces");
        assert!(evenness(&paced[1]) >= 0.95, "{}", evenness(&paced[1]));
    }

    /// The figure, its shadow and the camera on it stand a few texels apart
    /// and must step on the same frames, or the figure jumps against the view.
    #[test]
    fn everything_of_a_walker_steps_together() {
        let k = K * 3.0;
        let velocity = from_screen(Vec2::Y).normalize() * WALK_SPEED;
        let mut at = Vec2::new(648.137, 651.29);
        let feet = Vec3::new(0.041, 0.0, -0.093);
        let mut walk = Walk {
            heading: on_screen(velocity),
            ..default()
        };
        let mut apart = None;
        for _ in 0..240 {
            at += velocity / 120.0;
            let moving = scene(velocity / TILE_SIZE as f32, 0.0) * k / 120.0;
            walk.pace = Vec2::new(
                pace(moving.dot(view() * Vec3::X), 1.0 / 120.0, walk.pace.x),
                pace(moving.dot(view() * Vec3::Y), 1.0 / 120.0, walk.pace.y),
            );
            walk.from = scene(at / TILE_SIZE as f32, 0.0);
            assert_eq!(walk.pace.y, 3.0, "paced, or this proves nothing");
            let camera = walked(walk.from, Some(walk), k);
            let figure = walked(walk.from + feet, Some(walk), k);
            let gap = ((figure - camera) * k).round();
            assert_eq!(
                *apart.get_or_insert(gap),
                gap,
                "the figure moved against the camera"
            );
        }
    }

    /// Steps the camera takes against the way the player goes, walking for
    /// half a second and then running, or the other way, as `follow` holds
    /// its lag -- or, with `gated` off, taking the lag up on any frame.
    fn backsteps(screen: Vec2, hz: f32, texels: f32, speeds: [f32; 2], gated: bool) -> usize {
        use crate::actor::camera::FOLLOW_RATE;
        let (right, up) = (view() * Vec3::X, view() * Vec3::Y);
        let k = K * texels;
        let way = from_screen(screen).normalize();
        let going = scene(way, 0.0);
        let going = Vec2::new(going.dot(right), going.dot(up));
        let mut at = Vec2::new(648.137, 651.29);
        let mut anchor = at;
        let (mut held, mut placed, mut was) = (Vec2::ZERO, Vec2::ZERO, None);
        let mut walk = Walk {
            heading: on_screen(way),
            ..default()
        };
        let mut back = 0;
        for frame in 0..hz as usize {
            let velocity = way * speeds[usize::from(frame as f32 >= hz / 2.0)];
            at += velocity / hz;
            let moving = scene(velocity / TILE_SIZE as f32, 0.0) * k / hz;
            walk.pace = Vec2::new(
                pace(moving.dot(right), 1.0 / hz, walk.pace.x),
                pace(moving.dot(up), 1.0 / hz, walk.pace.y),
            );
            walk.from = scene(at / TILE_SIZE as f32, 0.0);
            anchor = anchor.lerp(at, 1.0 - (-FOLLOW_RATE / hz).exp());
            let lag = scene(anchor / TILE_SIZE as f32, 0.0) - walk.from;
            let drift = Vec2::new(lag.dot(right), lag.dot(up)) * k;
            let stepped = walked(walk.from, Some(walk), k);
            let now = Vec2::new(stepped.dot(right), stepped.dot(up)) * k;
            held = match gated {
                true => hold(held, drift, (now - placed).round(), going),
                false => hold(held, drift, Vec2::ZERO, Vec2::ZERO),
            };
            placed = now;
            let camera = now + held;
            if let Some(was) = was.replace(camera) {
                let step = ((camera - was) * going.signum()).round();
                back += usize::from(step.x < 0.0) + usize::from(step.y < 0.0);
            }
        }
        back
    }

    /// Breaking into a run, the lag the easing trails by doubles. Taken up a
    /// pixel at a time between the player's own steps, walking up a Retina
    /// screen at 120 Hz the view went three on, one back, three on.
    #[test]
    fn breaking_into_a_run_never_steps_the_view_back() {
        assert!(
            backsteps(Vec2::Y, 120.0, 3.0, [WALK_SPEED, RUN_SPEED], false) > 0,
            "the case no longer reproduces"
        );
        let mut back = Vec::new();
        for hz in [60.0_f32, 90.0, 120.0, 144.0] {
            for texels in [1.0_f32, 2.0, 3.0, 4.0, 6.0] {
                for speeds in [[WALK_SPEED, RUN_SPEED], [RUN_SPEED, WALK_SPEED]] {
                    for (sx, sy) in [
                        (0, 1),
                        (0, -1),
                        (1, 0),
                        (-1, 0),
                        (1, 1),
                        (-1, 1),
                        (1, -1),
                        (-1, -1),
                    ] {
                        let screen = Vec2::new(sx as f32, sy as f32);
                        let steps = backsteps(screen, hz, texels, speeds, true);
                        if steps > 0 {
                            back.push(format!(
                                "{hz}Hz texels={texels} {speeds:?} ({sx},{sy}): {steps}"
                            ));
                        }
                    }
                }
            }
        }
        assert!(
            back.is_empty(),
            "{} stepped back:\n{}",
            back.len(),
            back.join("\n")
        );
    }

    #[test]
    fn walking_up_at_120hz_is_three_texels_every_other_frame() {
        assert_eq!(pace(1.48, 1.0 / 120.0, 1.0), 3.0);
    }

    #[test]
    fn a_fast_walker_steps_every_frame() {
        assert_eq!(pace(2.97, 1.0 / 60.0, 3.0), 1.0);
        assert_eq!(pace(6.0, 1.0 / 60.0, 1.0), 1.0);
    }

    #[test]
    fn a_walker_standing_still_keeps_its_pace() {
        assert_eq!(pace(0.0, 1.0 / 60.0, 3.0), 3.0);
    }
}
