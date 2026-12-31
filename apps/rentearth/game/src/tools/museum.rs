//! The animation museum: any sequence in the character's file, or a flow of play's own handling, on a stage above the world.
//! `RENTEARTH_MUSEUM_SHOW=<name>` and `RENTEARTH_MUSEUM_TRY=<hit|hard|down|knock|floor>_<side>`, `paired.<move>`, `stun` or `gait_<carriage>` set it up for a shot; `RENTEARTH_MUSEUM_FLOW=<name|all|chains|shelf[:a,b]>` runs flows and quits, `RENTEARTH_MUSEUM_SHOTS=<seconds,...>` keeping frames of them.

use bevy::camera::RenderTarget;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::picking::events::PointerClick;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::transform::TransformSystems;
use bevy::window::PrimaryWindow;

use crate::actors::camera::Eye;
use crate::actors::figure::Figure;
use crate::actors::model::{
    Carriage, Exhibit, FACING, Firearm, Models, Shelf, Weapon, Worn, default_cast,
};
use crate::base::Screen;
use crate::combat::melee::{self, Pair};
use crate::items::gear::{Clothed, Wears};
use crate::tools::flows::{self, Checks, Flow, Running};
use crate::ui;
use crate::ui::menu::{Came, Heard};

pub struct MuseumPlugin;

impl Plugin for MuseumPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        // A headless run steps a sixtieth of a second a frame: by the wall's
        // clock a hitch reads as a pop, and a busy machine finds otherwise
        // than a quiet one.
        if crate::base::dev::set("RENTEARTH_MUSEUM_FLOW") {
            app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs_f64(1.0 / 60.0),
            ));
        }
        app.init_resource::<Museum>()
            .carry_resource::<Museum>()
            .configure_sets(
                PostUpdate,
                crate::base::Phase::Orbit.run_if(not(in_state(Screen::Museum))),
            )
            .add_systems(OnEnter(Screen::Museum), open)
            .add_systems(OnExit(Screen::Museum), close)
            .add_systems(
                PreUpdate,
                heard.in_set(Heard).run_if(in_state(Screen::Museum)),
            )
            .add_systems(
                Update,
                (
                    furnish, stock, play, run, watch, shots, tour, chain, shelf, label, light_up,
                )
                    .chain()
                    .before(melee::Grappling)
                    .run_if(in_state(Screen::Museum)),
            )
            .add_systems(
                PostUpdate,
                look.before(TransformSystems::Propagate)
                    .run_if(in_state(Screen::Museum)),
            )
            .add_observer(clicked);
    }
}

/// Metres the stage stands over the ground where the player is, and its
/// floor's radius.
const RAISED: f32 = 120.0;
const FLOOR: f32 = 6.0;
/// Height on the figure the view turns about.
const CHEST: f32 = 1.0;
/// Paces a sequence may be played at.
const PACES: [f32; 6] = [0.1, 0.25, 0.5, 1.0, 1.5, 2.0];
/// Seconds a frame may take, and seconds of such frames, before a flow
/// starts.
const SLOW_FRAME: f32 = 0.05;
const STEADY: f32 = 1.0;
/// The outfit the museum's figure wears to carry the rifle.
const ARMS: &str = "soldier_v1";
/// And to carry a sidearm, as `Wears::parse` reads it.
const SIDEARM: &str = "soldier_v1,weapon=sidearm_v1";
/// Rows of the shelf shown at once.
const ROWS: usize = 22;
/// Metres off its place past which a body is said to have left it, and the
/// height its pelvis is under at the end of a death that has lain down.
const STRAYS: f32 = 0.6;
const LAIN: f32 = 0.5;
/// Seconds its trial of a stun lasts.
const STUNNED: f32 = 5.0;

#[derive(Resource)]
struct Museum {
    shelves: Vec<Shelf>,
    filter: String,
    chosen: Option<String>,
    scroll: usize,
    at: f32,
    playing: bool,
    pace: usize,
    looped: bool,
    carried: bool,
    flow: Option<Running>,
    /// `RENTEARTH_MUSEUM_FLOW=shelf`: every sequence played once, in turn,
    /// and checked.
    tour: Option<Tour>,
    /// `RENTEARTH_MUSEUM_FLOW=chains`: the chains played, each sequence
    /// crossed into the next.
    chain: Option<ChainRun>,
    /// The sequence being crossed over from: its name, where it is held,
    /// how much of the body it has.
    from: Option<(String, f32, f32)>,
    /// The pelvis where it is in the world, last frame.
    pelvis_at: Vec3,
    /// Dressed to carry the rifle while a sequence plays.
    armed: bool,
    /// The carriages the character has, and the one the figure is given.
    carriages: Vec<String>,
    carriage: Option<String>,
    /// Flows still to run, and what the last one found, by name.
    queued: Vec<Flow>,
    found: Option<(String, Vec<String>)>,
    tally: Tally,
    /// The pelvis over the floor, last frame.
    high: f32,
    centre: Vec3,
    /// Where the view turns about: over the body, followed.
    focus: Vec3,
    yaw: f32,
    pitch: f32,
    distance: f32,
    /// The figure's pelvis, once found, and what it did this play through:
    /// lowest, and where it ended over and off the figure's place.
    pelvis: Option<Entity>,
    /// The other figure a pair's flow is played with, its pelvis, and that
    /// where it is in the world and over the floor.
    partner: Option<Entity>,
    partner_pelvis: Option<Entity>,
    partner_at: Vec3,
    partner_high: f32,
    lowest: f32,
    ended: Option<(f32, f32)>,
    shelf_shown: bool,
    info_shown: bool,
}

impl crate::world::anchor::Carried for Museum {
    fn carry(&mut self, by: &crate::world::anchor::Rebased) {
        self.pelvis_at.carry(by);
        self.centre.carry(by);
        self.focus.carry(by);
        self.yaw += by.yaw();
    }
}

impl Default for Museum {
    fn default() -> Self {
        Self {
            shelves: Vec::new(),
            filter: String::new(),
            chosen: None,
            scroll: 0,
            at: 0.0,
            playing: true,
            pace: 3,
            looped: true,
            carried: true,
            flow: None,
            tour: None,
            chain: None,
            from: None,
            pelvis_at: Vec3::ZERO,
            armed: false,
            carriages: Vec::new(),
            carriage: None,
            queued: Vec::new(),
            found: None,
            tally: Tally::default(),
            high: 0.9,
            centre: Vec3::ZERO,
            focus: Vec3::ZERO,
            yaw: crate::base::dev::parse("RENTEARTH_YAW").unwrap_or(0.6),
            pitch: crate::base::dev::parse("RENTEARTH_PITCH").unwrap_or(0.2),
            distance: 4.5,
            pelvis: None,
            partner: None,
            partner_pelvis: None,
            partner_at: Vec3::ZERO,
            partner_high: 0.9,
            lowest: f32::MAX,
            ended: None,
            shelf_shown: false,
            info_shown: false,
        }
    }
}

impl Museum {
    fn shown(&self) -> Vec<&Shelf> {
        let filter = self.filter.to_lowercase();
        self.shelves
            .iter()
            .filter(|s| filter.split_whitespace().all(|word| s.name.contains(word)))
            .collect()
    }

    fn current(&self) -> Option<&Shelf> {
        let chosen = self.chosen.as_ref()?;
        self.shelves.iter().find(|s| &s.name == chosen)
    }

    fn choose(&mut self, name: Option<String>) {
        self.chosen = name;
        self.at = 0.0;
        self.flow = None;
        self.lowest = f32::MAX;
        self.ended = None;
        self.info_shown = false;
    }

