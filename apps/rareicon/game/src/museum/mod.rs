//! Every drawing in the game on a plinth, drawn by the code that draws it in
//! the world.
//!
//! A wing is one row of plinths. Each wing's module spawns its exhibits at
//! [`plinth`] on entering the museum, marks each with [`Exhibit`] and
//! [`Shown`], and drives what it drew from [`Shown`] every frame; the cameras
//! and the panel only ever write [`Shown`]. Everything spawned carries [`Hall`]
//! and goes when the museum does.

use bevy::prelude::*;
use std::ops::DerefMut;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use crate::actor::camera::CameraAnchor;
use crate::front::Way;
use crate::i18n::keys::museum;
use crate::input::Bindings;

pub mod camera;
pub mod panel;
pub mod report;
#[cfg(feature = "dev")]
pub mod respawn;
pub mod wing;

/// South of every town, so none of the world's standing things are in it.
pub const CENTRE: Vec2 = Vec2::new(0.0, -65_536.0);

/// Everything the museum spawns, taken down with it.
#[derive(Component, Default)]
pub struct Hall;

/// A part of an exhibit spawned beside it rather than under it.
#[derive(Component)]
#[cfg_attr(
    not(feature = "dev"),
    expect(dead_code, reason = "read when a dev build raises it again")
)]
pub struct Beside(pub Entity);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Wing {
    People,
    Attire,
    Beasts,
    Minions,
    Spells,
    Goods,
    Relics,
    Grove,
    Flora,
    Builds,
    Carts,
    Ground,
}

impl Wing {
    /// North to south, the order the hall is walked in.
    pub const ALL: [Wing; 12] = [
        Wing::People,
        Wing::Attire,
        Wing::Beasts,
        Wing::Minions,
        Wing::Spells,
        Wing::Goods,
        Wing::Relics,
        Wing::Grove,
        Wing::Flora,
        Wing::Builds,
        Wing::Carts,
        Wing::Ground,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Wing::People => museum::PEOPLE,
            Wing::Attire => museum::ATTIRE,
            Wing::Beasts => museum::BEASTS,
            Wing::Minions => museum::MINIONS,
            Wing::Spells => museum::SPELLS,
            Wing::Goods => museum::GOODS,
            Wing::Relics => museum::RELICS,
            Wing::Grove => museum::GROVE,
            Wing::Flora => museum::FLORA,
            Wing::Builds => museum::BUILDS,
            Wing::Carts => museum::CARTS,
            Wing::Ground => museum::GROUND,
        }
    }

    /// World units from one plinth's centre to the next, and the row's depth:
    /// each as large as the largest thing the wing shows, with room between.
    pub fn spacing(self) -> Vec2 {
        match self {
            Wing::People | Wing::Attire => Vec2::new(96.0, 160.0),
            Wing::Beasts => Vec2::new(384.0, 448.0),
            Wing::Minions => Vec2::new(192.0, 256.0),
            Wing::Spells => Vec2::new(160.0, 224.0),
            Wing::Goods | Wing::Relics => Vec2::new(48.0, 96.0),
            Wing::Grove => Vec2::new(256.0, 448.0),
            Wing::Flora => Vec2::new(64.0, 128.0),
            Wing::Builds => Vec2::new(640.0, 768.0),
            Wing::Carts => Vec2::new(320.0, 320.0),
            Wing::Ground => Vec2::new(256.0, 320.0),
        }
    }

    /// The feet of the row's first plinth; rows go down the screen.
    pub fn origin(self) -> Vec2 {
        let before: f32 = Wing::ALL
            .iter()
            .take_while(|wing| **wing != self)
            .map(|wing| wing.spacing().y)
            .sum();
        // Near the foot of its band: what a row shows rises up the screen,
        // and with its feet at the top a grove's crowns stood in the goods.
        CENTRE + down() * (before + self.spacing().y * FEET)
    }
}

const FEET: f32 = 0.85;

/// Along the screen rather than the ground: the camera is isometric, and a
/// row laid along the ground ran across the screen into the next wing.
fn across() -> Vec2 {
    crate::actor::camera::from_screen(Vec2::X).normalize_or_zero()
}

fn down() -> Vec2 {
    crate::actor::camera::from_screen(Vec2::NEG_Y).normalize_or_zero()
}

/// Where the `n`th exhibit of `wing` stands: its feet, left to right on the
/// screen.
pub fn plinth(wing: Wing, n: usize) -> Vec2 {
    wing.origin() + across() * wing.spacing().x * n as f32
}

