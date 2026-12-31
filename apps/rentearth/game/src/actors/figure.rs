//! A person in the world: where they face and how fast they go, which
//! `people` moves and `model` animates; and a selection, shown as a ring on
//! the ground at their feet.

use bevy::prelude::*;

pub struct FigurePlugin;

impl Plugin for FigurePlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.carry::<Figure>()
            .add_systems(Startup, ring)
            .add_observer(selected)
            .add_observer(unselected);
    }
}

/// How a figure comes down, by how fast it fell and whether it was on its
/// way: onto its feet, caught by a step or two, down into a crouch, or over
/// its shoulder and up again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Landing {
    #[default]
    Light,
    Stumble,
    Heavy,
    Roll,
}

/// Metres a second downward a fall is hard at, a drop of two metres, and a
/// figure on its way is caught stumbling at, one of a metre and a half; a
/// jump on the level comes down at 6.4. And metres a second over the ground
/// from which a figure is on its way.
const HARD: f32 = 9.0;
const UNSTEADY: f32 = 7.5;
const ON_ITS_WAY: f32 = 3.0;

/// Seconds a roll over the ground takes, from going down to stood again:
/// the sample's rolled landing from where it touches, as measured off its
/// hips.
pub const ROLL: f32 = 1.0;

/// Rounds a magazine holds, and seconds changing one takes: the length of
/// the sequence it is drawn with.
pub const MAGAZINE: u8 = 5;
pub const RELOAD: f32 = 2.2;

/// Seconds getting up off the ground may take at most: the model ends it
/// sooner, when its own getting up has the body stood.
pub const GETS_UP: f32 = 4.0;

/// Seconds a strike with the weapon takes, and seconds in that it lands:
/// Lyra's, where the weapon is furthest forward.
pub const BASH: f32 = 1.2;
pub const BASH_LANDS: f32 = 0.33;

/// Seconds a figure knocked back is carried, and metres a second it is
/// carried at as it begins: 1.6 m in all, slowing to nothing.
pub const KNOCKED: f32 = 0.7;
const KNOCK_PACE: f32 = 6.9;

/// Seconds into a fall by which it has the whole body.
const DOWN_BY: f32 = 0.3;

/// Seconds a figure floored lies, once its fall has played, before it gets
/// up by itself.
pub const FLOORED: f32 = 1.2;

/// Of the health one had, the share a blow takes that knocks it back, and
/// that floors it.
const KNOCKS: f32 = 0.3;
const FLOORS: f32 = 0.6;

/// How hard a blow lands: taken standing, taken hard, one that knocks its
/// figure back, and one that throws it to the ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Force {
    #[default]
    Light,
    Hard,
    Knock,
    Floor,
}

impl Force {
    /// Of a blow that takes `amount` off one with `had` health left: the
    /// more of what was left it takes, the harder. One that takes it all is
    /// a hard one, whose figure goes down by its death.
    pub fn of(amount: f32, had: f32) -> Self {
        match amount / had.max(f32::EPSILON) {
            share if share >= 1.0 => Self::Hard,
            share if share >= FLOORS => Self::Floor,
            share if share >= KNOCKS => Self::Knock,
            _ => Self::Light,
        }
    }
}

/// Which side of a figure a blow came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Front,
    Back,
    Left,
    Right,
}

impl Side {
    /// Of a blow from `off` radians counter-clockwise of the way it faces.
    pub fn of(off: f32) -> Self {
        use std::f32::consts::{FRAC_PI_4, PI, TAU};
        match (off + PI).rem_euclid(TAU) - PI {
            off if off.abs() < FRAC_PI_4 => Self::Front,
            off if off.abs() > 3.0 * FRAC_PI_4 => Self::Back,
            off if off > 0.0 => Self::Left,
            _ => Self::Right,
        }
    }