    /// One along the shelf as filtered, forward or back.
    fn step_choice(&mut self, by: isize) {
        let shown: Vec<String> = self.shown().iter().map(|s| s.name.clone()).collect();
        if shown.is_empty() {
            return;
        }
        let at = self
            .chosen
            .as_ref()
            .and_then(|c| shown.iter().position(|n| n == c))
            .map_or(0, |i| {
                (i as isize + by).rem_euclid(shown.len() as isize) as usize
            });
        self.choose(Some(shown[at].clone()));
        if at < self.scroll {
            self.scroll = at;
        } else if at >= self.scroll + ROWS {
            self.scroll = at + 1 - ROWS;
        }
        self.shelf_shown = false;
    }
}

/// Everything the museum put up, taken down as it is left.
#[derive(Component)]
struct Piece;

#[derive(Component)]
struct Shown;
/// The other of a pair, on the stage for a pair's flow.
#[derive(Component)]
struct Partner;
#[derive(Component)]
struct Furnished;

#[derive(Component)]
struct ShelfList;
#[derive(Component)]
struct InfoPanel;
#[derive(Component)]
struct FilterLine;
#[derive(Component)]
struct ClockLine;
#[derive(Component)]
struct BodyLine;
#[derive(Component)]
struct Timeline;
#[derive(Component)]
struct TimelineFill;

/// What a button in the museum does.
#[derive(Component, Clone, Debug, PartialEq)]
enum Do {
    Choose(String),
    Play,
    Back,
    Forward,
    Slower,
    Faster,
    Loop,
    Carry,
    Arm,
    Leave,
    Run(Flow),
    /// The figure given a carriage, or its own again, and walked.
    Bear(Option<String>),
}

const BUTTON: Color = Color::srgba(0.1, 0.11, 0.13, 0.95);
const LIT: Color = Color::srgba(0.18, 0.19, 0.22, 0.98);
const CHOSEN: Color = Color::srgba(0.32, 0.2, 0.08, 0.98);
const ACCENT: Color = Color::srgb(1.0, 0.55, 0.15);

fn open(
    mut commands: Commands,
    mut museum: ResMut<Museum>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    player: Query<&Transform, With<crate::actors::people::Player>>,
) {
    let ground = player.single().map_or(Vec3::ZERO, |t| t.translation);
    museum.centre = Vec3::new(
        ground.x,
        crate::world::terrain::height(ground.x, ground.z) + RAISED,
        ground.z,
    );
    museum.focus = museum.centre;
    museum.flow = None;
    museum.pelvis = None;
    museum.partner = None;
    museum.partner_pelvis = None;
    museum.shelf_shown = false;
    museum.info_shown = false;
    let centre = museum.centre;
    commands.spawn((
        Piece,
        Shown,
        crate::actors::foot::Unfooted,
        crate::actors::model::OwnClock,
        Figure::default(),
        Exhibit::default(),
        Transform::from_translation(centre),
    ));
    let floor = materials.add(StandardMaterial {
        base_color: Color::srgb(0.16, 0.17, 0.19),
        perceptual_roughness: 0.9,
        ..default()
    });
    let lines = materials.add(StandardMaterial {
        base_color: Color::srgb(0.32, 0.34, 0.38),
        perceptual_roughness: 0.9,
        ..default()
    });
    commands.spawn((
        Piece,
        Mesh3d(meshes.add(Cylinder::new(FLOOR, 0.1))),
        MeshMaterial3d(floor),
        Transform::from_translation(centre - Vec3::Y * 0.051),
    ));
    // A metre grid, and the way the figure faces drawn longer.
    let line = meshes.add(Cuboid::new(1.0, 0.004, 1.0));
    let reach = FLOOR - 1.0;
    for n in -5..=5 {
        let off = n as f32;
        let wide = (reach * reach - off * off).max(0.0).sqrt() * 2.0;
        for (scale, at) in [
            (Vec3::new(wide, 1.0, 0.015), Vec3::new(0.0, 0.0, off)),
            (Vec3::new(0.015, 1.0, wide), Vec3::new(off, 0.0, 0.0)),
        ] {
            commands.spawn((
                Piece,
                Mesh3d(line.clone()),
                MeshMaterial3d(lines.clone()),
                Transform::from_translation(centre + at).with_scale(scale),
            ));
        }
    }
    commands.spawn((
        Piece,
        Mesh3d(line),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: ACCENT,
            unlit: true,
            ..default()
        })),
        Transform::from_translation(centre + Vec3::new(0.0, 0.002, 1.0))
            .with_scale(Vec3::new(0.04, 1.0, 2.0)),
    ));
}

/// The museum's panels, once there is an eye to draw them on.
fn furnish(
    mut commands: Commands,
    eye: Query<Entity, With<Eye>>,
    window: Query<&Window, With<PrimaryWindow>>,
    built: Query<(), With<Furnished>>,
    pieces: Query<(), With<Piece>>,
    mut museum: ResMut<Museum>,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    if pieces.is_empty() || !built.is_empty() {
        return;
    }
    museum.shelf_shown = false;
    museum.info_shown = false;
    if let Ok(window) = window.single() {
        ui::fit(window);
    }
    let root = commands.spawn((
        Piece,
        Furnished,
        crate::ui::menu::Overlay,
        UiTargetCamera(eye),
        GlobalZIndex(105),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        Pickable::IGNORE,
    ));
    let root = root.id();
    let panel = |left: bool| Node {
        position_type: PositionType::Absolute,
        top: ui::px(12.0),
        left: if left { ui::px(12.0) } else { Val::Auto },
        right: if left { Val::Auto } else { ui::px(12.0) },
        width: ui::px(290.0),
        padding: UiRect::all(ui::px(10.0)),
        flex_direction: FlexDirection::Column,
        row_gap: ui::px(3.0),
        border: UiRect::all(ui::px(1.0)),
        border_radius: BorderRadius::all(ui::px(6.0)),
        ..default()
    };
    let left = commands
        .spawn((
            panel(true),
            BackgroundColor(ui::PANEL),
            BorderColor::all(ui::EDGE),
            ChildOf(root),
        ))
        .id();
    commands.spawn((ui::text("Animation Museum", 20.0, ui::INK), ChildOf(left)));
    commands.spawn((FilterLine, ui::text("", 13.0, ui::FAINT), ChildOf(left)));
    commands.spawn((
        ShelfList,
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: ui::px(2.0),
            margin: UiRect::top(ui::px(6.0)),
            ..default()
        },
        ChildOf(left),
    ));
    commands.spawn((
        InfoPanel,
        panel(false),
        BackgroundColor(ui::PANEL),
        BorderColor::all(ui::EDGE),
        ChildOf(root),
    ));
    let bar = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: ui::px(14.0),
                left: Val::Percent(50.0),
                margin: UiRect::left(ui::px(-390.0)),
                width: ui::px(780.0),
                padding: UiRect::all(ui::px(8.0)),
                flex_direction: FlexDirection::Column,
                row_gap: ui::px(6.0),
                border: UiRect::all(ui::px(1.0)),
                border_radius: BorderRadius::all(ui::px(6.0)),
                ..default()
            },
            BackgroundColor(ui::PANEL),
            BorderColor::all(ui::EDGE),
            ChildOf(root),
        ))
        .id();
    let timeline = commands
        .spawn((
            Timeline,
            Node {
                width: Val::Percent(100.0),
                height: ui::px(14.0),
                border_radius: BorderRadius::all(ui::px(3.0)),
                ..default()
            },
            BackgroundColor(ui::CELL_BG),
            ChildOf(bar),
        ))
        .id();
    commands.spawn((
        TimelineFill,
        Node {
            width: Val::Percent(0.0),
            height: Val::Percent(100.0),
            border_radius: BorderRadius::all(ui::px(3.0)),
            ..default()
        },
        BackgroundColor(ACCENT),
        Pickable::IGNORE,
        ChildOf(timeline),
    ));
    let row = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                column_gap: ui::px(6.0),
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(bar),
        ))
        .id();
    for (act, words) in [
        (Do::Back, "|<"),
        (Do::Play, "Play"),
        (Do::Forward, ">|"),
        (Do::Slower, "-"),
        (Do::Faster, "+"),
        (Do::Loop, "Loop"),
        (Do::Carry, "Carry"),
        (Do::Arm, "Armed"),
        (Do::Leave, "Leave"),
    ] {
        button(&mut commands, row, act, words, 64.0);
    }
    commands.spawn((ClockLine, ui::text("", 13.0, ui::INK), ChildOf(row)));
    commands.spawn((BodyLine, ui::text("", 12.0, ui::FAINT), ChildOf(bar)));
}

