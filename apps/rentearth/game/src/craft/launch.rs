//! The starship's launch. It is a [`Ship`] as the fighter is, its frame
//! `docs/vehicledb/starship`, flown by `ship::fly` once up and parked while
//! down. Sat aboard, "Prepare to launch" closes it up and lifts it off, shown
//! from outside: the ramp swings up, the side steps fold in, the side door
//! slides shut, it rises off the deck and draws its gear up; then the helm
//! is the player's. "Land" plays it back down wherever it was flown. The kit
//! has no animation; its blueprints give the open and shut poses
//! (`blueprints.json`: the ramp rolled 109.75 degrees open, the gear bay's
//! panel 147).
//!
//! The ship's root stands at the middle of its footprint at its soles,
//! turned as `ship::fly` turns a ship (its nose along -z); the laid-out
//! pieces, nose along +z, hang under a hull turned half round. Its
//! colliders are the hull's, under a kinematic root, so the floor it stands
//! on and the eye following it look through its own hull.

use std::collections::{HashMap, HashSet};

use avian3d::prelude::{ColliderOf, RigidBody, SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

use crate::world::anchor::{Carried, Rebased};
use bevy::window::PrimaryWindow;

use crate::actors::camera::{Cinematic, Eye, Frame, LookedAt, Orbit};
use crate::actors::people::Player;
use crate::actors::select::Press;
use crate::craft::seat::Sitting;
use crate::craft::ship::{Aboard, Parked, Ship};
use crate::craft::starship::Starship;
use crate::places::scene::pieces::{Part, Placed};
use crate::places::solid::{Body, Layer};
use crate::ui;

/// The vehicledb frame it flies as.
const FRAME: &str = "starship";
/// Seconds the whole of it takes, and each step's span of them: thirteen
/// seconds, it was too long a wait to be off.
const LENGTH: f32 = 7.8;
const RAMP: (f32, f32) = (0.2, 1.8);
const STEPS_FOLD: (f32, f32) = (1.9, 2.8);
const STEPS_IN: (f32, f32) = (2.8, 3.3);
pub const DOOR: (f32, f32) = (3.2, 3.9);
pub const RISE: (f32, f32) = (4.0, 5.8);
const GEAR_UP: (f32, f32) = (4.7, 6.1);
const GEAR_IN: (f32, f32) = (6.1, 6.7);
const PANEL: (f32, f32) = (6.7, 7.3);
/// Degrees each turns shut about its own x, metres the folded steps go in,
/// the ship rises and the gear draws up into the hull.
const RAMP_SHUT: f32 = 109.75;
const PANEL_SHUT: f32 = -146.97;
const STEPS_DEPTH: f32 = 1.4;
const LIFT: f32 = 3.0;
const GEAR_DEPTH: f32 = 2.5;
/// Degrees the ramp and the side gangway may swing from their rest, opening
/// further or less, to meet sloping ground; the ramp's far edge and the
/// gangway's plates, in their own frames.
const RAMP_GIVE: f32 = 16.0;
const STEPS_GIVE: f32 = 14.0;
const RAMP_TIP: Vec3 = Vec3::new(0.0, 6.58, -0.42);
const PLATE: Vec3 = Vec3::new(1.66, 0.08, 1.39);
/// A leg's foot slides this far out of its strut before rings are wanted;
/// each further ring drops at most this far below the one over it (a ring is
/// 1.51 m long, so each keeps a fifth of a metre inside the last), narrowing
/// as it goes. Its piece, and the gangway's.
const FOOT_SLIDES: f32 = 0.3;
const RING_DROP: f32 = 1.3;
const RING_NARROWS: f32 = 0.94;
const RING: &str = "landing_gear__sm_landing_gear_middle";
const GANGWAY: &str = "gateway__sm_gateway";
/// Most plates the gangway rolls out past its own to reach the ground, and
/// when, on its way down: once the ship stands and its steps are out.
const PLATES: usize = 4;
const ROLL: (f32, f32) = (0.9, 1.9);
/// Metres over its soles the eye looks at it, and within how many metres of
/// what is under it it may come down.
const MIDDLE_UP: f32 = 5.0;
pub(crate) const LAND_FROM: f32 = 40.0;
/// Where the eye stands to watch, shot by shot: from the second each begins,
/// the way it looks from (the laid-out frame: it faces +z, its steps on +x),
/// metres off its middle and the heights tried (degrees up). Behind for the
/// ramp, which the engines hide from either flank; on the steps' side for
/// them and the door; low on that side for the gear. Of the turns tried
/// round each, the first with nothing of the city between is taken: drifting
/// round, roofs crossed it.
const SHOTS: [(f32, Vec3, f32, [f32; 3]); 3] = [
    (0.0, Vec3::new(0.25, 0.0, -1.0), 40.0, [14.0, 26.0, 42.0]),
    (
        STEPS_FOLD.0 - 0.2,
        Vec3::new(1.0, 0.0, 0.1),
        32.0,
        [14.0, 26.0, 42.0],
    ),
    (RISE.0, Vec3::new(1.0, 0.0, 0.45), 40.0, [5.0, 12.0, 28.0]),
];
const WATCH_TURNS: [f32; 7] = [0.0, 15.0, -15.0, 30.0, -30.0, 50.0, -50.0];
const WATCH_FOV: f32 = 40.0;
/// Seconds the eye stays out after it is done.
const LINGER: f32 = 1.0;
/// The starship's flame, as `jet.wesl` reads them: intensity, rim softness,
/// fall-off along it, tail radius; turbulence's scale, flow, strength and
/// shock diamonds; the diamonds' strength, the nozzle glow's size and
/// brightness, flicker.
const FLAME_SHAPE: Vec4 = Vec4::new(1.3, 3.5, 1.7, 0.3);
const FLAME_CHURN: Vec4 = Vec4::new(3.0, 6.0, 0.6, 4.0);
const FLAME_GLOW: Vec4 = Vec4::new(1.4, 1.5, 2.4, 0.06);

/// Metres round the ship's footprint the street's spots are taken out.
const STREET_MARGIN: f32 = 3.0;

pub struct LaunchPlugin;

impl Plugin for LaunchPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.init_resource::<Launch>()
            .init_resource::<Borne>()
            .carry_resource::<Rig>()
            .add_systems(
                Update,
                (
                    rig, adopt, press, land_key, play, helm, offer, keep_off, stow,
                )
                    .chain()
                    .in_set(crate::base::Phase::Launch),
            )
            .add_systems(
                PostUpdate,
                (
                    watch.in_set(crate::base::Phase::Framed),
                    aboard.in_set(crate::base::Phase::Chase),
                    ride.in_set(crate::base::Phase::Bend),
                ),
            );
    }
}