    /// The letter its hits are named by in the model's file.
    pub fn letter(self) -> char {
        match self {
            Self::Front => 'f',
            Self::Back => 'b',
            Self::Left => 'l',
            Self::Right => 'r',
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dodge {
    #[default]
    Roll,
    Back,
    Left,
    Right,
}

impl Dodge {
    /// By radians the way it goes is turned from the way the figure faces,
    /// counter-clockwise: within an eighth of a turn ahead it rolls.
    pub fn toward(off: f32) -> Self {
        use std::f32::consts::FRAC_PI_4;
        match off {
            off if off.abs() < FRAC_PI_4 => Self::Roll,
            off if off.abs() > 3.0 * FRAC_PI_4 => Self::Back,
            off if off > 0.0 => Self::Left,
            _ => Self::Right,
        }
    }

    /// Its sequence's name in the model's file.
    pub fn named(self) -> &'static str {
        match self {
            Self::Roll => "land_roll",
            Self::Back => "dash_b",
            Self::Left => "dash_l",
            Self::Right => "dash_r",
        }
    }
}

impl Landing {
    /// Of a figure that `fell` at that many metres a second, going over the
    /// ground at `speed`.
    pub fn of(fell: f32, speed: f32) -> Self {
        match (fell, speed >= ON_ITS_WAY) {
            (fell, true) if fell >= HARD => Self::Roll,
            (fell, false) if fell >= HARD => Self::Heavy,
            (fell, true) if fell >= UNSTEADY => Self::Stumble,
            _ => Self::Light,
        }
    }

    /// Seconds it is still landing after it comes down.
    pub fn seconds(self) -> f32 {
        match self {
            Self::Light => crate::actors::people::LANDING,
            Self::Stumble => 1.0,
            Self::Heavy => 1.3,
            Self::Roll => 1.1,
        }
    }

    /// Of its pace, what it keeps as it comes down.
    pub fn keeps(self) -> f32 {
        match self {
            Self::Light | Self::Stumble => 0.6,
            Self::Heavy => 0.15,
            Self::Roll => 0.85,
        }
    }

    /// Its sequence's name in the model's file, but a light one's, which is
    /// the landing itself.
    pub fn named(self) -> Option<&'static str> {
        match self {
            Self::Light => None,
            Self::Stumble => Some("land_stumble"),
            Self::Heavy => Some("land_heavy"),
            Self::Roll => Some("land_roll"),
        }
    }
}

/// Its turn, which its rotation is made from each frame, turns with the
/// world laid again.
impl crate::world::anchor::Carried for Figure {
    fn carry(&mut self, by: &crate::world::anchor::Rebased) {
        self.yaw += by.yaw();
        if let Some(deck) = self.deck.as_mut() {
            deck.carry(by);
        }
    }
}

#[derive(Component, Clone, Copy)]
#[require(Transform, Visibility)]
pub struct Figure {
    /// A turn about up, counter-clockwise seen from above, of bevy's forward.
    pub yaw: f32,
    /// Metres a second over the ground, which paces the walk.
    pub speed: f32,
    /// Held up by the water rather than standing.
    pub swimming: bool,
    /// Metres a second upward, in a jump.
    pub rising: f32,
    /// Seconds since leaving the ground, while off it.
    pub aloft: Option<f32>,
    /// Seconds since coming down from a jump, while the landing plays out.
    pub landed: Option<f32>,
    /// Seconds the last jump was off the ground: the pose it came down in.
    pub flew: f32,
    /// How hard it last came down, which is how it lands.
    pub landing: Landing,
    /// Seconds into a slide along the ground, while it slides.
    pub sliding: Option<f32>,
    /// Sat down, on a bench.
    pub seated: bool,
    /// Seconds into a roll over the ground, while it rolls: [`ROLL`] long.
    pub rolling: Option<f32>,
    /// Which way a roll goes: over the shoulder ahead, or a leap back or
    /// aside without turning.
    pub dodge: Dodge,
    /// Rounds left in its weapon, seconds into reloading it, and seconds
    /// since it last pulled the trigger on none.
    pub rounds: u8,
    pub reloading: Option<f32>,
    pub clicked: f32,
    /// Smoke grenades it has, and seconds since it last began tossing one.
    pub grenades: u8,
    pub tossed: f32,
    /// Seconds since it last struck with its weapon.
    pub bashed: f32,
    /// Seconds since it last fired its weapon, and since it was last hit.
    pub fired: f32,
    pub struck: f32,
    /// Of the last blow: radians counter-clockwise of its facing it came
    /// from, and whether it was a hard one; and how many it has taken.
    pub struck_from: f32,
    pub struck_hard: bool,
    pub blows: u32,
    /// How hard the last blow landed, which the model answers by what it
    /// has to play: one with no knock or fall takes it standing.
    pub struck_force: Force,
    /// Seconds into being knocked back, while it is carried.
    pub knocked: Option<f32>,
    /// Seconds into reeling stunned, and seconds it reels in all.
    pub stunned: Option<(f32, f32)>,
    /// Seconds since it went down, if it is down, and into getting up.
    pub fallen: Option<f32>,
    pub getting_up: Option<f32>,
    /// Of a pair (`combat::melee`): the sequence it plays with the other and
    /// seconds into it, while it stays on its feet; and the one it goes down
    /// by in place of a death.
    pub gripped: Option<(&'static str, f32)>,
    pub thrown: Option<&'static str>,
    /// Down by a blow it gets up from by itself.
    pub floored: bool,
    /// A climb up onto a prop, while under way.
    pub climb: Option<crate::places::solid::Climb>,
    /// The top of the prop it stands on, if it stands on one rather than on
    /// the ground.
    pub on: Option<f32>,
    /// The last place it stood on a deck out over the void: what draws it
    /// back should it go off one.
    pub deck: Option<Vec3>,
    /// At its ease: one of the crowd, which stands and goes more loosely
    /// than one with somewhere to be.
    pub relaxed: bool,
    /// Down on its haunches, going slowly and low.
    pub crouched: bool,
    /// Whether it has its weapon up to aim, and radians it looks above
    /// level, or below: where the weapon is aimed.
    pub aiming: bool,
    pub aim: f32,
    /// Radians the way it goes is turned from the way it faces, counter-
    /// clockwise seen from above: nought but with a weapon up, when it
    /// faces where it aims and steps aside or back.
    pub bearing: f32,
}

impl Default for Figure {
    fn default() -> Self {
        Self {
            yaw: std::f32::consts::PI,
            speed: 0.0,
            swimming: false,
            rising: 0.0,
            aloft: None,
            landed: None,
            flew: 0.0,
            landing: Landing::Light,
            sliding: None,
            seated: false,
            rolling: None,
            dodge: Dodge::Roll,
            rounds: MAGAZINE,
            reloading: None,
            clicked: f32::MAX,
            grenades: 3,
            tossed: f32::MAX,
            bashed: f32::MAX,
            fired: f32::MAX,
            struck: f32::MAX,
            struck_from: 0.0,
            struck_hard: false,
            blows: 0,
            struck_force: Force::Light,
            knocked: None,
            stunned: None,
            fallen: None,
            getting_up: None,
            gripped: None,
            thrown: None,
            floored: false,
            climb: None,
            on: None,
            deck: None,
            relaxed: false,
            crouched: false,
            aiming: false,
            aim: 0.0,
            bearing: 0.0,
        }
    }
}

impl Figure {
    /// A blow of `force` taken from `from`, a place in the world, by one
    /// standing at `at`.
    pub fn strike(&mut self, at: Vec3, from: Vec3, force: Force) {
        let to = from - at;
        let off = if to.xz().length_squared() > 1e-6 {
            yaw_of(to.xz()) - self.yaw
        } else {
            0.0
        };
        self.struck_by(off, force);
    }