/// The root of one exhibit, at its plinth.
#[derive(Component, Debug, Clone)]
pub struct Exhibit {
    pub wing: Wing,
    pub n: usize,
    /// As a player would call it.
    pub name: String,
    /// The row or table entry it is drawn from, for a report to name.
    pub slug: String,
    /// The sheet or source it is drawn from, empty when it is painted in code.
    pub sheet: String,
}

/// What an exhibit's panel says of it beyond its name and source: lines a
/// wing has more to say about, such as where a relic is found and whose art
/// it is.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct Notes(pub Vec<Note>);

#[derive(Debug, Clone, PartialEq)]
pub enum Note {
    /// A catalog key, said in the player's language as the panel paints.
    Worded(String),
    /// A catalog line with its `{{blanks}}` filled from data.
    Filled(String, Vec<(&'static str, String)>),
    /// Data, said as it is in every language.
    Said(String),
}

/// A control the panel can turn that is not a facing or a clip: a season, a
/// growth stage, a pose layer.
#[derive(Debug, Clone, PartialEq)]
pub struct Knob {
    pub name: String,
    pub options: Vec<String>,
    pub at: usize,
}

/// How an exhibit is being shown. The cameras and the panel write it; the
/// wing that drew the exhibit reads it and makes its drawing match.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Shown {
    /// Index into the exhibit's own facings, in the order its art is drawn.
    pub facing: u8,
    /// How many facings it was drawn with; 1 when it has none.
    pub facings: u8,
    /// Index into `clips`.
    pub clip: usize,
    /// Its animations by name; empty for a still.
    pub clips: Vec<String>,
    /// 1 is the game's own pace.
    pub speed: f32,
    pub paused: bool,
    /// Frames to step forward while paused, spent by the wing as it steps.
    pub step: u32,
    /// Turning through the facings on its own.
    pub spinning: bool,
    pub knobs: Vec<Knob>,
}

impl Default for Shown {
    fn default() -> Self {
        Shown {
            facing: 0,
            facings: 1,
            clip: 0,
            clips: Vec::new(),
            speed: 1.0,
            paused: false,
            step: 0,
            spinning: false,
            knobs: Vec::new(),
        }
    }
}

impl Shown {
    pub fn still() -> Self {
        Shown::default()
    }

    pub fn turning(facings: u8, clips: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Shown {
            facings: facings.max(1),
            clips: clips.into_iter().map(Into::into).collect(),
            ..Shown::default()
        }
    }

    pub fn turn(&mut self, by: i32) {
        let of = i32::from(self.facings.max(1));
        self.facing = (i32::from(self.facing) + by).rem_euclid(of) as u8;
    }

    pub fn clip_name(&self) -> Option<&str> {
        self.clips.get(self.clip).map(String::as_str)
    }

    pub fn knob(&self, name: &str) -> Option<usize> {
        self.knobs
            .iter()
            .find(|knob| knob.name == name)
            .map(|knob| knob.at)
    }
}

/// Spinning steps a facing this often, in seconds at speed 1.
pub const SPIN: f32 = 0.6;

/// How far `shown` lets a drawing's clock run this frame: at its speed, not at
/// all while paused, and one `hold` for each frame it is stepped.
pub fn paced(shown: &mut impl DerefMut<Target = Shown>, delta: Duration, hold: f32) -> Duration {
    if !shown.paused {
        return delta.mul_f32(shown.speed.max(0.0));
    }
    if shown.step == 0 {
        return Duration::ZERO;
    }
    shown.step -= 1;
    Duration::from_secs_f32(hold.max(0.0))
}

/// The exhibit the cameras frame and the panel shows.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Focus(pub Option<Entity>);

/// Systems that run only while the museum is open.
pub fn open(way: Option<Res<State<Way>>>) -> bool {
    way.is_some_and(|way| *way.get() == Way::Museum)
}

pub struct MuseumPlugin;

impl Plugin for MuseumPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Focus>()
            .add_systems(
                OnEnter(Way::Museum),
                (raise, put_play_away, shut_panels, || {
                    FLAT.store(true, Relaxed)
                }),
            )
            .add_systems(
                OnExit(Way::Museum),
                (fold, unhush, bring_play_back, || FLAT.store(false, Relaxed)),
            )
            .add_systems(Update, spin.run_if(open))
            .add_systems(
                PostUpdate,
                hush.run_if(open)
                    .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
            )
            .add_plugins((
                camera::MuseumCameraPlugin,
                panel::PanelPlugin,
                report::ReportPlugin,
                wing::WingsPlugin,
            ));
        #[cfg(feature = "dev")]
        app.add_plugins(respawn::RespawnPlugin);
    }
}