fn close(mut commands: Commands, pieces: Query<Entity, With<Piece>>) {
    for entity in &pieces {
        commands.entity(entity).despawn();
    }
}

fn button(commands: &mut Commands, parent: Entity, act: Do, words: &str, wide: f32) -> Entity {
    let face = commands
        .spawn((
            act,
            Hovered::default(),
            Node {
                min_width: ui::px(wide),
                height: ui::px(26.0),
                padding: UiRect::horizontal(ui::px(6.0)),
                border: UiRect::all(ui::px(1.0)),
                border_radius: BorderRadius::all(ui::px(3.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(BUTTON),
            BorderColor::all(ui::EDGE),
            ChildOf(parent),
        ))
        .id();
    commands.spawn((
        ui::text(words, 13.0, ui::INK),
        Pickable::IGNORE,
        ChildOf(face),
    ));
    face
}

/// The shelf filled once the character is in, and the first chosen.
fn stock(
    mut museum: ResMut<Museum>,
    mut models: ResMut<Models>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    if !museum.shelves.is_empty() {
        return;
    }
    models.unshelve(default_cast(), &mut graphs);
    let Some(shelves) = models.shelves(default_cast()) else {
        return;
    };
    museum.shelves = shelves;
    museum.carriages = models.carriages(default_cast());
    museum.carriage = crate::base::dev::get("RENTEARTH_MUSEUM_TRY")
        .and_then(|tried| tried.strip_prefix("gait_"))
        .filter(|name| museum.carriages.iter().any(|carriage| carriage == name))
        .map(String::from);
    let first = crate::base::dev::get("RENTEARTH_MUSEUM_SHOW")
        .filter(|name| museum.shelves.iter().any(|s| s.name == *name))
        .map(String::from)
        .or_else(|| museum.shelves.first().map(|s| s.name.clone()));
    museum.choose(first);
    museum.shelf_shown = false;
    museum.flow = crate::base::dev::get("RENTEARTH_MUSEUM_TRY")
        .and_then(trial_named)
        .map(Running::new);
    if crate::base::dev::get("RENTEARTH_MUSEUM_FLOW").is_some_and(|asked| asked == "chains") {
        let mut chains: Vec<(String, Vec<String>)> = flows::chains()
            .into_iter()
            .map(|(name, clips)| {
                (
                    name.to_owned(),
                    clips.into_iter().map(str::to_owned).collect(),
                )
            })
            .chain(models.carriage_chains(default_cast()))
            .collect();
        chains.reverse();
        museum.chain = Some(ChainRun {
            chains,
            ..default()
        });
    } else if let Some(only) = crate::base::dev::get("RENTEARTH_MUSEUM_FLOW")
        .and_then(|asked| asked.strip_prefix("shelf").map(str::to_owned))
    {
        let only: Vec<&str> = only
            .trim_start_matches(':')
            .split(',')
            .filter(|n| !n.is_empty())
            .collect();
        let mut left: Vec<String> = museum
            .shelves
            .iter()
            .map(|s| s.name.clone())
            .filter(|name| only.is_empty() || only.contains(&name.as_str()))
            .collect();
        left.reverse();
        let mut tally = Tally::default();
        for asked in only
            .iter()
            .filter(|asked| !left.iter().any(|name| name == *asked))
        {
            println!("museum shelf {asked}: {}", waiting_on(&[asked]));
            tally.waiting += 1;
        }
        museum.tour = Some(Tour {
            left,
            tally,
            ..default()
        });
    } else if let Some(asked) = crate::base::dev::get("RENTEARTH_MUSEUM_FLOW") {
        museum.queued = match asked {
            "all" => flows::all(),
            name => flows::named(name).into_iter().collect(),
        };
        // A flow of a weapon held a way the character has no sequences for
        // would be the rifle's over again.
        museum.queued.retain(|flow| {
            let held = !flow.armed || models.held_as(default_cast(), flow.held) == flow.held;
            if !held {
                println!("museum: flow {} left out, no sequences for it", flow.name);
            }
            held
        });
        museum.queued.reverse();
        if museum.queued.is_empty() {
            println!("museum flow {asked}: no such flow");
            let none = Tally {
                flagged: 1,
                ..default()
            };
            none.close("flows");
        }
    }
}

/// `RENTEARTH_MUSEUM_TRY=<hit|hard|down|knock|floor>_<front|back|left|right>`
/// runs one blow or fall again and again, for a shot to catch, `stun` a stun,
/// `paired.<move>` a move, and `gait_<carriage>` the paces, carried that way.
fn trial_named(name: &str) -> Option<Flow> {
    use std::f32::consts::{FRAC_PI_2, PI};
    if name == "stun" {
        return Some(Flow::stun(STUNNED));
    }
    if let Some(mv) = name.strip_prefix("paired.").and_then(melee::named) {
        return Some(Flow::paired(mv.name));
    }
    if name.starts_with("gait_") {
        return Some(Flow::paces());
    }
    let (kind, side) = name.split_once('_')?;
    let from = match side {
        "front" => 0.0,
        "back" => PI,
        "left" => FRAC_PI_2,
        "right" => -FRAC_PI_2,
        _ => return None,
    };
    match kind {
        "hit" => Some(Flow::hit(from, false)),
        "hard" => Some(Flow::hit(from, true)),
        "down" => Some(Flow::down(from)),
        "knock" => Some(Flow::knock(from)),
        "floor" => Some(Flow::floor(from)),
        _ => None,
    }
}

/// Keys and the mouse, before they are let go of off play.
#[allow(clippy::too_many_arguments)]
fn heard(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut typed: MessageReader<KeyboardInput>,
    mut museum: ResMut<Museum>,
    window: Query<&Window, With<PrimaryWindow>>,
    came: Res<Came>,
    mut next: ResMut<NextState<Screen>>,
) {
    if buttons.any_pressed([MouseButton::Right, MouseButton::Middle]) {
        museum.yaw -= motion.delta.x * 0.006;
        museum.pitch = (museum.pitch + motion.delta.y * 0.005).clamp(-1.2, 1.4);
    }
    let wheel = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    };
    if wheel != 0.0 {
        let over_shelf = window
            .single()
            .ok()
            .and_then(|w| w.cursor_position())
            .is_some_and(|at| ui::laid(at).x < 320.0);
        match over_shelf {
            true => {
                let most = museum.shown().len().saturating_sub(ROWS);
                museum.scroll = (museum.scroll as isize - wheel.signum() as isize * 3)
                    .clamp(0, most as isize) as usize;
                museum.shelf_shown = false;
            }
            false => museum.distance = (museum.distance * (1.0 - wheel * 0.1)).clamp(1.2, 14.0),
        }
    }
    // A shot hears nothing typed: the window takes focus as it opens.
    let shot = crate::base::dev::set("RENTEARTH_SHOT");
    for key in typed.read() {
        if !key.state.is_pressed() || shot {
            continue;
        }
        if let Key::Character(text) = &key.logical_key
            && text
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == ' ')
        {
            museum.filter.push_str(&text.to_lowercase());
            museum.scroll = 0;
            museum.shelf_shown = false;
        }
    }
    if keys.just_pressed(KeyCode::Backspace) && museum.filter.pop().is_some() {
        museum.shelf_shown = false;
    }
    if keys.just_pressed(KeyCode::Escape) {
        match museum.filter.is_empty() {
            true => next.set(came.0),
            false => {
                museum.filter.clear();
                museum.shelf_shown = false;
            }
        }
    }
    if keys.just_pressed(KeyCode::ArrowDown) {
        museum.step_choice(1);
    }
    if keys.just_pressed(KeyCode::ArrowUp) {
        museum.step_choice(-1);
    }
    if keys.just_pressed(KeyCode::Space) {
        museum.playing = !museum.playing;
    }
    let frame = 1.0 / 30.0;
    if keys.just_pressed(KeyCode::ArrowRight) {
        museum.playing = false;
        museum.at += frame;
    }
    if keys.just_pressed(KeyCode::ArrowLeft) {
        museum.playing = false;
        museum.at = (museum.at - frame).max(0.0);
    }
    if keys.just_pressed(KeyCode::BracketLeft) {
        museum.pace = museum.pace.saturating_sub(1);
    }
    if keys.just_pressed(KeyCode::BracketRight) {
        museum.pace = (museum.pace + 1).min(PACES.len() - 1);
    }
}

/// The chosen sequence played on the figure by the museum's own clock.
fn play(
    time: Res<Time<Real>>,
    mut museum: ResMut<Museum>,
    mut shown: Query<(Entity, &mut Figure, &mut Transform, Option<&mut Exhibit>), With<Shown>>,
    mut commands: Commands,
) {
    let Ok((entity, mut figure, mut place, exhibit)) = shown.single_mut() else {
        return;
    };
    if museum.flow.is_some() {
        if exhibit.is_some() {
            commands.entity(entity).remove::<Exhibit>();
        }
        return;
    }
    let Some(current) = museum.current().cloned() else {
        return;
    };
    *figure = Figure::default();
    place.translation = museum.centre;
    if museum.playing {
        museum.at += time.delta_secs() * PACES[museum.pace];
    }
    if museum.at > current.length {
        match museum.looped && museum.playing {
            true => museum.at = 0.0,
            false => {
                museum.at = current.length;
                museum.playing = false;
            }
        }
    }
    let wanted = Exhibit {
        sequence: current.name.clone(),
        at: museum.at,
        carried: museum.carried,
        from: museum.from.clone(),
    };
    match exhibit {
        Some(mut exhibit) => *exhibit = wanted,
        None => {
            commands.entity(entity).insert(wanted);
        }
    }
}

/// A flow: the figure's own state set as play sets it and its clocks run as
/// play runs them, so the sequences are chosen and joined by play's own
/// rules. `RENTEARTH_MUSEUM_FLOW=<name|all>` runs them in turn, prints what
/// each found, and quits.
/// The museum's figure as a flow drives it.
type OnStage = (
    Entity,
    &'static mut Figure,
    &'static mut Transform,
    Option<&'static mut Weapon>,
    Option<&'static Wears>,
    Has<Clothed>,
    Option<&'static mut Worn>,
    Option<&'static Carriage>,
);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn run(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut museum: ResMut<Museum>,
    mut shown: Query<OnStage, With<Shown>>,
    mut partner: Query<(Entity, &mut Figure, &mut Transform), (With<Partner>, Without<Shown>)>,
    models: Res<Models>,
    loading: Query<(), With<crate::places::city::Loading>>,
    mut settled: Local<f32>,
) {
    let museum = &mut *museum;
    // Not before the figure is posed and the world in and frames steady: a
    // figure waiting its turn to be posed holds still, and a flow begun then
    // is checked against a body that never moved.
    *settled = match time.delta_secs() < SLOW_FRAME && loading.is_empty() {
        true => *settled + time.delta_secs(),
        false => 0.0,
    };
    let Ok((entity, mut figure, mut place, mut weapon, wears, clothed, worn, carriage)) =
        shown.single_mut()
    else {
        return;
    };
    // A flow let go of takes the other of its pair with it.
    if museum.flow.is_none()
        && let Some(other) = museum.partner.take()
    {
        commands.entity(other).try_despawn();
        museum.partner_pelvis = None;
    }
    if carriage.map(|carriage| &carriage.0) != museum.carriage.as_ref() {
        match &museum.carriage {
            Some(name) => commands.entity(entity).insert(Carriage(name.clone())),
            None => commands.entity(entity).remove::<Carriage>(),
        };
    }
    // For the flow running or the one next up, so two that carry the same
    // weapon running on keep it on between them.
    let carried = carries(
        museum.armed,
        (museum.flow.as_ref().map(|run| &run.flow)).or(museum.queued.last()),
    );
    let wanted = match carried {
        Some(Firearm::Pistol) => Wears::parse(SIDEARM),
        Some(Firearm::Rifle) => Wears::outfit(ARMS),
        None => Wears::default(),
    };
    let dressed = match wears {
        Some(wears) => *wears == wanted && clothed,
        None => carried.is_none(),
    };
    if wears.map_or(carried.is_some(), |wears| *wears != wanted) {
        commands.entity(entity).insert(wanted);
    }
    if museum.flow.is_none() && (museum.pelvis.is_none() || *settled < STEADY) {
        return;
    }
    let headless = crate::base::dev::set("RENTEARTH_MUSEUM_FLOW");
    if museum.flow.is_none() {
        let Some(flow) = museum.queued.pop() else {
            return;
        };
        let lacks = flow.lacks(|name| museum.shelves.iter().any(|shelf| shelf.name == name));
        if lacks.is_empty() {
            museum.flow = Some(Running::new(flow));
        } else {
            let waits = waiting_on(&lacks);
            if headless {
                println!("museum flow {}: {waits}", flow.name);
            }
            museum.tally.waiting += 1;
            museum.found = Some((flow.name, vec![waits]));
            if headless && museum.queued.is_empty() {
                museum.tally.close("flows");
            }
            return;
        }
    }
    let dt = time.delta_secs() * PACES[museum.pace];
    let high = museum.high;
    let centre = museum.centre;
    let Some(running) = museum.flow.as_mut() else {
        return;
    };
    let cast = default_cast();
    let mut late = false;
    if running.t == 0.0 {
        let in_hand = weapon.as_ref().map(|weapon| weapon.firearm);
        let mut ready = museum.pelvis.is_some() && dressed && in_hand == carried;
        // A pair's waits for the other, posed on its mark.
        let mark = running
            .flow
            .pair()
            .and_then(melee::named)
            .and_then(|mv| melee::lined_up(&models, cast, mv, centre, Figure::default().yaw));
        if let Some((_, _, at, yaw)) = mark {
            let standing = Figure { yaw, ..default() };
            match partner.single_mut() {
                Ok((_, mut figure, mut place)) => {
                    *figure = standing;
                    place.translation = at;
                }
                Err(_) if museum.partner.is_none() => {
                    museum.partner = Some(
                        commands
                            .spawn((
                                Piece,
                                Partner,
                                crate::actors::foot::Unfooted,
                                crate::actors::model::OwnClock,
                                standing,
                                Transform::from_translation(at),
                            ))
                            .id(),
                    );
                }
                Err(_) => {}
            }
        }
        ready &= running.flow.pair().is_none() || museum.partner_pelvis.is_some();
        if !ready {
            late = running.late(std::time::Instant::now(), time.delta_secs());
            if !late {
                return;
            }
        }
        place.translation = centre;
        if let Some(weapon) = weapon.as_mut() {
            weapon.drawn = false;
        }
        if let Some(mut worn) = worn {
            worn.rewind();
        }
    }
    if !late {
        running.advance(&mut figure, weapon.as_mut().map(|w| &mut w.drawn), dt, high);
        museum.at = running.t;
        if let Ok((other, mut theirs, there)) = partner.single_mut() {
            flows::tick(&mut theirs, dt);
            if let Some(mv) = running.paired.take().and_then(melee::named) {
                melee::grapple(
                    &mut commands,
                    &models,
                    mv,
                    (entity, place.translation, figure.yaw, cast),
                    (other, there.translation, theirs.yaw, cast),
                );
            }
        }
        if !running.done() {
            return;
        }
        running.end(museum.ended.map_or(0.0, |(_, off)| off));
    }
    if let Some(other) = museum.partner.take() {
        commands.entity(other).try_despawn();
        museum.partner_pelvis = None;
    }
    let name = running.flow.name.clone();
    let mut failed = running.checks.failed.clone();
    failed.extend(
        running
            .partner
            .failed
            .iter()
            .map(|failure| format!("the other: {failure}")),
    );
    let again = running.flow.clone();
    if headless {
        match failed.is_empty() {
            true => println!("museum flow {name}: ok"),
            false => {
                for failure in &failed {
                    println!("museum flow {name}: {failure}");
                }
            }
        }
    }
    museum.tally.run += 1;
    museum.tally.flagged += usize::from(!failed.is_empty());
    museum.found = Some((name, failed));
    museum.flow = crate::base::dev::get("RENTEARTH_MUSEUM_TRY").map(|_| Running::new(again));
    if headless && museum.queued.is_empty() {
        museum.tally.close("flows");
    }
}

/// The weapon the figure is dressed to carry: what its flow holds, or the
/// rifle where that is asked for.
fn carries(asked: bool, flow: Option<&Flow>) -> Option<Firearm> {
    (flow.filter(|flow| flow.armed))
        .map(|flow| flow.held)
        .or(asked.then_some(Firearm::Rifle))
}

/// What a headless run found, said in its last line and told by how the game
/// ends: a run that says none did not finish.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Tally {
    run: usize,
    flagged: usize,
    waiting: usize,
}