/// How far into it the ship is (0 landed, [`LENGTH`] aloft), which way it is
/// going, and seconds the eye has stayed out since it stopped.
#[derive(Resource, Default)]
pub struct Launch {
    pub t: f32,
    pub way: f32,
    lingered: f32,
    /// Seconds into its launch its ramp, gangway and door stand as, locked
    /// on the ground: up to [`DOOR`]'s end, shut.
    shut: f32,
    /// Landing asked for, for [`play`] to begin.
    asked_down: bool,
}

impl Launch {
    pub fn moving(&self) -> bool {
        self.way != 0.0
    }

    /// Close the ship up and lift it off, from outside its button (a story's
    /// row, say): only while it stands down and still.
    pub fn launch(&mut self) -> bool {
        let can = !self.moving() && self.t == 0.0;
        if can {
            self.way = 1.0;
        }
        can
    }

    /// Bring the flown ship down where it is, as L does: only once it is up.
    pub fn land(&mut self) -> bool {
        let can = !self.moving() && self.aloft();
        if can {
            self.asked_down = true;
        }
        can
    }

    /// A launch or landing under way taken to its last frame, unseen.
    pub fn hurry(&mut self) {
        if self.way > 0.0 {
            self.t = LENGTH - 1e-3;
        } else if self.way < 0.0 {
            self.t = 1e-3;
        }
    }

    fn aloft(&self) -> bool {
        self.t >= LENGTH
    }
}

/// What moves of a placement, and its pose landed.
#[derive(Component)]
struct Moving {
    how: How,
    rest: Transform,
}

enum How {
    Ramp,
    Step {
        folded: Vec3,
        inward: Vec3,
        hinge: Vec3,
        axis: Vec3,
    },
    Door {
        shut: Vec3,
    },
    Gear {
        up: f32,
        leg: (i32, i32),
        foot: bool,
    },
    /// The `k`th of `of` rings let down out of a leg's strut, whose `up` it
    /// is drawn up with.
    Ring {
        leg: (i32, i32),
        k: usize,
        of: usize,
        up: f32,
    },
    /// The `k`th of `of` plates rolled out past the gangway's last, `step`
    /// on from the one before.
    Plate {
        k: usize,
        of: usize,
        step: Vec3,
        hinge: Vec3,
        axis: Vec3,
    },
    Panel,
}

/// On a ring or plate let out for one landing, gone when the ship is up.
#[derive(Component)]
struct Extra;

/// How the ship's gear and ramps meet the ground it is down on: metres each
/// leg's foot reaches past its rest, by leg, and the turns of the ramp
/// (degrees) and the side gangway (radians) from theirs.
#[derive(Default)]
struct Settle {
    legs: HashMap<(i32, i32), f32>,
    ramp: f32,
    steps: f32,
    plates: usize,
}

/// Rings a leg lets down to reach `reach` past its rest.
fn rings(reach: f32) -> usize {
    match reach <= FOOT_SLIDES {
        true => 0,
        false => (reach / RING_DROP).ceil() as usize,
    }
}

/// On a collider of the ship's hull.
#[derive(Component)]
struct Hulled;

/// The ship's root and its hull, its placements, and where its root stands
/// landed and once risen: off the deck it launched from, or where it was
/// flown to and is to come down from.
#[derive(Resource)]
pub struct Rig {
    pub root: Entity,
    pub hull: Entity,
    landed: Transform,
    risen: Transform,
    pub placements: HashSet<Entity>,
    settle: Settle,
}

impl Carried for Rig {
    fn carry(&mut self, by: &Rebased) {
        self.landed.carry(by);
        self.risen.carry(by);
    }
}

impl Rig {
    /// The laid-out frame in the world: the root's place, then the hull's.
    pub fn frame(
        &self,
        transforms: &Query<&Transform, impl bevy::ecs::query::QueryFilter>,
    ) -> Option<Transform> {
        let root = transforms.get(self.root).ok()?;
        let hull = transforms.get(self.hull).ok()?;
        Some(root.mul_transform(*hull))
    }
}

/// Where the root stands in the laid-out frame: the footprint's middle, at
/// its soles.
fn root_point() -> Option<Vec3> {
    let shape = crate::craft::starship::laid_out()?;
    Some(Vec3::new(shape.middle.x, shape.sole, shape.middle.y))
}

/// A collider of the ship's, put under its hull where its placement is, its
/// scale unsigned (its shapes are turned over for a mirrored one).
fn hull_it(commands: &mut Commands, collider: Entity, hull: Entity, placed: Transform) {
    commands.entity(collider).remove::<RigidBody>().insert((
        Hulled,
        Transform {
            scale: placed.scale.abs(),
            ..placed
        },
        ChildOf(hull),
    ));
}