/// Set while the museum is up, when no world lies under the hall: worked out
/// cold, the ground down there held the first frame in the hall for seconds.
static FLAT: AtomicBool = AtomicBool::new(false);

/// The height of the hall's floor, in tiles, while the museum is up.
pub fn floor() -> Option<f32> {
    #[cfg(test)]
    if FLAT_HERE.get() {
        return Some(0.0);
    }
    FLAT.load(Relaxed).then_some(0.0)
}

// One thread's, so a test flattening the ground leaves the tests beside it
// on the world's.
#[cfg(test)]
thread_local! {
    static FLAT_HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn put_play_away(bindings: Option<ResMut<Bindings>>) {
    if let Some(mut bindings) = bindings {
        bindings.put_away(true);
    }
}

fn shut_panels(open: Option<ResMut<crate::ui::Open>>) {
    if let Some(mut open) = open {
        open.shut();
    }
}

fn bring_play_back(bindings: Option<ResMut<Bindings>>) {
    if let Some(mut bindings) = bindings {
        bindings.put_away(false);
    }
}

fn raise(mut anchor: Query<&mut CameraAnchor>) {
    info!("in the museum");
    for mut anchor in &mut anchor {
        anchor.0 = plinth(first_wing(), 0);
    }
}

/// `RAREICON_MUSEUM_WING=beasts` opens on that wing, for a picture of it.
pub fn first_wing() -> Wing {
    crate::dev::asked("museum_wing")
        .and_then(|asked| {
            Wing::ALL
                .into_iter()
                .find(|wing| format!("{wing:?}").eq_ignore_ascii_case(asked.trim()))
        })
        .unwrap_or(Wing::ALL[0])
}

fn fold(hall: Query<Entity, With<Hall>>, mut focus: ResMut<Focus>, mut commands: Commands) {
    for entity in &hall {
        commands.entity(entity).despawn();
    }
    *focus = Focus::default();
}

/// Play's interface, and the body waiting at its spawn for play, put away
/// while the museum is up: what each was before, to be put back.
#[derive(Component)]
struct Hushed(Visibility);

/// Every frame, because play's own systems show their pieces again as their
/// state changes.
#[allow(clippy::type_complexity)]
fn hush(
    mut roots: Query<
        (Entity, &mut Visibility, Option<&Hushed>),
        (
            With<Node>,
            Without<ChildOf>,
            Without<bevy::ui::UiTargetCamera>,
            Without<Hall>,
        ),
    >,
    mut bodies: Query<
        (Entity, &mut Visibility, Option<&Hushed>),
        (With<crate::actor::player::Player>, Without<Node>),
    >,
    mut commands: Commands,
) {
    for (root, mut showing, hushed) in roots.iter_mut().chain(bodies.iter_mut()) {
        if hushed.is_none() {
            commands.entity(root).insert(Hushed(*showing));
        }
        showing.set_if_neq(Visibility::Hidden);
    }
}

fn unhush(mut roots: Query<(Entity, &mut Visibility, &Hushed)>, mut commands: Commands) {
    for (root, mut showing, hushed) in &mut roots {
        *showing = hushed.0;
        commands.entity(root).remove::<Hushed>();
    }
}

fn spin(time: Res<Time>, mut shown: Query<&mut Shown>, mut since: Local<f32>) {
    *since += time.delta_secs();
    if *since < SPIN {
        return;
    }
    *since = 0.0;
    for mut shown in &mut shown {
        if shown.spinning && !shown.paused && shown.facings > 1 {
            shown.turn(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_s_keys_do_nothing_while_the_museum_is_up() {
        use crate::input::Action;

        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(Way::Choosing)
            .init_resource::<Bindings>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(OnEnter(Way::Museum), put_play_away)
            .add_systems(OnExit(Way::Museum), bring_play_back);
        let works = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(KeyCode::KeyF);
            let keys = app.world().resource::<ButtonInput<KeyCode>>();
            app.world()
                .resource::<Bindings>()
                .just_pressed(Action::Work, keys)
        };
        let to = |app: &mut App, way: Way| {
            app.world_mut().resource_mut::<NextState<Way>>().set(way);
            app.update();
        };

        to(&mut app, Way::Museum);
        assert!(!works(&mut app), "F is the museum's report key");
        to(&mut app, Way::Alone);
        assert!(works(&mut app));
    }

    #[test]
    fn panels_are_shut_and_their_keys_mute_while_the_museum_is_up() {
        use crate::ui::{Open, Panel};

        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(Way::Choosing)
            .init_resource::<Open>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(OnEnter(Way::Museum), shut_panels)
            .add_systems(Update, crate::ui::toggle_panels.run_if(not(open)));
        let press = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(KeyCode::KeyI);
            app.update();
        };

        app.world_mut().resource_mut::<Open>().toggle(Panel::Bag);
        app.world_mut()
            .resource_mut::<NextState<Way>>()
            .set(Way::Museum);
        app.update();
        assert!(!app.world().resource::<Open>().any());
        press(&mut app);
        assert!(!app.world().resource::<Open>().any());

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<NextState<Way>>()
            .set(Way::Choosing);
        app.update();
        assert!(!app.world().resource::<Open>().any());
        press(&mut app);
        assert!(app.world().resource::<Open>().is_open(Panel::Bag));
    }

    use crate::world::chunk::TILE_SIZE;

    #[test]
    fn the_hall_stands_on_its_own_floor_not_the_world_under_it() {
        let under = CENTRE + Vec2::new(4_096.0, -8_192.0);
        let tiles = under / TILE_SIZE as f32;
        FLAT_HERE.set(true);
        let (ground, wading) = (
            crate::iso::ground_at(tiles),
            crate::world::wade::depth_at(under),
        );
        FLAT_HERE.set(false);
        assert_eq!(floor(), None);
        assert_eq!(ground, 0.0);
        assert_eq!(wading, 0.0);
    }

    #[test]
    fn the_hall_comes_down_with_the_museum() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(Way::Museum)
            .add_systems(OnEnter(Way::Museum), raise)
            .add_systems(OnExit(Way::Museum), fold)
            .init_resource::<Focus>();
        app.world_mut().spawn(CameraAnchor::default());
        app.update();
        app.world_mut().spawn(Hall);
        let halls = |app: &mut App| {
            app.world_mut()
                .query_filtered::<(), With<Hall>>()
                .iter(app.world())
                .count()
        };
        assert!(halls(&mut app) > 0);
        assert_eq!(
            app.world_mut()
                .query::<&CameraAnchor>()
                .single(app.world())
                .unwrap()
                .0,
            plinth(first_wing(), 0)
        );

        app.world_mut()
            .resource_mut::<NextState<Way>>()
            .set(Way::Choosing);
        app.update();
        assert_eq!(halls(&mut app), 0);
    }

    #[test]
    fn play_s_interface_is_put_away_and_back() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(Way::Museum)
            .add_systems(PostUpdate, hush.run_if(open))
            .add_systems(OnExit(Way::Museum), unhush);
        let hud = app
            .world_mut()
            .spawn((Node::default(), Visibility::Inherited))
            .id();
        let ours = app
            .world_mut()
            .spawn((Node::default(), Visibility::Inherited, Hall))
            .id();
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(hud),
            Some(&Visibility::Hidden)
        );
        assert_eq!(
            app.world().get::<Visibility>(ours),
            Some(&Visibility::Inherited)
        );
        app.world_mut()
            .resource_mut::<NextState<Way>>()
            .set(Way::Choosing);
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(hud),
            Some(&Visibility::Inherited)
        );
    }

    #[test]
    fn each_row_stands_inside_its_own_band() {
        let mut top = 0.0;
        for wing in Wing::ALL {
            let feet = (wing.origin() - CENTRE).dot(down());
            assert!(feet > top && feet < top + wing.spacing().y, "{wing:?}");
            top += wing.spacing().y;
        }
    }

    #[test]
    fn a_turn_wraps_both_ways() {
        let mut shown = Shown::turning(4, ["walk"]);
        shown.turn(-1);
        assert_eq!(shown.facing, 3);
        shown.turn(2);
        assert_eq!(shown.facing, 1);
        let mut still = Shown::still();
        still.turn(5);
        assert_eq!(still.facing, 0);
    }

    #[test]
    fn a_paused_exhibit_runs_one_hold_per_step_and_spends_it() {
        let mut shown = Box::new(Shown::turning(4, ["walk"]));
        let frame = Duration::from_millis(16);
        assert_eq!(paced(&mut shown, frame, 0.1), frame);
        shown.speed = 2.0;
        assert_eq!(paced(&mut shown, frame, 0.1), frame * 2);
        shown.paused = true;
        assert_eq!(paced(&mut shown, frame, 0.1), Duration::ZERO);
        shown.step = 2;
        assert_eq!(paced(&mut shown, frame, 0.1), Duration::from_secs_f32(0.1));
        assert_eq!(shown.step, 1);
        paced(&mut shown, frame, 0.1);
        assert_eq!(paced(&mut shown, frame, 0.1), Duration::ZERO);
    }
}