impl Tally {
    /// A preview bake is the one being judged, and waits on nothing; a run
    /// that found nothing to run or wait for has judged nothing.
    fn passed(&self, previewed: bool) -> bool {
        let waits = !previewed && self.waiting > 0;
        self.flagged == 0 && (waits || (self.run > 0 && self.waiting == 0))
    }

    fn told(&self, of: &str) -> String {
        let Self {
            run,
            flagged,
            waiting,
        } = self;
        match (run, flagged, waiting) {
            (0, 0, 1..) => {
                format!("museum {of}: 0 run, {waiting} waiting on the bake: nothing judged")
            }
            _ => {
                format!("museum {of}: {run} run, {flagged} flagged, {waiting} waiting on the bake")
            }
        }
    }

    /// Said, and the game ended there and then: closing its window, winit
    /// can wait for ever on the render thread to let the window go.
    fn close(&self, of: &str) -> ! {
        println!("{}", self.told(of));
        let passed = self.passed(crate::actors::model::previewed());
        std::process::exit(i32::from(!passed))
    }
}

fn waiting_on(lacks: &[impl AsRef<str>]) -> String {
    let lacks: Vec<&str> = lacks.iter().map(AsRef::as_ref).collect();
    format!("waits on the bake: no {}", lacks.join(", "))
}