#[allow(clippy::type_complexity)]
fn rig(
    mut commands: Commands,
    rigged: Option<Res<Rig>>,
    ships: Query<(Entity, &Transform, &Children), With<Starship>>,
    placed: Query<(&Placed, &Transform)>,
    colliders: Query<(Entity, &Part), With<RigidBody>>,
) {
    if rigged.is_some() {
        return;
    }
    let (Ok((root, laid, children)), Some(point)) = (ships.single(), root_point()) else {
        return;
    };
    let parts: Vec<(Entity, &str, Transform)> = children
        .iter()
        .filter_map(|e| placed.get(e).ok().map(|(p, at)| (e, p.piece.as_str(), *at)))
        .collect();
    if parts.is_empty() {
        return;
    }
    let flight = match crate::craft::ship::flight_of(&crate::craft::ship::stock(FRAME)) {
        Ok(flight) => flight,
        Err(misfit) => {
            error!("the starship's frame does not fly: {misfit}");
            return;
        }
    };
    // Half round, so its nose is along -z as `ship::fly` has a ship's; the
    // hull turned back, so nothing laid out moves.
    let turn = Quat::from_rotation_y(std::f32::consts::PI);
    let landed = Transform::from_translation(laid.translation + point).with_rotation(turn);
    let hull = commands
        .spawn((
            Name::new("starship hull"),
            Transform::from_translation(turn.inverse() * -point).with_rotation(turn),
            Visibility::default(),
            ChildOf(root),
        ))
        .id();
    for child in children.iter() {
        commands.entity(child).insert(ChildOf(hull));
    }
    let mut ship = Ship::new(FRAME, flight);
    ship.heading = std::f32::consts::PI;
    ship.chase = crate::craft::starship::chase();
    commands.entity(root).insert((
        landed,
        RigidBody::Kinematic,
        ship,
        Parked,
        LookedAt(MIDDLE_UP),
    ));
    // Its flames the kit's reactor gas's colours, not the fighter's green,
    // and a big hauler's: long and wide, soft at the rim, slow to churn, its
    // shock diamonds standing out and its nozzles glowing the reactors'.
    if let Some(jets) = crate::craft::starship::states().and_then(|s| s.jets) {
        commands.entity(root).insert(crate::craft::jets::JetLook {
            core: Vec3::from_array(jets.core),
            outer: Vec3::from_array(jets.outer),
            shape: Some(FLAME_SHAPE),
            churn: Some(FLAME_CHURN),
            glow: Some(FLAME_GLOW),
        });
    }
    let local: HashMap<Entity, Transform> = parts.iter().map(|(e, _, at)| (*e, *at)).collect();
    for (collider, part) in &colliders {
        if let Some(at) = local.get(&part.0) {
            hull_it(&mut commands, collider, hull, *at);
        }
    }

    let named = |word: &'static str| {
        parts
            .iter()
            .filter(move |(_, piece, _)| piece.ends_with(word))
    };
    let steps: Vec<_> = named("sm_gateway").collect();
    let top = steps
        .iter()
        .max_by(|a, b| a.2.translation.y.total_cmp(&b.2.translation.y));
    let foot = steps
        .iter()
        .min_by(|a, b| a.2.translation.y.total_cmp(&b.2.translation.y));
    if let (Some(top), Some(foot)) = (top, foot) {
        let inward = (top.2.translation - foot.2.translation).normalize_or_zero();
        for (e, _, at) in &steps {
            commands.entity(*e).insert(Moving {
                how: How::Step {
                    folded: top.2.translation,
                    inward,
                    hinge: top.2.translation,
                    axis: inward.cross(Vec3::Y).normalize_or(Vec3::Z),
                },
                rest: *at,
            });
        }
    }
    let frame = named("sm_door_frame_01")
        .next()
        .map(|(_, _, at)| at.translation);
    for (e, _, at) in named("__sm_door") {
        let shut = frame.map_or(at.translation, |f| {
            Vec3::new(at.translation.x, at.translation.y, f.z)
        });
        commands.entity(*e).insert(Moving {
            how: How::Door { shut },
            rest: *at,
        });
    }
    for (e, _, at) in named("sm_back_door") {
        commands.entity(*e).insert(Moving {
            how: How::Ramp,
            rest: *at,
        });
    }
    for (e, _, at) in named("landing_gear_pannel") {
        commands.entity(*e).insert(Moving {
            how: How::Panel,
            rest: *at,
        });
    }
    // Each leg's pieces telescope up to its topmost's height.
    let legs: Vec<_> = parts
        .iter()
        .filter(|(_, piece, _)| {
            piece.contains("landing_gear_") && !piece.ends_with("landing_gear_pannel")
        })
        .collect();
    let mut tops: HashMap<(i32, i32), f32> = HashMap::new();
    let key = |at: &Transform| {
        (
            (at.translation.x * 10.0) as i32,
            (at.translation.z * 10.0) as i32,
        )
    };
    for (_, _, at) in &legs {
        let y = tops.entry(key(at)).or_insert(f32::MIN);
        *y = y.max(at.translation.y);
    }
    for (e, piece, at) in legs {
        commands.entity(*e).insert(Moving {
            how: How::Gear {
                up: tops[&key(at)] - at.translation.y,
                leg: key(at),
                foot: piece.ends_with("landing_gear_bottom"),
            },
            rest: *at,
        });
    }
    commands.insert_resource(Rig {
        root,
        hull,
        landed,
        risen: risen_from(&landed),
        placements: parts.iter().map(|(e, _, _)| *e).collect(),
        settle: Settle::default(),
    });
}

/// A collider made after the ship was rigged (a piece solid by its
/// triangles, once its glTF is in) put under the hull with the rest.
#[allow(clippy::type_complexity)]
fn adopt(
    mut commands: Commands,
    rig: Option<Res<Rig>>,
    fresh: Query<(Entity, &Part), (Added<Part>, With<RigidBody>)>,
    placed: Query<&Transform, With<Placed>>,
) {
    let Some(rig) = rig else {
        return;
    };
    for (collider, part) in &fresh {
        if rig.placements.contains(&part.0)
            && let Ok(at) = placed.get(part.0)
        {
            hull_it(&mut commands, collider, rig.hull, *at);
        }
    }
}

/// Where the ship rises to from `landed`: [`LIFT`] up, and level.
fn risen_from(landed: &Transform) -> Transform {
    let nose = landed.rotation * Vec3::NEG_Z;
    Transform {
        translation: landed.translation + Vec3::Y * LIFT,
        rotation: Quat::from_rotation_y((-nose.x).atan2(-nose.z)),
        ..*landed
    }
}