    /// A blow of `force` from `off` radians counter-clockwise of its facing.
    pub fn struck_by(&mut self, off: f32, force: Force) {
        self.struck = 0.0;
        self.struck_from = off;
        self.struck_hard = force == Force::Hard;
        self.struck_force = force;
        self.blows = self.blows.wrapping_add(1);
    }

    /// Stunned for `seconds`, unless it is down, sat or reeling already.
    pub fn stun(&mut self, seconds: f32) {
        if !self.helpless() && !self.seated {
            self.stunned = Some((0.0, seconds));
        }
    }

    /// Whether a blow has it reeling, or on the ground for a while.
    pub fn reeling(&self) -> bool {
        self.stunned.is_some() || self.knocked.is_some() || self.floored
    }

    /// Reeling no longer.
    pub fn steady(&mut self) {
        (self.stunned, self.knocked) = (None, None);
        if std::mem::take(&mut self.floored) {
            self.fallen = None;
        }
    }

    /// Its knock and its stun `dt` seconds on, each ended when it is over;
    /// a stun ends too once its figure has gone down, the fall having taken
    /// the body over by then.
    pub fn reel(&mut self, dt: f32) {
        if let Some(into) = self.knocked {
            self.knocked = Some(into + dt).filter(|into| *into < KNOCKED);
        }
        if let Some((into, lasts)) = self.stunned {
            let down = self.fallen.is_some_and(|since| since > DOWN_BY);
            self.stunned = Some((into + dt, lasts)).filter(|(into, lasts)| into < lasts && !down);
        }
    }