/// The body watched as it plays: its pelvis found under the figure, and how
/// low it goes and where it ends.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn watch(
    time: Res<Time<Real>>,
    mut museum: ResMut<Museum>,
    models: Res<Models>,
    shown: Query<
        (
            Entity,
            &GlobalTransform,
            &Figure,
            Option<&Weapon>,
            Option<&Pair>,
        ),
        With<Shown>,
    >,
    partner: Query<(Entity, &Figure, Option<&Pair>), With<Partner>>,
    names: Query<(Entity, &Name)>,
    parents: Query<&ChildOf>,
    places: Query<&GlobalTransform>,
) {
    let Ok((figure, at, state, weapon, pair)) = shown.single() else {
        return;
    };
    let pelvis_of = |figure: Entity| {
        names
            .iter()
            .filter(|(_, name)| name.as_str() == "pelvis")
            .map(|(entity, _)| entity)
            .find(|&entity| parents.iter_ancestors(entity).any(|up| up == figure))
    };
    // Found again once dressing has made the skeleton anew.
    if museum.pelvis.is_some_and(|pelvis| !places.contains(pelvis)) {
        museum.pelvis = None;
    }
    if museum.pelvis.is_none() {
        museum.pelvis = pelvis_of(figure);
    }
    let other = partner.single().ok();
    if museum
        .partner_pelvis
        .is_some_and(|pelvis| !places.contains(pelvis))
        || other.is_none()
    {
        museum.partner_pelvis = None;
    }
    if museum.partner_pelvis.is_none() {
        museum.partner_pelvis = other.and_then(|(entity, ..)| pelvis_of(entity));
    }
    if let Some(there) = museum.partner_pelvis.and_then(|p| places.get(p).ok()) {
        museum.partner_at = there.translation();
        museum.partner_high = there.translation().y - museum.centre.y;
    }
    let Some(pelvis) = museum.pelvis.and_then(|p| places.get(p).ok()) else {
        return;
    };
    let off = pelvis.translation() - at.translation();
    let over = Vec3::new(
        pelvis.translation().x,
        museum.centre.y,
        pelvis.translation().z,
    );
    museum.focus = museum.focus.lerp(over, 0.08);
    let high = pelvis.translation().y - museum.centre.y;
    museum.high = high;
    museum.pelvis_at = pelvis.translation();
    let dt = time.delta_secs() * PACES[museum.pace];
    let apart = match (pair, other.and_then(|(_, _, pair)| pair)) {
        (Some(by), Some(on)) if by.by => out_of_line(&models, by, on, state.yaw).map(|authored| {
            (museum.partner_at - pelvis.translation())
                .xz()
                .distance(authored)
        }),
        _ => None,
    };
    let (partner_at, partner_high) = (museum.partner_at, museum.partner_high);
    let partnered = museum.partner_pelvis.is_some();
    if let Some(running) = museum.flow.as_mut() {
        let t = running.t;
        running
            .checks
            .frame(t, dt, pelvis.translation(), high, state);
        running.checks.lain(t, high, state);
        running.checks.apart(t, apart);
        if let Some(weapon) = weapon {
            running.checks.weapon(t, weapon.gauged);
        }
        if let Some((_, theirs, _)) = other.filter(|_| partnered && running.flow.pair().is_some()) {
            running
                .partner
                .frame(t, dt, partner_at, partner_high, theirs);
            running.partner.lain(t, partner_high, theirs);
        }
    }
    museum.lowest = museum.lowest.min(high);
    let ending = museum
        .current()
        .is_some_and(|s| museum.at >= s.length - 0.05);
    if ending || museum.flow.is_some() {
        museum.ended = Some((high, off.xz().length()));
    }
}