/// The turn within `give` either way that brings `off` (how far a part's
/// edge stands over where it should, at a turn) to nothing, or the nearer
/// end where it cannot.
fn swing(off: impl Fn(f32) -> f32, give: f32) -> f32 {
    let (mut lo, mut hi) = (-give, give);
    let (at_lo, at_hi) = (off(lo), off(hi));
    if at_lo.signum() == at_hi.signum() {
        return if at_lo.abs() < at_hi.abs() { lo } else { hi };
    }
    let rising = at_hi > at_lo;
    for _ in 0..20 {
        let mid = (lo + hi) / 2.0;
        if (off(mid) > 0.0) == rising {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    (lo + hi) / 2.0
}

/// 0 before `span`, 1 after, eased between.
fn share(t: f32, (from, to): (f32, f32)) -> f32 {
    let x = ((t - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// A moving part's pose `t` seconds in, settled to the ground under it, and
/// whether it is drawn.
fn pose(how: &How, rest: &Transform, t: f32, settle: &Settle) -> (Transform, bool) {
    let turned = |degrees: f32, span, settled: f32| {
        let done = share(t, span);
        let angle = (degrees * done + settled * (1.0 - done)).to_radians();
        Transform {
            rotation: rest.rotation * Quat::from_rotation_x(angle),
            ..*rest
        }
    };
    match how {
        How::Ramp => (turned(RAMP_SHUT, RAMP, settle.ramp), true),
        How::Panel => (turned(PANEL_SHUT, PANEL, 0.0), true),
        How::Step {
            folded,
            inward,
            hinge,
            axis,
        } => {
            let swung = settle.steps * (1.0 - share(t, STEPS_FOLD));
            let mut at = *rest;
            at.rotate_around(*hinge, Quat::from_axis_angle(*axis, swung));
            let to = at.translation.lerp(*folded, share(t, STEPS_FOLD))
                - *inward * STEPS_DEPTH * share(t, STEPS_IN);
            (at.with_translation(to), t < STEPS_IN.1)
        }
        How::Door { shut } => (
            rest.with_translation(rest.translation.lerp(*shut, share(t, DOOR))),
            true,
        ),
        How::Gear { up, leg, foot } => {
            let reach = match foot {
                true => settle.legs.get(leg).copied().unwrap_or(0.0),
                false => 0.0,
            };
            let rise = up * share(t, GEAR_UP) + GEAR_DEPTH * share(t, GEAR_IN)
                - reach * (1.0 - share(t, GEAR_UP));
            (
                rest.with_translation(rest.translation + Vec3::Y * rise),
                t < GEAR_IN.1,
            )
        }
        How::Ring { leg, k, of, up } => {
            let out = settle.legs.get(leg).copied().unwrap_or(0.0) * (1.0 - share(t, GEAR_UP));
            let rise = up * share(t, GEAR_UP) + GEAR_DEPTH * share(t, GEAR_IN)
                - out * *k as f32 / *of as f32;
            let narrow = RING_NARROWS.powi(*k as i32);
            (
                Transform {
                    translation: rest.translation + Vec3::Y * rise,
                    scale: rest.scale * Vec3::new(narrow, 1.0, narrow),
                    ..*rest
                },
                t < GEAR_IN.1 && out > 0.02,
            )
        }
        How::Plate {
            k,
            of,
            step,
            hinge,
            axis,
        } => {
            let out = (1.0 - share(t, ROLL)) * *of as f32 - (*k - 1) as f32;
            let mut at = rest.with_translation(
                rest.translation + *step * ((*k - 1) as f32 + out.clamp(0.0, 1.0)),
            );
            let swung = settle.steps * (1.0 - share(t, STEPS_FOLD));
            at.rotate_around(*hinge, Quat::from_axis_angle(*axis, swung));
            (at, t < ROLL.1 && out > 0.0)
        }
    }
}

/// The button's words while a companion is still coming aboard: not pressed.
const WAITING: &str = "Crew boarding...";
/// Metres from the ship's middle within which one on foot is aboard it.
const BORNE_WITHIN: f32 = 45.0;
/// Its words while what is fitted cannot lift it: not pressed.
const GROUNDED: &str = "Grounded: short of power";

/// On a player sat in one of the ship's chairs: the button's words. Flown,
/// it is offered near enough the ground to come down.
#[allow(clippy::too_many_arguments)]
fn asked(
    launch: &Launch,
    rig: Option<&Rig>,
    sat: Option<&Sitting>,
    parents: &Query<&ChildOf>,
    flown: Option<&Ship>,
    crew_ready: bool,
    spot: &crate::craft::landing::LandingSpot,
    grounded: bool,
) -> Option<&'static str> {
    let (rig, sat) = (rig?, sat?);
    let aboard = parents.get(sat.chair).is_ok_and(|p| p.parent() == rig.hull);
    if !aboard || sat.rising.is_some() || launch.moving() {
        return None;
    }
    match (launch.aloft(), flown) {
        (true, Some(ship)) if ship.clearance() <= LAND_FROM => match spot.misfit {
            Some(misfit) => Some(misfit.words()),
            None => Some("Land (L)"),
        },
        (true, _) => None,
        (false, _) if grounded => Some(GROUNDED),
        (false, _) if !crew_ready => Some(WAITING),
        (false, _) => Some("Prepare to launch"),
    }
}

/// The button's place, as the screens are laid out.
fn button_at(window: &Window) -> Rect {
    let room = ui::room(window);
    Rect::from_center_size(
        Vec2::new(room.x * 0.5, room.y - 130.0),
        Vec2::new(240.0, 44.0),
    )
}

type Flown<'w, 's> = Query<'w, 's, &'static Ship, (With<Starship>, Without<Parked>)>;
type Crew<'w, 's> = Query<
    'w,
    's,
    (Has<Sitting>, Has<crate::actors::crew::Boarding>),
    With<crate::actors::people::Ally>,
>;

#[allow(clippy::too_many_arguments)]
fn press(
    press: Res<Press>,
    mut launch: ResMut<Launch>,
    rig: Option<Res<Rig>>,
    sat: Query<&Sitting, With<Player>>,
    parents: Query<&ChildOf>,
    flown: Flown,
    crew: Crew,
    window: Query<&Window, With<PrimaryWindow>>,
    spot: Res<crate::craft::landing::LandingSpot>,
    ships: Res<crate::craft::aboard::Ships>,
    ashore: Res<crate::actors::robot::Ashore>,
) {
    if !press.clicked {
        return;
    }
    let Ok(window) = window.single() else {
        return;
    };
    let words = asked(
        &launch,
        rig.as_deref(),
        sat.single().ok(),
        &parents,
        flown.single().ok(),
        crate::actors::crew::ready(&crew) && !ashore.0,
        &spot,
        ships.grounded.is_some(),
    );
    if words.is_none_or(|w| w == WAITING || w == GROUNDED) || (launch.aloft() && !spot.fits()) {
        return;
    }
    let Some(pointer) = window.cursor_position().map(ui::laid) else {
        return;
    };
    if button_at(window).contains(pointer) {
        match launch.aloft() {
            true => launch.asked_down = true,
            false => launch.way = 1.0,
        }
    }
}

/// L, flying near the ground over a spot it fits, lands.
fn land_key(
    keys: Res<ButtonInput<KeyCode>>,
    mut launch: ResMut<Launch>,
    flown: Flown,
    spot: Res<crate::craft::landing::LandingSpot>,
) {
    if keys.just_pressed(KeyCode::KeyL)
        && flown.single().is_ok_and(|s| s.clearance() <= LAND_FROM)
        && spot.fits()
    {
        launch.asked_down = true;
    }
}

type Root<'a> = (
    &'a mut Transform,
    &'a mut Ship,
    Has<Parked>,
    Option<&'a crate::craft::state::ShipState>,
);
type Pilot<'a> = (Entity, &'a Body, Option<&'a Aboard>);

/// The ship's parts posed for where it is in its launch; up, the helm the
/// seated player's, and down from wherever it was flown when they ask.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn play(
    mut commands: Commands,
    time: Res<Time>,
    mut launch: ResMut<Launch>,
    rig: Option<ResMut<Rig>>,
    orbit: Res<Orbit>,
    mut frames: MessageWriter<Frame>,
    (spatial, bodies): (SpatialQuery, Query<&ColliderOf>),
    (assets, extras): (Res<AssetServer>, Query<Entity, With<Extra>>),
    mut root: Query<Root, (With<Starship>, Without<Moving>, Without<Hulled>)>,
    hulls: Query<
        &Transform,
        (
            Without<Starship>,
            Without<Moving>,
            Without<Hulled>,
            Without<Player>,
        ),
    >,
    mut parts: Query<
        (&Moving, &mut Transform, &mut Visibility),
        (Without<Starship>, Without<Hulled>),
    >,
    mut colliders: Query<
        (&Part, &mut Transform),
        (With<Hulled>, Without<Moving>, Without<Starship>),
    >,
    pilot: Query<Pilot, (With<Player>, With<Sitting>)>,
) {
    let Some(mut rig) = rig else {
        return;
    };
    let Ok((mut at, mut ship, parked, state)) = root.get_mut(rig.root) else {
        return;
    };
    if launch.asked_down && !parked {
        let ours = |e: Entity| bodies.get(e).is_ok_and(|of| of.body == rig.root);
        if let (Ok(hull), Some(shape)) = (hulls.get(rig.hull), crate::craft::starship::laid_out()) {
            let level = Quat::from_rotation_y(ship.heading);
            let mut landed = Transform {
                rotation: level,
                ..*at
            };
            let laid = landed.mul_transform(*hull);
            let feet: Vec<Vec3> = shape
                .feet
                .iter()
                .map(|f| laid.transform_point(Vec3::new(f.x, shape.sole, f.y)))
                .collect();
            let grounds: Vec<f32> = feet
                .iter()
                .filter_map(|f| floor_under(&spatial, &ours, *f))
                .collect();
            let stood = crate::craft::landing::footing(&feet, &grounds);
            match &stood {
                Some(stood) => landed = stood.stand(landed),
                None => {
                    if let Some(ground) = grounds.iter().copied().reduce(f32::max) {
                        landed.translation.y += ground - feet[0].y;
                    }
                }
            }
            let ground = |at: Vec3| floor_under(&spatial, &ours, at).unwrap_or(at.y);
            rig.settle = match stood {
                Some(stood) => settle(
                    &parts,
                    landed.mul_transform(*hull),
                    shape,
                    &stood.reach,
                    ground,
                ),
                None => Settle::default(),
            };
            let reach: Vec<f32> = rig.settle.legs.values().copied().collect();
            for extra in &extras {
                commands.entity(extra).try_despawn();
            }
            let_out(&mut commands, &assets, &parts, &rig.settle, rig.hull);
            info!(
                "landing: leant {:.1} degrees, legs reach {reach:.2?} m, ramp {:.1} and gangway {:.1} degrees off rest, {} plates rolled out",
                (landed.rotation * Vec3::Y)
                    .angle_between(Vec3::Y)
                    .to_degrees(),
                rig.settle.ramp,
                rig.settle.steps.to_degrees(),
                rig.settle.plates,
            );
            rig.landed = landed;
            rig.risen = *at;
            ship.velocity = Vec3::ZERO;
            commands.entity(rig.root).insert(Parked);
            if let Ok((who, body, Some(aboard))) = pilot.single() {
                crate::craft::ship::disembark(&mut commands, &mut frames, who, aboard, body);
            }
            launch.t = LENGTH;
            launch.way = -1.0;
        }
    }
    launch.asked_down = false;
    let locked = state.is_some_and(|s| s.contains(crate::craft::state::ShipState::LOCKED));
    let shut = match locked {
        true => DOOR.1,
        false => 0.0,
    };
    let was = launch.shut;
    let step = time.delta_secs();
    launch.shut = (launch.shut + (shut - launch.shut).clamp(-step, step)).clamp(0.0, DOOR.1);
    if !launch.moving() {
        if launch.shut != was {
            pose_all(
                &mut parts,
                &mut colliders,
                launch.t,
                launch.shut,
                &rig.settle,
            );
        }
        if parked {
            if launch.lingered < LINGER {
                launch.lingered += time.delta_secs();
                if launch.lingered >= LINGER {
                    commands.remove_resource::<Cinematic>();
                }
            }
        } else {
            commands.remove_resource::<Cinematic>();
        }
        return;
    }
    commands.insert_resource(Cinematic);
    launch.lingered = 0.0;
    launch.t = (launch.t + launch.way * time.delta_secs()).clamp(0.0, LENGTH);
    let up = share(launch.t, RISE);
    *at = Transform {
        translation: rig.landed.translation.lerp(rig.risen.translation, up),
        rotation: rig.landed.rotation.slerp(rig.risen.rotation, up),
        ..rig.landed
    };
    if launch.t == LENGTH && launch.way > 0.0 {
        // Up: the helm is the seated player's.
        let nose = at.rotation * Vec3::NEG_Z;
        ship.heading = (-nose.x).atan2(-nose.z);
        ship.velocity = Vec3::ZERO;
        commands.entity(rig.root).remove::<Parked>();
        if let Ok((who, body, None)) = pilot.single() {
            crate::craft::ship::embark(
                &mut commands,
                &mut frames,
                &orbit,
                who,
                body,
                rig.root,
                &ship,
            );
        }
    }
    if launch.t == 0.0 || launch.t == LENGTH {
        launch.way = 0.0;
        if launch.t == 0.0 {
            rig.risen = risen_from(&rig.landed);
        }
    }
    pose_all(
        &mut parts,
        &mut colliders,
        launch.t,
        launch.shut,
        &rig.settle,
    );
    if launch.t >= LENGTH && launch.way >= 0.0 {
        for extra in &extras {
            commands.entity(extra).try_despawn();
        }
    }
}

/// Every moving part posed `t` seconds in, its ramp, gangway and door no
/// less than `shut`, and their colliders after them.
#[allow(clippy::type_complexity)]
fn pose_all(
    parts: &mut Query<
        (&Moving, &mut Transform, &mut Visibility),
        (Without<Starship>, Without<Hulled>),
    >,
    colliders: &mut Query<
        (&Part, &mut Transform),
        (With<Hulled>, Without<Moving>, Without<Starship>),
    >,
    t: f32,
    shut: f32,
    settle: &Settle,
) {
    for (moving, mut part, mut seen) in parts.iter_mut() {
        let at = match moving.how {
            How::Ramp | How::Step { .. } | How::Plate { .. } | How::Door { .. } => t.max(shut),
            _ => t,
        };
        let (now, shown) = pose(&moving.how, &moving.rest, at, settle);
        *part = now;
        seen.set_if_neq(match shown {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
    sync_moving(parts, colliders);
}

/// The rings each leg lets down and the plates the gangway rolls out for
/// this landing, under the hull, hidden until their turn.
#[allow(clippy::type_complexity)]
fn let_out(
    commands: &mut Commands,
    assets: &AssetServer,
    parts: &Query<(&Moving, &mut Transform, &mut Visibility), (Without<Starship>, Without<Hulled>)>,
    settle: &Settle,
    hull: Entity,
) {
    let Some(scene) = crate::craft::starship::scene() else {
        return;
    };
    let model = |piece: &str| {
        let gltf = &scene.pieces.get(piece)?.gltf;
        Some(assets.load(GltfAssetLabel::Scene(0).from_asset(format!("{}/{gltf}", scene.folder))))
    };
    let mut struts: HashMap<(i32, i32), (Transform, f32)> = HashMap::new();
    for (moving, ..) in parts {
        if let How::Gear {
            up,
            leg,
            foot: false,
        } = moving.how
        {
            let lowest = struts.entry(leg).or_insert((moving.rest, up));
            if moving.rest.translation.y < lowest.0.translation.y {
                *lowest = (moving.rest, up);
            }
        }
    }
    if let Some(ring) = model(RING) {
        for (leg, reach) in &settle.legs {
            let (Some((rest, up)), of) = (struts.get(leg), rings(*reach)) else {
                continue;
            };
            for k in 1..=of {
                commands.spawn((
                    Name::new("landing gear ring"),
                    Extra,
                    Moving {
                        how: How::Ring {
                            leg: *leg,
                            k,
                            of,
                            up: *up,
                        },
                        rest: *rest,
                    },
                    *rest,
                    Visibility::Hidden,
                    WorldAssetRoot(ring.clone()),
                    ChildOf(hull),
                ));
            }
        }
    }
    let last = parts
        .iter()
        .filter(|(m, ..)| matches!(m.how, How::Step { .. }))
        .min_by(|a, b| a.0.rest.translation.y.total_cmp(&b.0.rest.translation.y));
    if let (Some(plate), Some((moving, ..))) = (model(GANGWAY), last)
        && let How::Step { hinge, axis, .. } = moving.how
    {
        let step = gangway_step(parts);
        for k in 1..=settle.plates {
            commands
                .spawn((
                    Name::new("gangway plate"),
                    Extra,
                    Moving {
                        how: How::Plate {
                            k,
                            of: settle.plates,
                            step,
                            hinge,
                            axis,
                        },
                        rest: moving.rest,
                    },
                    moving.rest,
                    Visibility::Hidden,
                    WorldAssetRoot(plate.clone()),
                    ChildOf(hull),
                ))
                .with_child((
                    avian3d::prelude::Collider::cuboid(PLATE.x, PLATE.y, PLATE.z),
                    avian3d::prelude::CollisionLayers::new(
                        Layer::Prop,
                        avian3d::prelude::LayerMask::ALL,
                    ),
                    Transform::from_translation(PLATE / 2.0),
                ));
        }
    }
}

/// How the gear and ramps meet the ground under the ship stood at `frame`
/// (its laid-out frame): each leg's foot reaching as far as `reach` has the
/// foot nearest it, and the ramp's edge and the gangway's lowest plate swung
/// down or up onto `ground` as they stand over the soles at rest.
#[allow(clippy::type_complexity)]
fn settle(
    parts: &Query<(&Moving, &mut Transform, &mut Visibility), (Without<Starship>, Without<Hulled>)>,
    frame: Transform,
    shape: &crate::craft::starship::Shape,
    reach: &[f32],
    ground: impl Fn(Vec3) -> f32,
) -> Settle {
    let mut settled = Settle::default();
    let off = |hull: Vec3, over: f32| {
        let at = frame.transform_point(hull);
        at.y - ground(at) - over
    };
    let lowest_plate = parts
        .iter()
        .filter(|(m, ..)| matches!(m.how, How::Step { .. }))
        .min_by(|a, b| a.0.rest.translation.y.total_cmp(&b.0.rest.translation.y));
    for (moving, ..) in parts {
        let rest = moving.rest;
        match &moving.how {
            How::Gear {
                leg, foot: true, ..
            } => {
                let at = Vec2::new(leg.0 as f32, leg.1 as f32) / 10.0;
                let nearest = shape
                    .feet
                    .iter()
                    .zip(reach)
                    .min_by(|a, b| a.0.distance(at).total_cmp(&b.0.distance(at)));
                if let Some((_, r)) = nearest {
                    settled.legs.insert(*leg, *r);
                }
            }
            How::Ramp => {
                let tip = |degrees: f32| {
                    rest.translation
                        + rest.rotation * Quat::from_rotation_x(degrees.to_radians()) * RAMP_TIP
                };
                let over = tip(0.0).y - shape.sole;
                settled.ramp = swing(|d| off(tip(d), over), RAMP_GIVE);
            }
            _ => {}
        }
    }
    if let Some((plate, ..)) = lowest_plate
        && let How::Step { hinge, axis, .. } = &plate.how
    {
        let corner = (0..8)
            .map(|k| {
                let c = Vec3::new(
                    if k & 1 == 0 { 0.0 } else { PLATE.x },
                    if k & 2 == 0 { 0.0 } else { PLATE.y },
                    if k & 4 == 0 { 0.0 } else { PLATE.z },
                );
                plate.rest.transform_point(c)
            })
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap_or(plate.rest.translation);
        let over = corner.y - shape.sole;
        let step = gangway_step(parts);
        // The fewest plates rolled out past the last that, swung within its
        // give, bring the gangway's edge to the ground.
        let mut best = (f32::MAX, 0, 0.0);
        for plates in 0..=PLATES {
            let low = corner + step * plates as f32;
            let edge = |turn: f32| *hinge + Quat::from_axis_angle(*axis, turn) * (low - *hinge);
            let turn = swing(|r| off(edge(r), over), STEPS_GIVE.to_radians());
            let miss = off(edge(turn), over).abs();
            if miss < best.0 - 0.05 {
                best = (miss, plates, turn);
            }
        }
        (_, settled.plates, settled.steps) = best;
    }
    settled
}

/// The gangway's plates' way down, one to the next, as laid out.
#[allow(clippy::type_complexity)]
fn gangway_step(
    parts: &Query<(&Moving, &mut Transform, &mut Visibility), (Without<Starship>, Without<Hulled>)>,
) -> Vec3 {
    let mut ys: Vec<Vec3> = parts
        .iter()
        .filter(|(m, ..)| matches!(m.how, How::Step { .. }))
        .map(|(m, ..)| m.rest.translation)
        .collect();
    ys.sort_by(|a, b| b.y.total_cmp(&a.y));
    match ys[..] {
        [.., a, b] => b - a,
        _ => Vec3::ZERO,
    }
}

/// The colliders of the moving parts kept where their placements now are.
#[allow(clippy::type_complexity)]
fn sync_moving(
    parts: &Query<(&Moving, &mut Transform, &mut Visibility), (Without<Starship>, Without<Hulled>)>,
    colliders: &mut Query<
        (&Part, &mut Transform),
        (With<Hulled>, Without<Moving>, Without<Starship>),
    >,
) {
    for (part, mut at) in colliders.iter_mut() {
        if let Ok((_, placed, _)) = parts.get(part.0) {
            *at = Transform {
                scale: placed.scale.abs(),
                ..*placed
            };
        }
    }
}

/// The highest ground under the ship's feet, its root at `at` and its hull
/// at `hull` under it, if it would stand there with each foot over
/// something of the world's within `reach`.
pub fn footed(
    spatial: &SpatialQuery,
    ours: &dyn Fn(Entity) -> bool,
    hull: Transform,
    at: Transform,
    reach: f32,
) -> Option<f32> {
    let shape = crate::craft::starship::laid_out()?;
    let laid = at.mul_transform(hull);
    let feet: Vec<Vec3> = (shape.feet.iter())
        .map(|f| laid.transform_point(Vec3::new(f.x, shape.sole, f.y)))
        .collect();
    let grounds: Option<Vec<f32>> = (feet.iter())
        .map(|foot| {
            let from = *foot + Vec3::Y * 2.0;
            spatial
                .cast_ray_predicate(
                    from,
                    Dir3::NEG_Y,
                    reach + 2.0,
                    true,
                    &SpatialQueryFilter::from_mask(Layer::Prop),
                    &|e| !ours(e),
                )
                .map(|hit| from.y - hit.distance)
        })
        .collect();
    let grounds = grounds?;
    crate::craft::landing::footing(&feet, &grounds)?;
    grounds.into_iter().reduce(f32::max)
}

/// The ground's top under `at`, past the ship's own colliders.
pub fn floor_under(spatial: &SpatialQuery, ours: &dyn Fn(Entity) -> bool, at: Vec3) -> Option<f32> {
    let from = at + Vec3::Y * 2.0;
    spatial
        .cast_ray_predicate(
            from,
            Dir3::NEG_Y,
            4000.0,
            true,
            &SpatialQueryFilter::from_mask(Layer::Prop),
            &|e| !ours(e),
        )
        .map(|hit| from.y - hit.distance)
        .or_else(|| {
            Some(crate::world::terrain::height(at.x, at.z).max(crate::world::terrain::waterline()))
        })
}

#[derive(Component)]
struct Offer;

/// The button, while there is one to press.
#[allow(clippy::too_many_arguments)]
fn offer(
    mut commands: Commands,
    launch: Res<Launch>,
    rig: Option<Res<Rig>>,
    sat: Query<&Sitting, With<Player>>,
    parents: Query<&ChildOf>,
    window: Query<&Window, With<PrimaryWindow>>,
    shown: Query<Entity, With<Offer>>,
    (flown, crew, spot, ships, ashore): (
        Flown,
        Crew,
        Res<crate::craft::landing::LandingSpot>,
        Res<crate::craft::aboard::Ships>,
        Res<crate::actors::robot::Ashore>,
    ),
    mut was: Local<Option<(&'static str, Vec2)>>,
) {
    let Ok(window) = window.single() else {
        return;
    };
    let words = asked(
        &launch,
        rig.as_deref(),
        sat.single().ok(),
        &parents,
        flown.single().ok(),
        crate::actors::crew::ready(&crew) && !ashore.0,
        &spot,
        ships.grounded.is_some(),
    );
    let now = words.map(|w| (w, ui::room(window)));
    if *was == now {
        return;
    }
    *was = now;
    for e in &shown {
        commands.entity(e).despawn();
    }
    let Some(words) = words else {
        return;
    };
    ui::fit(window);
    let root = commands
        .spawn((
            Offer,
            Name::new("launch offer"),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ))
        .id();
    ui::button(&mut commands, root, button_at(window), words, ui::INK);
}

/// The street's spots under the ship, standing, taken out of the citizens'
/// ways; given back once it is up, and taken again wherever it comes down.
fn keep_off(
    launch: Res<Launch>,
    rig: Option<Res<Rig>>,
    transforms: Query<&Transform>,
    mut spots: ResMut<crate::actors::people::citizens::Spots>,
    mut taken: Local<Option<crate::actors::people::citizens::Taken>>,
    mut moved: MessageReader<Rebased>,
) {
    for by in moved.read() {
        taken.carry(by);
    }
    let (Some(rig), Some(shape)) = (rig, crate::craft::starship::laid_out()) else {
        return;
    };
    let standing = !launch.moving() && launch.t == 0.0;
    match (standing, taken.is_some()) {
        (true, false) if spots.made() => {
            let Some(laid) = rig.frame(&transforms) else {
                return;
            };
            let half = shape.half + STREET_MARGIN;
            let corners = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].map(|(x, z)| {
                let local = shape.middle + half * Vec2::new(x, z);
                laid.transform_point(Vec3::new(local.x, shape.sole, local.y))
                    .xz()
            });
            let area = corners
                .iter()
                .fold(Rect::from_corners(corners[0], corners[0]), |r, c| {
                    r.union_point(*c)
                });
            *taken = Some(spots.take(area));
        }
        (false, true) => {
            if let Some(back) = taken.take() {
                spots.give_back(back);
            }
        }
        _ => {}
    }
}

/// On what rides the ship while it is off the ground: where it is in the
/// ship's frame. Its own flying is overruled, not stopped: put back there
/// each frame after the rest have moved, it is borne along as if the ship
/// held it, and nothing of it has to keep up with a ship at 60 m/s.
#[derive(Component)]
pub struct Riding(Transform);

/// The drones stowed where they are as the ship leaves the ground, and let
/// go once it is down.
#[allow(clippy::type_complexity)]
fn stow(
    mut commands: Commands,
    launch: Res<Launch>,
    rig: Option<Res<Rig>>,
    ships: Query<&Transform, With<Starship>>,
    loose: Query<(Entity, &Transform), (With<crate::craft::drone::Drone>, Without<Riding>)>,
    riding: Query<Entity, With<Riding>>,
) {
    let Some(rig) = rig else {
        return;
    };
    let Ok(ship) = ships.get(rig.root) else {
        return;
    };
    if launch.t == 0.0 && !launch.moving() {
        for rider in &riding {
            commands.entity(rider).remove::<Riding>();
        }
        return;
    }
    let into = ship.compute_affine().inverse();
    for (drone, at) in &loose {
        let local = Transform {
            translation: into.transform_point3(at.translation),
            rotation: ship.rotation.inverse() * at.rotation,
            scale: at.scale,
        };
        commands.entity(drone).insert(Riding(local));
    }
}

/// Aloft, the player stood from the ship's chairs leaves the helm to the
/// ship; sat in one again, it is theirs.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn helm(
    mut commands: Commands,
    mut frames: MessageWriter<Frame>,
    orbit: Res<Orbit>,
    launch: Res<Launch>,
    rig: Option<Res<Rig>>,
    ships: Query<&Ship, Without<Parked>>,
    parents: Query<&ChildOf>,
    player: Query<(Entity, &Body, Option<&Aboard>, Option<&Sitting>), With<Player>>,
) {
    let (Some(rig), false) = (rig, launch.moving()) else {
        return;
    };
    let (Ok(ship), Ok((who, body, aboard, sat))) = (ships.get(rig.root), player.single()) else {
        return;
    };
    let at_helm = sat.is_some_and(|sat| {
        sat.sat() && parents.get(sat.chair).is_ok_and(|p| p.parent() == rig.hull)
    });
    match aboard {
        Some(aboard) if sat.is_none() => {
            crate::craft::ship::disembark(&mut commands, &mut frames, who, aboard, body);
        }
        None if at_helm => crate::craft::ship::embark(
            &mut commands,
            &mut frames,
            &orbit,
            who,
            body,
            rig.root,
            ship,
        ),
        _ => {}
    }
}

/// How the flown ship bore the player on foot this frame, for the eye to be
/// borne the same.
#[derive(Resource, Default)]
pub struct Borne(pub Option<bevy::math::Affine3A>);

/// On foot aboard the flown ship, the player is borne as it moves and turns.
#[allow(clippy::type_complexity)]
fn aboard(
    rig: Option<Res<Rig>>,
    ships: Query<&Transform, (With<Starship>, Without<Parked>, Without<Player>)>,
    mut player: Query<&mut Transform, (With<Player>, Without<Sitting>, Without<Aboard>)>,
    mut moved: MessageReader<Rebased>,
    mut borne: ResMut<Borne>,
    mut was: Local<Option<Transform>>,
) {
    borne.0 = None;
    // The world moved under both: what the ship was is carried with it.
    for by in moved.read() {
        if let Some(was) = was.as_mut() {
            was.translation.carry(by);
            was.rotation = Quat::from_rotation_y(by.yaw()) * was.rotation;
        }
    }
    let Some(ship) = rig.and_then(|rig| ships.get(rig.root).ok()) else {
        *was = None;
        return;
    };
    let before = was.replace(*ship);
    let (Some(before), Ok(mut at)) = (before, player.single_mut()) else {
        return;
    };
    if before == *ship || at.translation.distance(before.translation) > BORNE_WITHIN {
        return;
    }
    let level = |t: &Transform| {
        Transform::from_translation(t.translation)
            .with_rotation(Quat::from_rotation_y(t.rotation.to_euler(EulerRot::YXZ).0))
    };
    let (now, then) = (level(ship), level(&before));
    let by = now.compute_affine() * then.compute_affine().inverse();
    borne.0 = Some(by);
    at.translation = by.transform_point3(at.translation);
    at.rotation = (now.rotation * then.rotation.inverse() * at.rotation).normalize();
}

/// Each rider put where it rides, last.
fn ride(
    rig: Option<Res<Rig>>,
    ships: Query<&Transform, (With<Starship>, Without<Riding>)>,
    mut riders: Query<(&Riding, &mut Transform)>,
) {
    let Some(rig) = rig else {
        return;
    };
    let Ok(ship) = ships.get(rig.root) else {
        return;
    };
    for (Riding(local), mut at) in &mut riders {
        *at = ship.mul_transform(*local);
    }
}

/// The eye out where the whole ship is seen, from the first stand with a
/// clear sight of it.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn watch(
    cinematic: Option<Res<Cinematic>>,
    rig: Option<Res<Rig>>,
    spatial: SpatialQuery,
    bodies: Query<&ColliderOf>,
    transforms: Query<&Transform, Without<Eye>>,
    mut eye: Query<(&mut Transform, &mut Projection), With<Eye>>,
    launch: Res<Launch>,
    mut stand: Local<Option<(usize, Vec3)>>,
    mut moved: MessageReader<Rebased>,
    (time, sway): (Res<Time>, Option<Res<crate::actors::camera::Sway>>),
) {
    for by in moved.read() {
        if let Some((_, way)) = stand.as_mut() {
            *way = by.way(*way);
        }
    }
    let (Some(_), Some(rig)) = (cinematic, rig) else {
        *stand = None;
        return;
    };
    let (Some(laid), Ok((mut at, mut lens)), Some(shape)) = (
        rig.frame(&transforms),
        eye.single_mut(),
        crate::craft::starship::laid_out(),
    ) else {
        return;
    };
    let middle = laid.transform_point(Vec3::new(shape.middle.x, shape.sole + 4.0, shape.middle.y));
    let shot = SHOTS
        .iter()
        .rposition(|(from, ..)| launch.t >= *from)
        .unwrap_or(0);
    if stand.is_none_or(|(was, _)| was != shot) {
        let (_, toward, off, ups) = SHOTS[shot];
        let ours = |e: Entity| bodies.get(e).is_ok_and(|of| of.body == rig.root);
        let filter = SpatialQueryFilter::from_mask(Layer::Prop);
        let flat = laid.rotation * toward.normalize();
        let ways: Vec<Vec3> = ups
            .iter()
            .flat_map(|up| {
                WATCH_TURNS.iter().map(move |turn| {
                    let round = Quat::from_rotation_y(turn.to_radians()) * flat;
                    let up = up.to_radians();
                    (round * up.cos() + Vec3::Y * up.sin()) * off
                })
            })
            .collect();
        let clear = |way: &&Vec3| {
            let Ok(dir) = Dir3::new(**way) else {
                return false;
            };
            spatial
                .cast_ray_predicate(middle, dir, way.length(), true, &filter, &|e| !ours(e))
                .is_none()
        };
        let way = ways.iter().find(clear).or(ways.first()).copied();
        *stand = Some((shot, way.unwrap_or(Vec3::Y * off)));
    }
    let way = stand.map_or(Vec3::Y, |(_, way)| way);
    let stood = middle + way;
    let shaken = sway.map_or(Quat::IDENTITY, |sway| {
        sway.turn(time.elapsed_secs_wrapped())
    });
    *at = Transform::from_translation(stood).looking_at(middle, Vec3::Y);
    at.rotation *= shaken;
    if let Projection::Perspective(lens) = &mut *lens {
        lens.fov = WATCH_FOV.to_radians();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A swing finds the turn that brings an edge down onto the ground, or
    /// stops at its give when the ground is past it.
    #[test]
    fn a_ramp_swings_onto_the_ground_within_its_give() {
        let edge = |over: f32| move |d: f32| d.to_radians().sin() * 6.0 - over;
        let turn = swing(edge(-1.0), RAMP_GIVE);
        assert!((turn.to_radians().sin() * 6.0 + 1.0).abs() < 1e-3, "{turn}");
        assert!(swing(edge(0.0), RAMP_GIVE).abs() < 1e-3);
        assert_eq!(swing(edge(-5.0), RAMP_GIVE), -RAMP_GIVE);
        assert_eq!(swing(edge(5.0), RAMP_GIVE), RAMP_GIVE);
    }

    /// Risen off ground it leant on, it comes up level, turned as it stood.
    #[test]
    fn it_rises_level_off_a_lean() {
        let landed = Transform::from_xyz(3.0, 10.0, -4.0)
            .with_rotation(Quat::from_rotation_x(0.08) * Quat::from_rotation_y(1.2));
        let risen = risen_from(&landed);
        assert!((risen.rotation * Vec3::Y).angle_between(Vec3::Y) < 1e-4);
        let nose = |q: Quat| (q * Vec3::NEG_Z).with_y(0.0).normalize();
        assert!(nose(risen.rotation).angle_between(nose(landed.rotation)) < 0.02);
        assert!((risen.translation.y - landed.translation.y - LIFT).abs() < 1e-4);
    }

    /// A short reach is the foot alone; past it, enough rings that none
    /// drops further than it may below the one over it.
    #[test]
    fn a_leg_lets_down_rings_enough_for_its_reach() {
        assert_eq!(rings(0.0), 0);
        assert_eq!(rings(FOOT_SLIDES), 0);
        for reach in [0.5, 1.3, 1.31, 2.6] {
            let of = rings(reach);
            assert!(
                of >= 1 && reach / of as f32 <= RING_DROP + 1e-4,
                "{reach}: {of}"
            );
        }
        assert_eq!(rings(crate::craft::landing::REACH), 2);
    }
}