    /// Knocked back: radians counter-clockwise of its facing it is carried,
    /// away from the blow, and metres a second, slowing to nothing.
    pub fn carried(&self) -> Option<(f32, f32)> {
        let left = 1.0 - self.knocked? / KNOCKED;
        Some((
            self.struck_from + std::f32::consts::PI,
            KNOCK_PACE * left * left,
        ))
    }

    /// Not its own to move: down, getting up, knocked back, stunned or one
    /// of a pair.
    pub fn helpless(&self) -> bool {
        self.fallen.is_some()
            || self.getting_up.is_some()
            || self.knocked.is_some()
            || self.stunned.is_some()
            || self.gripped.is_some()
    }
}

/// The yaw that faces along `heading`, a direction on the ground as `(x, z)`.
pub fn yaw_of(heading: Vec2) -> f32 {
    (-heading.x).atan2(-heading.y)
}

#[derive(Component)]
pub struct Selected;

/// Picked, it is not ringed at its feet: it shows being picked its own way.
#[derive(Component, Default)]
pub struct Unringed;

/// On a selected figure, the ring drawn at its feet.
#[derive(Component)]
struct Ringed(Entity);

#[derive(Resource)]
struct Ring {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

fn ring(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(Ring {
        mesh: meshes.add(Annulus::new(0.42, 0.5).mesh().resolution(48)),
        material: materials.add(StandardMaterial {
            base_color: Color::srgb(0.02, 0.02, 0.02),
            unlit: true,
            ..default()
        }),
    });
}

fn selected(
    event: On<Add<Selected>>,
    mut commands: Commands,
    ring: Res<Ring>,
    unringed: Query<(), With<Unringed>>,
) {
    if unringed.contains(event.entity) {
        return;
    }
    let shown = commands
        .spawn((
            Mesh3d(ring.mesh.clone()),
            MeshMaterial3d(ring.material.clone()),
            // Flat on the ground, a hair above it so it does not fight it.
            Transform::from_xyz(0.0, 0.04, 0.0)
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
            ChildOf(event.entity),
        ))
        .id();
    commands.entity(event.entity).insert(Ringed(shown));
}

fn unselected(event: On<Remove<Selected>>, mut commands: Commands, ringed: Query<&Ringed>) {
    if let Ok(Ringed(shown)) = ringed.get(event.entity) {
        commands.entity(*shown).despawn();
        commands.entity(event.entity).remove::<Ringed>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_landing_is_as_hard_as_the_fall_and_rolled_out_of_on_the_way() {
        assert_eq!(Landing::of(6.4, 5.0), Landing::Light);
        assert_eq!(Landing::of(8.0, 0.0), Landing::Light);
        assert_eq!(Landing::of(8.0, 5.0), Landing::Stumble);
        assert_eq!(Landing::of(10.0, 0.0), Landing::Heavy);
        assert_eq!(Landing::of(10.0, 5.0), Landing::Roll);
    }

    #[test]
    fn a_blow_is_taken_on_the_side_it_came_from() {
        let mut figure = Figure {
            yaw: 0.0,
            ..default()
        };
        for (from, side) in [
            (Vec3::new(0.0, 0.0, -2.0), Side::Front),
            (Vec3::new(0.0, 0.0, 2.0), Side::Back),
            (Vec3::new(-2.0, 0.0, 0.0), Side::Left),
            (Vec3::new(2.0, 0.0, 0.0), Side::Right),
        ] {
            figure.strike(Vec3::ZERO, from, Force::Light);
            assert_eq!(Side::of(figure.struck_from), side, "from {from}");
        }
        figure.yaw = std::f32::consts::PI;
        figure.strike(Vec3::ZERO, Vec3::new(0.0, 0.0, 2.0), Force::Hard);
        assert_eq!(Side::of(figure.struck_from), Side::Front, "turned about");
        assert_eq!((figure.blows, figure.struck_hard), (5, true));
    }

    #[test]
    fn a_blow_is_as_hard_as_the_share_of_what_was_left_that_it_takes() {
        assert_eq!(Force::of(8.0, 45.0), Force::Light);
        assert_eq!(Force::of(8.0, 29.0), Force::Light);
        assert_eq!(Force::of(8.0, 21.0), Force::Knock);
        assert_eq!(Force::of(8.0, 13.0), Force::Floor);
        assert_eq!(
            Force::of(8.0, 5.0),
            Force::Hard,
            "felled, it dies its death"
        );
        assert_eq!(Force::of(8.0, 0.0), Force::Hard);
    }

    #[test]
    fn only_a_hard_blow_is_taken_hard_before_the_model_answers() {
        let mut figure = Figure::default();
        for force in [Force::Light, Force::Knock, Force::Floor] {
            figure.struck_by(0.0, force);
            assert!(!figure.struck_hard, "{force:?}");
            assert_eq!(figure.struck_force, force);
            assert!(figure.knocked.is_none() && figure.fallen.is_none());
        }
    }

    #[test]
    fn a_knock_carries_away_from_the_blow_and_slows_to_a_stop() {
        let mut figure = Figure::default();
        assert_eq!(figure.carried(), None);
        figure.struck_by(std::f32::consts::FRAC_PI_2, Force::Knock);
        figure.knocked = Some(0.0);
        let (mut went, mut last) = (0.0, f32::MAX);
        let dt = 1.0 / 120.0;
        while let Some((way, pace)) = figure.carried() {
            let off = way - (figure.struck_from + std::f32::consts::PI);
            assert!(off.abs() < 1e-6);
            assert!(pace <= last);
            (went, last) = (went + pace * dt, pace);
            figure.reel(dt);
        }
        assert!((went - 1.6).abs() < 0.1, "carried {went} m");
        assert!(!figure.helpless());
    }

    #[test]
    fn a_stun_runs_out_and_one_down_is_not_stunned() {
        let mut figure = Figure::default();
        figure.stun(2.0);
        figure.stun(9.0);
        assert_eq!(figure.stunned, Some((0.0, 2.0)));
        figure.reel(1.5);
        assert!(figure.helpless());
        figure.reel(0.6);
        assert_eq!(figure.stunned, None);
        figure.fallen = Some(0.0);
        figure.stun(2.0);
        assert_eq!(figure.stunned, None);
        figure.stunned = Some((1.0, 5.0));
        figure.reel(0.1);
        assert!(
            figure.stunned.is_some(),
            "held under the fall as it comes in"
        );
        figure.fallen = Some(0.5);
        figure.reel(0.1);
        assert_eq!(figure.stunned, None);
    }

    #[test]
    fn one_sat_is_not_stunned_and_one_steadied_is_not_reeling() {
        let mut figure = Figure {
            seated: true,
            ..default()
        };
        figure.stun(2.0);
        assert_eq!(figure.stunned, None);
        figure.seated = false;
        figure.stun(2.0);
        (figure.knocked, figure.fallen, figure.floored) = (Some(0.1), Some(0.2), true);
        figure.steady();
        assert!(!figure.reeling() && !figure.helpless());
        figure.fallen = Some(1.0);
        figure.steady();
        assert_eq!(figure.fallen, Some(1.0), "dead, it stays down");
    }

    #[test]
    fn yaw_of_forward_is_nought() {
        assert!(yaw_of(Vec2::new(0.0, -1.0)).abs() < 1e-6);
        assert!((yaw_of(Vec2::new(-1.0, 0.0)) - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    }
}