/// Where the sample has the one a move is done to from the one doing it, on
/// the ground of the world, while both are still in their sequences: the
/// one doing it facing `yaw`.
fn out_of_line(models: &Models, by: &Pair, on: &Pair, yaw: f32) -> Option<Vec2> {
    let cast = default_cast();
    let (doing, done) = (
        models.gripping(cast, by.clip)?,
        models.gripping(cast, on.clip)?,
    );
    let into = by.into;
    let ends = doing.length.min(done.length).min(match done.falls {
        true => done.lands,
        false => done.length,
    });
    if into >= ends {
        return None;
    }
    let (a, v) = (
        models.carried(cast, by.clip, into)?,
        models.carried(cast, on.clip, into)?,
    );
    let turn = Quat::from_rotation_y(yaw - a.turn + FACING);
    Some((turn * Vec3::new(v.at.x - a.at.x, 0.0, v.at.y - a.at.y)).xz())
}

/// `RENTEARTH_MUSEUM_SHOTS=<seconds,...>`: a frame saved at each of those
/// seconds into a flow, named for the flow and the second beside
/// `RENTEARTH_SHOT`.
fn shots(
    mut commands: Commands,
    time: Res<Time<Real>>,
    museum: Res<Museum>,
    eye: Query<&RenderTarget, With<Eye>>,
) {
    let (Some(running), Some(whole)) = (&museum.flow, crate::base::dev::get("RENTEARTH_SHOT"))
    else {
        return;
    };
    let dt = time.delta_secs() * PACES[museum.pace];
    for at in crate::base::dev::list::<f32>("RENTEARTH_MUSEUM_SHOTS") {
        if !(running.t - dt..running.t).contains(&at) {
            continue;
        }
        let (stem, ext) = whole.rsplit_once('.').unwrap_or((whole, "png"));
        let shot = match eye.single() {
            Ok(RenderTarget::Image(canvas)) => Screenshot::image(canvas.handle.clone()),
            _ => Screenshot::primary_window(),
        };
        commands.spawn(shot).observe(save_to_disk(format!(
            "{stem}-{}-{at:05.2}.{ext}",
            running.flow.name
        )));
    }
}

/// The shelf toured: each sequence chosen, played once through at its own
/// pace, checked as it plays and as it ends, a line said for each fault,
/// and the run ended once the last is done.
/// Longer than any sequence on the shelf at the tour's pace.
const NEVER_ENDS: f32 = 60.0;

#[derive(Default)]
struct Tour {
    left: Vec<String>,
    /// The sequence the tour put up; the museum may have chosen it before the tour began.
    on: Option<String>,
    checks: Checks,
    t: f32,
    /// `t` with each frame held to 0.1 s, so one long hitch cannot read as a stall.
    steady: f32,
    tally: Tally,
}

fn tour(time: Res<Time<Real>>, mut museum: ResMut<Museum>) {
    let museum = &mut *museum;
    if museum.pelvis.is_none() {
        return;
    }
    let from = museum
        .current()
        .and_then(|shelf| shelf.pack.clone())
        .map_or(String::new(), |pack| format!(" ({pack})"));
    let Some(tour) = museum.tour.as_mut() else {
        return;
    };
    let Some(name) = tour.left.last().cloned() else {
        tour.tally.close("shelf");
    };
    if tour.on.as_ref() != Some(&name) {
        tour.on = Some(name.clone());
        tour.checks = Checks::default();
        tour.t = 0.0;
        tour.steady = 0.0;
        museum.choose(Some(name.clone()));
        museum.playing = true;
        museum.looped = false;
        museum.pace = 3;
        museum.carried = name.contains("death");
        return;
    }
    let dt = time.delta_secs();
    tour.t += dt;
    tour.steady += dt.min(0.1);
    tour.checks.frame(
        tour.t,
        dt,
        museum.pelvis_at,
        museum.high,
        &Figure::default(),
    );
    let stuck = tour.steady > NEVER_ENDS;
    if museum.playing && !stuck {
        return;
    }
    if stuck {
        tour.checks
            .failed
            .push(format!("still playing after {NEVER_ENDS} s"));
    }
    tour.checks.ended(tour.t, &name, museum.high);
    tour.tally.run += 1;
    if tour.checks.failed.is_empty() {
        println!("museum shelf {name}{from}: ok");
    } else {
        tour.tally.flagged += 1;
        for failure in &tour.checks.failed {
            println!("museum shelf {name}{from}: {failure}");
        }
    }
    tour.left.pop();
}

/// The chains run: each sequence played once through, crossed into the next
/// over [`flows::JOIN`], the body checked all along; a line said for each
/// fault, and the run ended after the last chain.
#[derive(Default)]
struct ChainRun {
    chains: Vec<(String, Vec<String>)>,
    index: usize,
    /// Chains left and index of the sequence put up, so a clip twice running is put up twice.
    on: Option<(usize, usize)>,
    t: f32,
    since_join: f32,
    checks: Checks,
    tally: Tally,
}

fn chain(time: Res<Time<Real>>, mut museum: ResMut<Museum>) {
    let museum = &mut *museum;
    if museum.pelvis.is_none() {
        return;
    }
    let known: std::collections::HashSet<String> =
        museum.shelves.iter().map(|s| s.name.clone()).collect();
    let length = museum.current().map_or(0.0, |shelf| shelf.length);
    let Some(run) = museum.chain.as_mut() else {
        return;
    };
    let Some((name, clips)) = run.chains.last().cloned() else {
        run.tally.close("chains");
    };
    let missing: Vec<&String> = clips.iter().filter(|clip| !known.contains(*clip)).collect();
    if !missing.is_empty() {
        println!("museum chain {name}: {}", waiting_on(&missing));
        run.tally.waiting += 1;
        run.chains.pop();
        return;
    }
    let clip = clips[run.index].clone();
    let here = (run.chains.len(), run.index);
    if run.on != Some(here) {
        run.on = Some(here);
        if run.index == 0 {
            run.checks = Checks::default();
            run.t = 0.0;
            museum.from = None;
        }
        run.since_join = 0.0;
        museum.choose(Some(clip));
        museum.playing = true;
        museum.looped = false;
        museum.pace = 3;
        museum.carried = false;
        return;
    }
    let dt = time.delta_secs();
    run.t += dt;
    run.since_join += dt;
    museum.from = museum
        .from
        .take()
        .map(|(before, at, _)| (before, at, 1.0 - run.since_join / flows::JOIN))
        .filter(|(.., weight)| *weight > 0.0);
    run.checks
        .frame(run.t, dt, museum.pelvis_at, museum.high, &Figure::default());
    if museum.playing {
        return;
    }
    if run.index + 1 < clips.len() {
        museum.from = Some((clips[run.index].clone(), length, 1.0));
        run.index += 1;
        return;
    }
    run.tally.run += 1;
    if !run.checks.failed.is_empty() {
        run.tally.flagged += 1;
        for failure in &run.checks.failed {
            println!("museum chain {name}: {failure}");
        }
    } else {
        println!("museum chain {name}: ok");
    }
    run.chains.pop();
    run.index = 0;
    museum.from = None;
}

/// The shelf drawn again when it changes.
fn shelf(
    mut commands: Commands,
    mut museum: ResMut<Museum>,
    list: Query<Entity, With<ShelfList>>,
    children: Query<&Children>,
    mut filter: Query<&mut Text, With<FilterLine>>,
) {
    if museum.shelf_shown || museum.shelves.is_empty() {
        return;
    }
    museum.shelf_shown = true;
    let Ok(list) = list.single() else {
        return;
    };
    for child in children.iter_descendants(list).collect::<Vec<_>>() {
        commands.entity(child).try_despawn();
    }
    let shown = museum.shown();
    if let Ok(mut line) = filter.single_mut() {
        line.0 = match museum.filter.is_empty() {
            true => format!("{} sequences; type to filter", shown.len()),
            false => format!(
                "\"{}\": {} of {}",
                museum.filter,
                shown.len(),
                museum.shelves.len()
            ),
        };
    }
    let names: Vec<String> = shown
        .iter()
        .skip(museum.scroll)
        .take(ROWS)
        .map(|s| s.name.clone())
        .collect();
    for name in names {
        let face = commands
            .spawn((
                Do::Choose(name.clone()),
                Hovered::default(),
                Node {
                    height: ui::px(22.0),
                    padding: UiRect::horizontal(ui::px(6.0)),
                    align_items: AlignItems::Center,
                    border_radius: BorderRadius::all(ui::px(2.0)),
                    ..default()
                },
                BackgroundColor(match museum.chosen.as_ref() == Some(&name) {
                    true => CHOSEN,
                    false => BUTTON,
                }),
                ChildOf(list),
            ))
            .id();
        commands.spawn((
            ui::text(&name, 13.0, ui::INK),
            Pickable::IGNORE,
            ChildOf(face),
        ));
    }
}

/// The chosen sequence's measures and trials, and the clock and the body's
/// readings each frame.
#[allow(clippy::too_many_arguments)]
fn label(
    mut commands: Commands,
    mut museum: ResMut<Museum>,
    info: Query<Entity, With<InfoPanel>>,
    children: Query<&Children>,
    mut clock: Query<&mut Text, (With<ClockLine>, Without<BodyLine>)>,
    mut body: Query<&mut Text, (With<BodyLine>, Without<ClockLine>)>,
    mut fill: Query<&mut Node, With<TimelineFill>>,
) {
    let current = museum.current().cloned();
    let length = current.as_ref().map_or(1.0, |s| s.length);
    if let Ok(mut text) = clock.single_mut() {
        text.0 = format!(
            "{:.2} / {:.2} s  {}x{}{}",
            museum.at.min(length),
            length,
            PACES[museum.pace],
            if museum.looped { "  loop" } else { "" },
            if museum.carried { "  carried" } else { "" },
        );
    }
    if let Ok(mut node) = fill.single_mut() {
        node.width = Val::Percent((museum.at / length.max(0.01)).clamp(0.0, 1.0) * 100.0);
    }
    if let Ok(mut text) = body.single_mut() {
        let dying = current.as_ref().is_some_and(|s| s.name.contains("death"));
        text.0 = match (&museum.flow, &museum.found) {
            (Some(running), _) => format!(
                "flow {}: {:.1} / {:.1} s, {} found",
                running.flow.name,
                running.t,
                running.flow.lasts,
                running.checks.failed.len()
            ),
            (None, Some((name, failed))) if failed.is_empty() => format!("flow {name}: ok"),
            (None, Some((name, failed))) => format!("flow {name}: {}", failed.join("; ")),
            _ => String::new(),
        };
        if museum.flow.is_some() || museum.found.is_some() {
            return;
        }
        text.0 = match (museum.ended, museum.lowest) {
            (Some((high, off)), lowest) if lowest < f32::MAX => {
                let mut said = format!(
                    "pelvis {high:.2} m up, {off:.2} m off its place; lowest {lowest:.2} m"
                );
                if dying && museum.flow.is_none() && high > LAIN {
                    said.push_str("  - ENDS STANDING");
                }
                if off > STRAYS && !(museum.carried && museum.flow.is_none()) {
                    said.push_str("  - BODY LEAVES ITS PLACE");
                }
                said
            }
            _ => String::new(),
        };
    }
    if museum.info_shown {
        return;
    }
    museum.info_shown = true;
    let Ok(info) = info.single() else {
        return;
    };
    for child in children.iter_descendants(info).collect::<Vec<_>>() {
        commands.entity(child).try_despawn();
    }
    let Some(shelf) = current else {
        return;
    };
    let mut line = |words: String, colour: Color, size: f32| {
        commands.spawn((ui::text(&words, size, colour), ChildOf(info)));
    };
    line(shelf.name.clone(), ui::INK, 17.0);
    line(
        match &shelf.pack {
            Some(pack) => format!("{:.2} s long, in the {pack} pack", shelf.length),
            None => format!("{:.2} s long", shelf.length),
        },
        ui::FAINT,
        13.0,
    );
    if shelf.speed > 0.0 {
        line(format!("covers {:.2} m/s", shelf.speed), ui::FAINT, 13.0);
    }
    if let Some(carried) = shelf.carried {
        line(
            format!(
                "falls {:.2} m ({:.2}, {:.2})",
                carried.length(),
                carried.x,
                carried.y
            ),
            ui::FAINT,
            13.0,
        );
    }
    if let Some([from, to]) = shelf.heading {
        line(
            format!("lies {from:.0} deg to {to:.0} deg"),
            ui::FAINT,
            13.0,
        );
    }
    if shelf.name.starts_with("rifle_") && shelf.held.1 > 0.0 {
        line(
            format!(
                "left hand on weapon {:.0}-{:.0}%",
                shelf.held.0 * 100.0,
                shelf.held.1 * 100.0
            ),
            ui::FAINT,
            13.0,
        );
    }
    if shelf.swung.abs() > 0.5 {
        line(
            format!("weapon swung {:.1} deg", shelf.swung),
            ui::FAINT,
            13.0,
        );
    }
    for warning in warnings(&shelf) {
        line(warning, ui::WARN, 13.0);
    }
    line("Try in play".into(), ui::INK, 15.0);
    let row = |commands: &mut Commands| {
        commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: ui::px(4.0),
                    row_gap: ui::px(4.0),
                    ..default()
                },
                ChildOf(info),
            ))
            .id()
    };
    use std::f32::consts::{FRAC_PI_2, PI};
    let hits = row(&mut commands);
    for (words, from) in [
        ("Hit front", 0.0),
        ("back", PI),
        ("left", FRAC_PI_2),
        ("right", -FRAC_PI_2),
    ] {
        button(
            &mut commands,
            hits,
            Do::Run(Flow::hit(from, false)),
            words,
            40.0,
        );
    }
    let hard = row(&mut commands);
    button(
        &mut commands,
        hard,
        Do::Run(Flow::hit(0.0, true)),
        "Hard hit",
        40.0,
    );
    button(
        &mut commands,
        hard,
        Do::Run(Flow::down(0.0)),
        "Down from front",
        40.0,
    );
    button(
        &mut commands,
        hard,
        Do::Run(Flow::down(PI)),
        "from back",
        40.0,
    );
    let knocks = row(&mut commands);
    for (words, from) in [
        ("Knock front", 0.0),
        ("back", PI),
        ("left", FRAC_PI_2),
        ("right", -FRAC_PI_2),
    ] {
        button(
            &mut commands,
            knocks,
            Do::Run(Flow::knock(from)),
            words,
            40.0,
        );
    }
    let floors = row(&mut commands);
    for (words, from) in [("Floor front", 0.0), ("back", PI), ("side", FRAC_PI_2)] {
        button(
            &mut commands,
            floors,
            Do::Run(Flow::floor(from)),
            words,
            40.0,
        );
    }
    button(
        &mut commands,
        floors,
        Do::Run(Flow::stun(STUNNED)),
        "Stun",
        40.0,
    );
    commands.spawn((ui::text("Flows", 15.0, ui::INK), ChildOf(info)));
    let named = row(&mut commands);
    for flow in flows::all() {
        let name = flow.name.clone();
        button(&mut commands, named, Do::Run(flow), &name, 40.0);
    }
    if museum.carriages.is_empty() {
        return;
    }
    commands.spawn((ui::text("Carriage", 15.0, ui::INK), ChildOf(info)));
    let borne = row(&mut commands);
    button(&mut commands, borne, Do::Bear(None), "own", 40.0);
    for name in &museum.carriages {
        button(
            &mut commands,
            borne,
            Do::Bear(Some(name.clone())),
            name,
            40.0,
        );
    }
}

/// What looks wrong in what the bake measured.
fn warnings(shelf: &Shelf) -> Vec<String> {
    let mut said = Vec::new();
    if shelf.name.contains("death") && shelf.carried.is_none() {
        said.push("a death with no fall measured: rebake".into());
    }
    if shelf.length <= 0.05 {
        said.push("hardly any length".into());
    }
    said
}

fn look(museum: Res<Museum>, mut eye: Query<&mut Transform, With<Eye>>) {
    let Ok(mut eye) = eye.single_mut() else {
        return;
    };
    let focus = museum.focus + Vec3::Y * CHEST;
    let turn = Quat::from_rotation_y(museum.yaw) * Quat::from_rotation_x(-museum.pitch);
    eye.translation = focus + turn * Vec3::Z * museum.distance;
    eye.look_at(focus, Vec3::Y);
}

fn light_up(
    museum: Res<Museum>,
    mut faces: Query<(
        &Do,
        &Hovered,
        &mut BackgroundColor,
        Option<&mut BorderColor>,
    )>,
) {
    for (act, hovered, mut fill, edge) in &mut faces {
        let chosen = matches!(act, Do::Choose(name) if museum.chosen.as_ref() == Some(name))
            || matches!(act, Do::Play if museum.playing)
            || matches!(act, Do::Loop if museum.looped)
            || matches!(act, Do::Carry if museum.carried)
            || matches!(act, Do::Arm if museum.armed)
            || matches!(act, Do::Bear(name) if *name == museum.carriage);
        let colour = match (chosen, hovered.get()) {
            (true, _) => CHOSEN,
            (false, true) => LIT,
            _ => BUTTON,
        };
        if fill.0 != colour {
            fill.0 = colour;
        }
        if let Some(mut edge) = edge {
            let wanted = BorderColor::all(if hovered.get() { ACCENT } else { ui::EDGE });
            if *edge != wanted {
                *edge = wanted;
            }
        }
    }
}

fn clicked(
    mut click: On<PointerClick>,
    acts: Query<&Do>,
    timeline: Query<(), With<Timeline>>,
    mut museum: ResMut<Museum>,
    came: Res<Came>,
    mut next: ResMut<NextState<Screen>>,
) {
    let target = click.event_target();
    if timeline.contains(target) {
        click.propagate(false);
        let along = click
            .hit
            .position
            .map_or(0.0, |p| p.x + 0.5)
            .clamp(0.0, 1.0);
        let length = museum.current().map_or(0.0, |s| s.length);
        museum.flow = None;
        museum.playing = false;
        museum.at = along * length;
        return;
    }
    let Ok(act) = acts.get(target) else {
        return;
    };
    click.propagate(false);
    match act.clone() {
        Do::Choose(name) => {
            museum.choose(Some(name));
            museum.shelf_shown = false;
        }
        Do::Play => {
            museum.flow = None;
            if !museum.playing && museum.current().is_some_and(|s| museum.at >= s.length) {
                museum.at = 0.0;
            }
            museum.playing = !museum.playing;
        }
        Do::Back => {
            museum.flow = None;
            museum.at = 0.0;
        }
        Do::Forward => {
            museum.flow = None;
            museum.at = museum.current().map_or(0.0, |s| s.length);
            museum.playing = false;
        }
        Do::Slower => museum.pace = museum.pace.saturating_sub(1),
        Do::Faster => museum.pace = (museum.pace + 1).min(PACES.len() - 1),
        Do::Loop => museum.looped = !museum.looped,
        Do::Carry => museum.carried = !museum.carried,
        Do::Arm => museum.armed = !museum.armed,
        Do::Leave => next.set(came.0),
        Do::Run(flow) => {
            museum.flow = None;
            museum.queued = vec![flow];
            museum.found = None;
            museum.lowest = f32::MAX;
            museum.ended = None;
        }
        Do::Bear(name) => {
            museum.carriage = name;
            museum.flow = Some(Running::new(Flow::paces()));
            museum.found = None;
            museum.lowest = f32::MAX;
            museum.ended = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shelf(name: &str) -> Shelf {
        Shelf {
            name: name.into(),
            length: 1.0,
            speed: 0.0,
            carried: None,
            heading: None,
            held: (0.0, 0.0),
            swung: 0.0,
            pack: None,
        }
    }

    #[test]
    fn what_waits_on_the_bake_fails_only_a_preview_of_it() {
        let waiting = Tally {
            run: 12,
            flagged: 0,
            waiting: 4,
        };
        assert!(waiting.passed(false) && !waiting.passed(true));
        let flagged = Tally {
            flagged: 1,
            ..waiting
        };
        assert!(!flagged.passed(false) && !flagged.passed(true));
        assert_eq!(
            waiting_on(&["getup_from_b", "getup_from_f"]),
            "waits on the bake: no getup_from_b, getup_from_f"
        );
    }

    #[test]
    fn a_run_of_nothing_passes_only_where_it_waits_on_the_committed_bake() {
        let skipped = Tally {
            waiting: 4,
            ..default()
        };
        assert!(skipped.passed(false), "the committed bake has no packs");
        assert!(!skipped.passed(true));
        assert_eq!(
            skipped.told("chains"),
            "museum chains: 0 run, 4 waiting on the bake: nothing judged"
        );
        assert!(!Tally::default().passed(false) && !Tally::default().passed(true));
    }

    #[test]
    fn an_unarmed_flow_is_carried_into_by_what_is_asked_for() {
        let hit = flows::named("hit.sides").unwrap();
        let pistol = flows::named("pistol.toss").unwrap();
        assert_eq!(carries(true, Some(&hit)), Some(Firearm::Rifle));
        assert_eq!(carries(false, Some(&hit)), None);
        assert_eq!(carries(true, Some(&pistol)), Some(Firearm::Pistol));
        assert_eq!(carries(false, None), None);
    }

    #[test]
    fn the_shelf_is_filtered_by_every_word_typed() {
        let museum = Museum {
            shelves: ["rifle_hit_f_1", "rifle_hit_b_1", "rifle_death", "walk"]
                .map(shelf)
                .to_vec(),
            filter: "hit b".into(),
            ..default()
        };
        let shown: Vec<_> = museum.shown().iter().map(|s| s.name.as_str()).collect();
        assert_eq!(shown, ["rifle_hit_b_1"]);
    }

    #[test]
    fn choosing_along_the_shelf_wraps_round() {
        let mut museum = Museum {
            shelves: ["a", "b", "c"].map(shelf).to_vec(),
            ..default()
        };
        museum.choose(Some("c".into()));
        museum.step_choice(1);
        assert_eq!(museum.chosen.as_deref(), Some("a"));
        museum.step_choice(-1);
        assert_eq!(museum.chosen.as_deref(), Some("c"));
    }

    #[test]
    fn a_death_the_bake_did_not_measure_is_called_out() {
        assert!(!warnings(&shelf("rifle_death")).is_empty());
        assert!(warnings(&shelf("walk")).is_empty());
    }
}
