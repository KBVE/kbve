//! The fighter: a `docs/vehicledb` frame fitted with `docs/itemdb` modules,
//! parked beside the player, boarded with F and flown over the terrain.
//!
//! How fast it goes, how quickly it gets there and how hard it turns are the
//! stats `kbve_registry::fit` sums from the rows, never numbers here, so a
//! module refitted is a different ship to fly.
//!
//! It carries its momentum: the keys push it along its own axes and drag
//! holds it to the speed the fit gives, so a fast turn slides before it
//! grips. Aboard, W and S push ahead and brake, A and D turn, Q and E slide
//! to port and starboard, Space climbs, Ctrl descends and Shift boosts. Let
//! go, the jets push against whatever drift is left. It lands where it comes
//! down, and F lets the pilot out once it is down and stopped.
//!
//! The mouse flies it too. Aboard, the cursor is locked and the mouse aims
//! the camera, no button held: the ship turns toward where it looks, and
//! climbs or descends as the aim is raised or lowered from level (a level
//! aim holds its height). The keys add to the aim; A and D swing the aim
//! round with the ship. Alt held frees the cursor; out of the ship it is
//! free again.

use avian3d::prelude::SimpleCollider;
use avian3d::prelude::{
    Collider, ColliderConstructor, ColliderConstructorHierarchy, ColliderConstructorHierarchyReady,
    ColliderDisabled, ColliderOf, CollisionLayers, LayerMask, MoveAndSlide, MoveAndSlideConfig,
    MoveAndSlideHitResponse, RigidBody, RigidBodyColliders, SpatialQuery, SpatialQueryFilter,
};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use kbve_proto::kbve::vehicle::v1::{Fit, VehicleStat};

use crate::actors::camera::{Followed, Frame, Orbit};
use crate::actors::people::Player;
use crate::craft::jets::Thrust;
use crate::places::solid::{Body, Layer};
use crate::world::planet::Globe;
use crate::world::space::{BACK_AT, Bodies, SPACE_AT, Space};
use crate::world::terrain::{SEA, height, waterline};

/// The frame this flies as, and where its model is under `assets/`.
const FRAME: &str = "fighter";
pub(crate) const MODEL: &str = "ships/fighter/fighter.glb";

/// Metres to a vehicledb world unit. The rows are written in rareicon's
/// units, where the airship's 270 is three times a run; read here as metres
/// a second that is a jet, and at a tenth it is a fast small craft.
pub(crate) const METRES_A_UNIT: f32 = 0.1;
/// Of its forward push, what its other jets give: braking, sliding and
/// climbing are weaker than the mains.
const BRAKE_SHARE: f32 = 0.8;
const SLIDE_SHARE: f32 = 0.5;
const CLIMB_SHARE: f32 = 0.6;
/// Diving, its weight is with its jets: pushed down harder, and held back
/// less, it sinks at some three fifths of its top speed rather than a quarter.
const DIVE_SHARE: f32 = 0.9;
const DIVE_GRIP: f32 = 1.5;
/// How much harder drag holds its drift aside and up or down than its way
/// ahead: a fast turn slides, then grips.
const GRIP: f32 = 2.5;
/// Shift: more push, and so a higher top speed.
const BOOST: f32 = 2.4;
/// Of its top speed, the drift past which the jets push back unasked.
const ASSIST: f32 = 0.6;
/// How far its nose tips with its climb, at most, and how far it banks into a
/// slide.
const PITCH: f32 = 0.5;
const SLIDE_BANK: f32 = 0.3;
/// How fast the chase camera swings in behind, and the tilt it settles to.
const CHASE: f32 = 2.5;
/// Shift with Q or E: a full roll to that side, how long it takes, how hard
/// it throws the ship aside (of its top speed), and how long before the next.
const ROLL_TIME: f32 = 0.6;
const ROLL_KICK: f32 = 0.6;
const ROLL_COOLDOWN: f32 = 1.5;
const CHASE_PITCH: f32 = 0.25;
/// Of its chase distance, how near and far a scroll brings the eye in flight.
const CHASE_REACH: (f32, f32) = (0.4, 2.5);
/// On the ground, how fast it stops sliding when nothing pushes it.
const GROUND_GRIP: f32 = 6.0;
/// Of its turn stat, how fast it turns sitting on the ground.
const GROUND_TURN: f32 = 0.3;
/// How far it banks into a full turn, and how fast it gets there.
const BANK: f32 = 0.5;
const BANK_RATE: f32 = 4.0;
/// Clear of the ground while flying, and how far above it still counts as
/// down for getting out.
const FLYING_CLEAR: f32 = 1.5;
const DOWN: f32 = 0.3;
/// Metres a second under which it counts as stopped.
const STOPPED: f32 = 1.0;
/// How near the player must be to climb in, and how far off they get out.
const REACH: f32 = 8.0;
const STEP_OFF: f32 = 7.0;
/// Where the orbit stands while flying: a ten-metre ship at a figure's
/// distance fills the screen.
const FLYING_DISTANCE: f32 = 30.0;
/// How far from the world's origin it may come down out of the air in place:
/// further, the world is laid again under it first (`anchor`).
const COMES_DOWN_NEAR: f32 = 8_000.0;
/// By a station out of the air, the most clearance it gears by.
const DOCKING_CLEAR: f32 = 400.0;
/// By a station, how near it is held to docking pace; further off it is
/// geared by how far it is from the station.
const DOCKING_SLOW: f32 = 1_500.0;
/// Metres up past which it gains no more speed.
const GEARS_TO: f64 = 20_000_000.0;
/// Metres up by which its climb is as strong as its way ahead.
const CLIMBS_FREE: f32 = 2_000.0;
/// Metres up for which it gains its ground speed again.
const GEARED: f32 = 300.0;
/// Metres of a ship's underside left out of its sweep, so it skims what it
/// flies low over rather than catching on it, and metres it keeps off what
/// it meets.
const SKIMS: f32 = 1.5;
const SKIN: f32 = 0.1;
/// Metres deep into a wall a turn may swing its ends and still be pushed out.
const TURNS_INTO: f32 = 4.0;
/// Metres a second the clearance it gears by may rise beyond its own climb.
/// Its clearance is what is under it, and over the city that changes at
/// once: across a gap between decks, or past the city's edge, the ground
/// was 3.5 km down, the gear jumped from one to thirteen in a frame, and a
/// held climb shot it up. Risen no faster than it climbs (and this drift),
/// a gap passed over changes nothing; it falls at once, so near the ground
/// it is tame at once.
const GEAR_DRIFT: f32 = 20.0;
/// Mouse flight: how hard the ship turns toward the aim, per radian it is
/// off; how hard it climbs per radian the aim is raised from level, and the
/// aim's dead zone; how far the aim may tilt from level; how fast the mouse
/// turns the aim, per pixel.
const AIM_TURN: f32 = 2.5;
const AIM_CLIMB: f32 = 4.5;
const AIM_DEAD: f32 = 0.03;
const AIM_TILT: f32 = 0.9;
/// Out of the air, how far from level the aim, and the nose with it, may go.
const FREE_TILT: f32 = 1.4;
/// On a course in the air, the slant it climbs out on, in radians.
const CLIMB_OUT: f32 = 0.5;
/// Of its turn rate, how fast a course swings its nose up or down.
const GLIDE_TURN: f32 = 0.5;
/// Turned on all its axes, radians a second it pitches on the arrows and
/// rolls on Q or E.
const FREE_PITCH: f32 = 1.2;
const FREE_ROLL: f32 = 2.0;
/// Out of the air: how fast an asked turn is taken up (a second's share,
/// as e's power), of its turn stat how fast it pitches and yaws at most, and
/// the most turn it may be owed.
const SPIN_EASE: f32 = 10.0;
const SPIN_MOST: f32 = 1.0;
const OWED_MOST: f32 = 1.0;
/// Pixels of mouse motion a frame past which it is a jump, not a hand.
const MOUSE_MOST: f32 = 80.0;
/// Of the aim's tilt, how far the way ahead follows it.
const GLIDE: f32 = 0.8;
/// Where the world has no bodies, as in a flat test world: home's ground.
const HOME_PULL: Vec3 = Vec3::new(0.0, -9.81, 0.0);
/// On a course, how far over the way it goes the eye looks down, and how
/// far it tilts after one straight up or down.
const COURSE_PITCH: f32 = 0.08;
const STEEPEST: f32 = 1.4;
const AIM_YAW: f32 = 0.004;
const AIM_PITCH: f32 = 0.003;
/// Coming down on a planet, metres a second squared it can brake its fall
/// by, the fall it settles the last metres at and how many, and the
/// hardest it is slowed to that.
const ENTRY_BRAKE: f32 = 1_200.0;
const ENTRY_TOUCH: f32 = 15.0;
const ENTRY_FLARE: f32 = 20.0;
const ENTRY_HARD: f32 = 4_800.0;
/// Metres a second of fall past which it is braked down as above, until it
/// has touched down or stopped falling.
const ENTRY_FROM: f32 = 400.0;
/// Out of the air, metres a second squared it can brake by on its drive,
/// down to the air's top: from thousands of kilometres out it comes in at
/// hundreds of kilometres a second and is slowed to its entry by the air.
const SPACE_BRAKE: f32 = 30_000.0;

pub struct ShipPlugin;

impl Plugin for ShipPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.carry::<Ship>()
            .add_systems(Startup, spawn)
            .add_observer(solid)
            .init_resource::<Gauges>()
            .add_systems(Update, (board, fly).chain().in_set(crate::base::Phase::Fly))
            .init_resource::<MouseFlight>()
            .add_systems(Update, grab)
            .add_systems(
                PostUpdate,
                (aim, chase).chain().in_set(crate::base::Phase::Chase),
            )
            .add_systems(Update, show.in_set(crate::base::Phase::React));
    }
}

/// Whether the mouse flies the ship: someone aboard, the cursor locked to
/// the window, and Alt not held. The camera leaves the mouse to it.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseFlight(pub bool);

/// The clearance a ship gears by, from what it had and what is under it
/// now: down at once, up no faster than it climbs and [`GEAR_DRIFT`].
/// The fastest it may fall `up` metres over the ground, having fallen
/// `fell` a frame ago: as fast as it can still brake to touch down, harder
/// out of the air than in it, slowed to that no harder than it brakes, so
/// out of space it eases into the air and onto the ground.
fn entry_fall(fell: f32, up: f32, dt: f32) -> f32 {
    let in_air = |up: f32| ENTRY_TOUCH + (2.0 * ENTRY_BRAKE * (up - ENTRY_FLARE).max(0.0)).sqrt();
    let (most, hard) = match up > SPACE_AT {
        true => {
            let top = in_air(SPACE_AT);
            let most = (top * top + 2.0 * SPACE_BRAKE * (up - SPACE_AT)).sqrt();
            (most, SPACE_BRAKE * 1.25)
        }
        false => (in_air(up), ENTRY_HARD),
    };
    most.max(fell - hard * dt)
}

fn geared_clearance(had: f32, under: f32, climb: f32, dt: f32) -> f32 {
    let under = under.max(0.0);
    match under <= had {
        true => under,
        false => (had + (climb.max(0.0) + GEAR_DRIFT) * dt).min(under),
    }
}

/// The ship's turn and climb toward the aim (the orbit): turn by how far the
/// aim's heading is off the ship's, climb by how far the aim is raised from
/// the chase's level tilt.
/// How far the aim stands off the ship's heading (to port above nought) and
/// raised over the chase's level (a climb above nought), in radians: what
/// the mouse asks of it.
pub fn aim_gap(heading: f32, orbit: &Orbit) -> (f32, f32) {
    let off = (orbit.yaw - heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    (off, CHASE_PITCH - orbit.pitch)
}

/// Radians its way ahead is aimed up (or, below naught, down) by where the
/// mouse holds the aim: as far as the aim is raised past its dead zone.
fn aim_glide(orbit: &Orbit, free: bool) -> f32 {
    let raised = CHASE_PITCH - orbit.pitch;
    let past = (raised.abs() - AIM_DEAD).max(0.0) * raised.signum();
    match free {
        true => past.clamp(-FREE_TILT, FREE_TILT),
        false => past.clamp(-AIM_TILT, AIM_TILT) * GLIDE,
    }
}

/// Of the pitch, yaw and roll `owed`, with `asked` added, what it turns this
/// frame: eased in, no faster than it can, the rest still owed.
fn spin(owed: &mut Vec3, asked: Vec3, turn: f32, dt: f32) -> Vec3 {
    *owed = (*owed + asked).clamp(Vec3::splat(-OWED_MOST), Vec3::splat(OWED_MOST));
    let most = Vec3::new(turn * SPIN_MOST, turn * SPIN_MOST, FREE_ROLL) * dt;
    let step = (*owed * (1.0 - (-SPIN_EASE * dt).exp())).clamp(-most, most);
    *owed -= step;
    step
}

/// The turn toward a course's way in the world, softer the nearer straight
/// up or down it lies.
fn toward_course(heading: f32, way: Vec3) -> f32 {
    let wanted = (-way.x).atan2(-way.z);
    let off = (wanted - heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    (off * AIM_TURN * way.xz().length()).clamp(-1.0, 1.0)
}

fn toward_aim(heading: f32, orbit: &Orbit) -> (f32, f32) {
    let off = (orbit.yaw - heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    let raised = CHASE_PITCH - orbit.pitch;
    let raised = match raised.abs() <= AIM_DEAD {
        true => 0.0,
        false => raised - AIM_DEAD * raised.signum(),
    };
    (
        (off * AIM_TURN).clamp(-1.0, 1.0),
        (raised * AIM_CLIMB).clamp(-1.0, 1.0),
    )
}

/// What the fitted ship flies with, in metres and seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub top: f32,
    pub acceleration: f32,
    pub turn: f32,
    /// Power left once every module draws its share.
    pub power: f32,
    pub hull: f32,
    pub shield: f32,
}

impl crate::world::anchor::Carried for Ship {
    fn carry(&mut self, by: &crate::world::anchor::Rebased) {
        self.velocity = by.way(self.velocity);
        self.heading += by.yaw();
        // Turned as its heading is, about the world's up: the world laid
        // on another planet is still level under it.
        if let Some(q) = self.free {
            self.free = Some((Quat::from_rotation_y(by.yaw()) * q).normalize());
        }
    }
}

#[derive(Component)]
pub struct Ship {
    /// Its `docs/vehicledb` frame.
    pub frame: &'static str,
    pub flight: Flight,
    /// Metres a second, in the world.
    pub velocity: Vec3,
    pub heading: f32,
    bank: f32,
    pitch: f32,
    throttle: f32,
    /// A barrel roll under way: to port above nought, starboard below, and
    /// how far through it is; and seconds until another.
    roll: Option<(f32, f32)>,
    roll_ready: f32,
    /// The clearance it gears by: what is under it, risen no faster than it
    /// climbs ([`GEAR_DRIFT`]).
    pub(crate) clear: f32,
    /// What it can take before it breaks, and its shield over that.
    pub hull: crate::actors::vitals::Pool,
    pub shield: crate::actors::vitals::Pool,
    /// How far behind it the eye follows while it is flown.
    pub chase: f32,
    /// Flight assist: its jets hold it to what the keys ask, still when let
    /// go; off, it keeps its way and falls as the world pulls it.
    pub assist: bool,
    /// Radians its way is aimed up, as a course swings it.
    glide: f32,
    /// Out of the air, flown by hand: how it is turned, on all its axes.
    pub free: Option<Quat>,
    /// Radians of pitch, yaw and roll asked of it and not yet turned.
    owed: Vec3,
    /// Falling fast enough to be braked down to a touch ([`entry_fall`]).
    entering: bool,
}

impl Ship {
    pub fn new(frame: &'static str, flight: Flight) -> Self {
        let full = |most: f32| crate::actors::vitals::Pool {
            now: most,
            most,
            regen: 0.0,
        };
        Self {
            frame,
            hull: full(flight.hull),
            shield: full(flight.shield),
            flight,
            velocity: Vec3::ZERO,
            heading: 0.0,
            bank: 0.0,
            pitch: 0.0,
            throttle: 0.0,
            roll: None,
            roll_ready: 0.0,
            clear: 0.0,
            chase: FLYING_DISTANCE,
            assist: true,
            glide: 0.0,
            free: None,
            owed: Vec3::ZERO,
            entering: false,
        }
    }

    pub fn speed(&self) -> f32 {
        self.velocity.length()
    }

    /// Metres over what is under it.
    pub fn clearance(&self) -> f32 {
        self.clear
    }

    /// Its nose's pitch (up above nought) and its bank (to port above
    /// nought), as drawn.
    pub fn attitude(&self) -> (f32, f32) {
        (self.pitch, self.bank)
    }

    /// Its throttle, boost included.
    pub fn throttle(&self) -> f32 {
        self.throttle
    }
}

/// On a ship stopped for a picture: it keeps its place and its way, and its
/// jets burn as they would to hold it.
#[derive(Component)]
pub struct Stilled;

/// On a ship set down and shut, or being opened or shut: it is not flown,
/// whatever is posing it has its place, and its engines are off.
#[derive(Component)]
pub struct Parked;

/// On the player while they fly, with where the orbit stood before.
#[derive(Component)]
pub struct Aboard {
    ship: Entity,
    distance: f32,
}

impl Aboard {
    /// The ship they fly.
    pub fn ship(&self) -> Entity {
        self.ship
    }

    /// Aboard `ship`, for a test that flies it without walking up to it.
    #[cfg(test)]
    pub(crate) fn of(ship: Entity) -> Self {
        Self {
            ship,
            distance: 10.0,
        }
    }
}

/// What a frame comes fitted with, as its row's `stock` says.
pub(crate) fn stock(frame: &str) -> Fit {
    let parts = crate::base::rows::vehicles()
        .vehicles
        .iter()
        .find(|v| v.r#ref == frame)
        .map(|v| v.stock.clone())
        .unwrap_or_default();
    Fit {
        vehicle: frame.into(),
        parts,
    }
}

/// What a fighter comes fitted with.
pub(crate) fn loadout() -> Fit {
    stock(FRAME)
}

/// The fitted fighter's flight, from the rows.
pub fn flight() -> Result<Flight, kbve_registry::fit::Misfit> {
    flight_of(&loadout())
}

/// A fitted frame's flight, from the rows.
pub fn flight_of(fit: &Fit) -> Result<Flight, kbve_registry::fit::Misfit> {
    let ship = kbve_registry::fit::fit(
        crate::base::rows::vehicles(),
        crate::base::rows::items(),
        fit,
    )?;
    Ok(Flight {
        top: ship.stat(VehicleStat::Speed) * METRES_A_UNIT,
        acceleration: ship.stat(VehicleStat::Acceleration) * METRES_A_UNIT,
        turn: ship.stat(VehicleStat::Turn),
        power: ship.stat(VehicleStat::Power),
        hull: ship.stat(VehicleStat::Hull),
        shield: ship.stat(VehicleStat::Shield),
    })
}

/// Whether the model is the glb itself rather than the LFS pointer a fresh
/// clone holds until `git lfs pull` fetches it.
pub(crate) fn model_fetched() -> bool {
    use std::io::Read;
    let mut magic = [0u8; 4];
    std::fs::File::open(crate::assets_dir().join(MODEL))
        .and_then(|mut file| file.read_exact(&mut magic))
        .is_ok_and(|()| &magic == b"glTF")
}

fn spawn(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let flight = match flight() {
        Ok(flight) => flight,
        Err(misfit) => {
            error!("the fighter's loadout does not fly: {misfit}");
            return;
        }
    };
    // On the pad the world keeps clear, wherever the player starts.
    let at = crate::places::props::PAD;
    let mut ship = commands.spawn((
        Name::new("fighter"),
        Ship::new(FRAME, flight),
        Transform::from_xyz(at.x, ground(at.x, at.y), at.y),
        Visibility::default(),
        // Kinematic, so flying moves it rather than physics.
        RigidBody::Kinematic,
    ));
    // On the props' layer, so the crowd walks round it as round a rock.
    let solid = CollisionLayers::new(Layer::Prop, LayerMask::ALL);
    if model_fetched() {
        // Solid as its own triangles once it loads: a box round it filled
        // the gap between its prongs and the sweep of its wings, and was
        // stood on in mid-air.
        ship.with_child((
            WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(MODEL))),
            ColliderConstructorHierarchy::new(ColliderConstructor::TrimeshFromMesh)
                .with_default_layers(solid),
        ));
    } else {
        ship.with_child((
            Collider::cuboid(8.0, 1.6, 10.0),
            solid,
            Transform::from_xyz(0.0, 0.8, 0.0),
        ));
        warn!(
            "{MODEL} is an LFS pointer; `git lfs pull -I 'apps/rentearth/game/assets/ships/**' -X ''` \
             fetches it. Flying a stand-in until then."
        );
        ship.with_child((
            Mesh3d(meshes.add(Cuboid::new(8.0, 1.6, 10.0))),
            MeshMaterial3d(materials.add(Color::srgb(0.25, 0.27, 0.32))),
            Transform::from_xyz(0.0, 0.8, 0.0),
        ));
    }
}

/// Says so once a ship's model has its colliders, since without them it is
/// walked through without a word.
fn solid(
    ready: On<ColliderConstructorHierarchyReady>,
    parents: Query<&ChildOf>,
    ships: Query<&Ship>,
    colliders: Query<(), With<Collider>>,
    children: Query<&Children>,
) {
    let Ok(ChildOf(ship)) = parents.get(ready.entity) else {
        return;
    };
    let Ok(ship) = ships.get(*ship) else {
        return;
    };
    let parts = children
        .iter_descendants(ready.entity)
        .filter(|part| colliders.contains(*part))
        .count();
    info!(
        "the {} is solid: {parts} colliders off its model",
        ship.frame
    );
}

/// Where a ship rests at `x, z`: on the ground, or on the still sea.
fn ground(x: f32, z: f32) -> f32 {
    height(x, z).max(waterline())
}

/// What a ship rests on: the ground or the sea, or whatever solid stands
/// higher under it, as the city's decks do out over the water.
#[derive(SystemParam)]
struct Floor<'w, 's> {
    solids: Option<SpatialQuery<'w, 's>>,
    bodies: Query<'w, 's, &'static ColliderOf>,
    slides: Option<MoveAndSlide<'w, 's>>,
    parts: Query<'w, 's, &'static RigidBodyColliders>,
    shapes: Query<'w, 's, &'static Collider>,
    places: Query<'w, 's, &'static GlobalTransform>,
}

impl Floor<'_, '_> {
    /// The floor under `at` for `ship`, whose own hull is looked through.
    fn under(&self, ship: Entity, at: Vec3) -> f32 {
        let low = ground(at.x, at.z);
        let Some(solids) = &self.solids else {
            return low;
        };
        // From a little over it, so a deck it sits on is still below.
        let from = at.y + 1.0;
        let hit = solids.cast_ray_predicate(
            Vec3::new(at.x, from, at.z),
            Dir3::NEG_Y,
            (from - low).max(0.0),
            true,
            &SpatialQueryFilter::from_mask(Layer::Prop),
            &|solid| self.bodies.get(solid).is_ok_and(|of| of.body != ship),
        );
        hit.map_or(low, |hit| low.max(from - hit.distance))
    }

    /// The box round `ship`'s own colliders in its frame, its middle and
    /// half, with its underside raised [`SKIMS`] off what it flies low over.
    fn bulk(&self, ship: Entity) -> Option<(Vec3, Vec3)> {
        let frame = self.places.get(ship).ok()?.compute_transform();
        let into = frame.rotation.inverse();
        let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
        for part in self.parts.get(ship).ok()?.iter() {
            let (Ok(shape), Ok(place)) = (self.shapes.get(part), self.places.get(part)) else {
                continue;
            };
            let (_, turned, at) = place.to_scale_rotation_translation();
            let aabb = shape.aabb(into * (at - frame.translation), into * turned, 0.0);
            lo = lo.min(aabb.min);
            hi = hi.max(aabb.max);
        }
        (lo.x <= hi.x).then(|| {
            lo.y = (lo.y + SKIMS).min(hi.y - 0.5);
            ((lo + hi) / 2.0, (hi - lo) / 2.0)
        })
    }

    /// Where `ship` at `at`, turned `turned`, going at `velocity` for `dt`,
    /// comes to: up to anything solid but itself and along it, pushed back
    /// out of what it has turned into; and what is left of its velocity.
    fn sweep(&self, ship: Entity, at: Vec3, turned: Quat, velocity: Vec3, dt: f32) -> (Vec3, Vec3) {
        let (Some(slides), Some((middle, half)), Ok(parts)) =
            (&self.slides, self.bulk(ship), self.parts.get(ship))
        else {
            return (at + velocity * dt, velocity);
        };
        let shape = Collider::cuboid(half.x * 2.0, half.y * 2.0, half.z * 2.0);
        let filter = SpatialQueryFilter::from_mask(Layer::Prop)
            .with_excluded_entities(parts.iter().chain([ship]));
        let config = MoveAndSlideConfig {
            skin_width: SKIN,
            penetration_rejection_threshold: TURNS_INTO,
            ..default()
        };
        let out = slides.move_and_slide(
            &shape,
            at + turned * middle,
            turned,
            velocity,
            std::time::Duration::from_secs_f32(dt),
            &config,
            &filter,
            |_| MoveAndSlideHitResponse::Accept,
        );
        (out.position - turned * middle, out.projected_velocity)
    }
}

type Pilot<'a> = (
    Entity,
    &'a mut Transform,
    &'a mut Visibility,
    &'a Body,
    Option<&'a Aboard>,
);

/// `pilot` at the ship's controls, the camera on it: its chase behind,
/// looking the way it heads at the chase's level tilt. Flown by the mouse
/// the aim is the orbit, and left at the figure's tilt, looking down, it
/// brought the ship down as soon as it was flown. They are hidden by
/// whoever puts them there.
pub fn embark(
    commands: &mut Commands,
    frames: &mut MessageWriter<Frame>,
    orbit: &Orbit,
    pilot: Entity,
    body: &Body,
    ship: Entity,
    flown: &Ship,
) {
    commands.entity(body.0).insert(ColliderDisabled);
    commands.entity(pilot).remove::<Followed>().insert(Aboard {
        ship,
        distance: orbit.distance,
    });
    commands.entity(ship).insert(Followed);
    frames.write(Frame {
        yaw: Some(flown.heading),
        pitch: Some(CHASE_PITCH),
        distance: Some(flown.chase),
        reach: Some(Vec2::new(
            flown.chase * CHASE_REACH.0,
            flown.chase * CHASE_REACH.1,
        )),
        tilt: 0.0,
    });
}

/// `pilot` away from the controls of `ship`, the camera back on them.
pub fn disembark(
    commands: &mut Commands,
    frames: &mut MessageWriter<Frame>,
    pilot: Entity,
    aboard: &Aboard,
    body: &Body,
) {
    frames.write(Frame {
        distance: Some(aboard.distance),
        reach: Some(crate::actors::camera::ON_FOOT),
        ..default()
    });
    commands.entity(body.0).remove::<ColliderDisabled>();
    commands.entity(aboard.ship).remove::<Followed>();
    commands.entity(pilot).remove::<Aboard>().insert(Followed);
}

/// The share of its push that holds a speed, and the boost past all of it.
fn steady(speed: f32, at_full: f32) -> (f32, f32) {
    let share = speed / at_full.max(1e-3);
    (share.clamp(-1.0, 1.0), share.abs().clamp(1.0, BOOST))
}

fn board(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    orbit: Res<Orbit>,
    mut frames: MessageWriter<Frame>,
    mut player: Query<Pilot, (With<Player>, Without<Ship>)>,
    ships: Query<(Entity, &Transform, &Ship), Without<crate::craft::starship::Starship>>,
    floor: Floor,
) {
    if !keys.just_pressed(KeyCode::KeyF) {
        return;
    }
    let Ok((pilot, mut at, mut seen, body, aboard)) = player.single_mut() else {
        return;
    };
    match aboard {
        None => {
            let Some((ship, _, flying)) = ships
                .iter()
                .find(|(_, ship_at, _)| ship_at.translation.distance(at.translation) < REACH)
            else {
                return;
            };
            *seen = Visibility::Hidden;
            embark(
                &mut commands,
                &mut frames,
                &orbit,
                pilot,
                body,
                ship,
                flying,
            );
        }
        Some(aboard) => {
            let Ok((ship, ship_at, flying)) = ships.get(aboard.ship) else {
                return;
            };
            let under = floor.under(ship, ship_at.translation);
            if ship_at.translation.y - under > DOWN || flying.speed() > STOPPED {
                return;
            }
            let side = ship_at.rotation * Vec3::X * STEP_OFF;
            let out = ship_at.translation + side;
            // Onto what the ship stands on, where that is more than ground.
            let stood = match under > ground(out.x, out.z) {
                true => floor.under(ship, out),
                false => height(out.x, out.z),
            };
            at.translation = Vec3::new(out.x, stood, out.z);
            *seen = Visibility::Inherited;
            disembark(&mut commands, &mut frames, pilot, aboard, body);
        }
    }
}

type Flying = (
    Entity,
    &'static mut Transform,
    &'static mut Ship,
    Option<&'static mut Thrust>,
    Has<Stilled>,
    Has<Parked>,
    Option<&'static crate::craft::state::ShipState>,
);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn fly(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    (mouse, orbit, motion): (
        Option<Res<MouseFlight>>,
        Option<Res<Orbit>>,
        Option<Res<bevy::input::mouse::AccumulatedMouseMotion>>,
    ),
    pilots: Query<&Aboard>,
    globe: Option<Res<Globe>>,
    mut space: Option<ResMut<Space>>,
    under: Floor,
    mut ships: Query<Flying>,
    (mut lay, docking, bodies, course, mut landfall, drive, rig): (
        Option<ResMut<crate::world::anchor::LayUnder>>,
        Option<Res<crate::places::station::Docking>>,
        Option<Res<Bodies>>,
        Option<Res<crate::world::space::Course>>,
        Option<ResMut<crate::world::space::Landfall>>,
        Option<Res<crate::world::space::Drive>>,
        Option<Res<crate::craft::launch::Rig>>,
    ),
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    // Out of the air its place is kept from the planet's middle, and its
    // place in the world stays where it left.
    let mut out = match (&globe, &space) {
        (Some(_), Some(space)) => space.at,
        _ => None,
    };
    // By a station it flies round it in the world, as in the air.
    let zone = docking
        .and_then(|docking| docking.zone)
        .filter(|_| out.is_some());
    for (entity, mut at, mut ship, thrust, stilled, parked, state) in &mut ships {
        if parked {
            // Down, its engines idle if they are lit, and are cold if not.
            let lit = state.is_some_and(|s| s.contains(crate::craft::state::ShipState::ENGINES));
            if let Some(mut thrust) = thrust {
                thrust.set_if_neq(match lit {
                    true => Thrust {
                        running: true,
                        idle: crate::craft::jets::IDLE,
                        ..default()
                    },
                    false => Thrust::default(),
                });
            }
            continue;
        }
        let piloted = pilots.iter().any(|aboard| aboard.ship == entity);
        // The starship is flown with its helm left too: on its course, or out
        // of the air held still.
        let coursed = course.as_ref().is_some_and(|course| course.0.is_some());
        let flown = piloted
            || ((out.is_some() || coursed) && rig.as_ref().is_some_and(|rig| rig.root == entity));
        let held = |key: KeyCode| piloted && keys.pressed(key);
        let axis = |plus: KeyCode, minus: KeyCode| {
            f32::from(u8::from(held(plus))) - f32::from(u8::from(held(minus)))
        };
        // A course set: the way to it in the world, flown there at full
        // push unless the keys say otherwise.
        let bound = match (&globe, &bodies, &course) {
            (Some(globe), Some(bodies), Some(course)) if flown && zone.is_none() => course.way(
                out.unwrap_or_else(|| globe.out(at.translation)),
                bodies,
                globe,
            ),
            _ => None,
        };
        let throttle = match (axis(KeyCode::KeyW, KeyCode::KeyS), bound) {
            (0.0, Some(_)) => 1.0,
            (keyed, _) => keyed,
        };
        let keyed_turn = axis(KeyCode::KeyA, KeyCode::KeyD);
        let slide = axis(KeyCode::KeyE, KeyCode::KeyQ);
        let keyed_lift = axis(KeyCode::Space, KeyCode::ControlLeft);
        // Flown by the mouse, it turns and climbs toward the aim too; A and D
        // swing the aim round with it (`chase`), so they turn it as before.
        let (aim_turn, aim_lift) = match (bound, &mouse, &orbit) {
            (Some(way), ..) => (toward_course(ship.heading, way), 0.0),
            (None, Some(mouse), Some(orbit)) if mouse.0 && piloted && keyed_turn == 0.0 => {
                toward_aim(ship.heading, orbit)
            }
            _ => (0.0, 0.0),
        };
        let turn = (keyed_turn + aim_turn).clamp(-1.0, 1.0);
        let lift = match keyed_lift {
            0.0 => aim_lift,
            keyed => keyed,
        };
        let shift = held(KeyCode::ShiftLeft) || held(KeyCode::ShiftRight) || bound.is_some();
        let boost = match shift {
            true => BOOST,
            false => 1.0,
        };
        let pressed = |key: KeyCode| piloted && keys.just_pressed(key);
        if pressed(KeyCode::KeyV) {
            ship.assist = !ship.assist;
        }
        // Nobody at the helm, its jets hold it.
        let assisted = ship.assist || !piloted;
        // The pull and the air where it is, in the world.
        let (pull, air) = match (&globe, &bodies) {
            (Some(globe), Some(bodies)) => bodies
                .near(out.unwrap_or_else(|| globe.out(at.translation)))
                .map_or((HOME_PULL, 1.0), |near| (globe.turned(near.pull), near.air)),
            _ => (HOME_PULL, 1.0),
        };
        let rolling = match (pressed(KeyCode::KeyQ), pressed(KeyCode::KeyE)) {
            (true, false) => 1.0,
            (false, true) => -1.0,
            _ => 0.0,
        };

        let Flight {
            top,
            acceleration,
            turn: turn_rate,
            ..
        } = ship.flight;
        let aloft = match (out, &globe) {
            (Some(place), Some(globe)) if flown && zone.is_none() => {
                let clear = bodies
                    .as_ref()
                    .map_or((place - globe.centre).length() - globe.planet.radius, |b| {
                        b.clearance(place)
                    });
                let clear = crate::places::station::orbit()
                    .map_or(clear, |station| clear.min(station.distance(place)));
                Some(clear.min(GEARS_TO) as f32)
            }
            _ => None,
        };
        // Out of the air, flown by hand, it turns on all its axes: the mouse
        // and the arrows pitch it, the mouse and A or D yaw it, Q or E roll it.
        let freed = aloft.is_some() && piloted && bound.is_none() && !stilled;
        if freed {
            let was = ship.free.unwrap_or(at.rotation);
            // The cursor's jump as it is locked is not a turn.
            let moved = match (&mouse, &motion, ship.free) {
                (Some(mouse), Some(motion), Some(_)) if mouse.0 => {
                    motion.delta.clamp_length_max(MOUSE_MOST)
                }
                _ => Vec2::ZERO,
            };
            let yaw = -moved.x * AIM_YAW + keyed_turn * turn_rate * dt;
            let pitch =
                -moved.y * AIM_PITCH + axis(KeyCode::ArrowUp, KeyCode::ArrowDown) * FREE_PITCH * dt;
            let roll = axis(KeyCode::KeyQ, KeyCode::KeyE) * FREE_ROLL * dt;
            let step = spin(&mut ship.owed, Vec3::new(pitch, yaw, roll), turn_rate, dt);
            let now = (was * Quat::from_euler(EulerRot::YXZ, step.y, step.x, step.z)).normalize();
            ship.free = Some(now);
            let nose = now * Vec3::NEG_Z;
            if nose.xz().length() > 1e-3 {
                ship.heading = (-nose.x).atan2(-nose.z);
            }
        } else if let Some(was) = ship.free.take() {
            ship.owed = Vec3::ZERO;
            // Eased back to level from however it was turned.
            let (_, pitch, bank) = was.to_euler(EulerRot::YXZ);
            (ship.pitch, ship.bank) = (pitch, bank);
        }
        let (turn, slide, rolling) = match freed {
            true => (0.0, 0.0, 0.0),
            false => (turn, slide, rolling),
        };
        // Out of the air the aim turns its nose rather than pushing it up.
        let lift = match aloft.is_some() && keyed_lift == 0.0 {
            true => 0.0,
            false => lift,
        };
        // Out of the air there is no ground: the floor is put as far under
        // it as the planet's sea is; by a station, its decks, or as far under
        // as keeps it to a docking pace.
        let floor = match (aloft, zone) {
            (Some(up), _) => at.translation.y - up,
            (None, Some(_)) => under
                .under(entity, at.translation)
                .max(at.translation.y - DOCKING_CLEAR),
            (None, None) => under.under(entity, at.translation),
        };
        let down = at.translation.y - floor <= DOWN;
        // Geared up with height: at its ground speed the climb to where the
        // planet curves away would take a quarter of an hour. By its
        // clearance as it has climbed to it, not as the ground under it
        // jumps away.
        ship.clear = match (stilled, aloft, zone) {
            (true, ..) => (at.translation.y - floor).max(0.0),
            (false, Some(up), _) => up.max(0.0),
            (false, None, Some(zone)) => {
                let off = zone.root.distance(at.translation) - DOCKING_SLOW;
                geared_clearance(ship.clear, at.translation.y - floor, ship.velocity.y, dt).max(off)
            }
            (false, None, None) => {
                geared_clearance(ship.clear, at.translation.y - floor, ship.velocity.y, dt)
            }
        };
        // Out of the air it is geared no higher than at the air's top but
        // on the drive.
        let driven = drive.as_ref().is_some_and(|drive| drive.0);
        let geared = match aloft.is_some() && !driven {
            true => ship.clear.min(SPACE_AT),
            false => ship.clear,
        };
        let gear = 1.0 + geared / GEARED;
        let (top, acceleration) = (top * gear, acceleration * gear);
        // Near the ground it climbs as a hovering thing does, a share of its
        // push and held hard to level; high up it climbs with all it has, or
        // the way out of the air was a long hold on two keys.
        let high = (ship.clear / CLIMBS_FREE).clamp(0.0, 1.0);
        let climb_share = CLIMB_SHARE + (1.0 - CLIMB_SHARE) * high;
        let climb_grip = GRIP + (1.0 - GRIP) * high;

        let rate = if down {
            turn_rate * GROUND_TURN
        } else {
            turn_rate
        };
        ship.heading += turn * rate * dt;
        let forward = Vec3::new(-ship.heading.sin(), 0.0, -ship.heading.cos());
        let right = Vec3::new(ship.heading.cos(), 0.0, -ship.heading.sin());

        // Its way ahead is along its nose as it is aimed, up or down: what it
        // is pushed ahead with carries it that way, and drag, harder across
        // its nose than along it, swings its path round after it.
        // On a course its nose comes round to the way at its turn rate, and
        // in the air it climbs out on a slant first.
        let glide = match (bound, &mouse, &orbit) {
            (Some(way), ..) => {
                let way = way.y.clamp(-1.0, 1.0).asin();
                let wanted = match aloft {
                    Some(_) => way,
                    None => way.max(CLIMB_OUT),
                };
                let step = turn_rate * GLIDE_TURN * dt;
                ship.glide += (wanted - ship.glide).clamp(-step, step);
                ship.glide
            }
            (None, Some(mouse), Some(orbit)) if mouse.0 && piloted => {
                aim_glide(orbit, aloft.is_some())
            }
            _ => 0.0,
        };
        if bound.is_none() {
            ship.glide = glide;
        }
        let nose = forward * glide.cos() + Vec3::Y * glide.sin();
        let lifted = Vec3::Y * glide.cos() - forward * glide.sin();
        let (nose, right, lifted) = match ship.free {
            Some(q) => (q * Vec3::NEG_Z, q * Vec3::X, q * Vec3::Y),
            None => (nose, right, lifted),
        };

        // Its velocity along its own axes: ahead, to starboard, up.
        let fell = -ship.velocity.y;
        let mut ahead = ship.velocity.dot(nose);
        let mut aside = ship.velocity.dot(right);
        let mut up = ship.velocity.dot(lifted);

        if stilled {
            if let Some(mut thrust) = thrust {
                let (push, boost) = steady(ahead, top);
                thrust.set_if_neq(Thrust {
                    push: Vec3::new(
                        steady(aside, top * SLIDE_SHARE / GRIP).0,
                        steady(up, top * climb_share / climb_grip).0,
                        -push,
                    ),
                    boost,
                    running: true,
                    idle: crate::craft::jets::IDLE,
                    hover: crate::craft::jets::HOVER,
                    ..default()
                });
            }
            continue;
        }

        // Assisted, what is held is a speed its jets hold it to, and let go
        // they still it; unassisted, only the air drags it.
        let drag = acceleration / top.max(1e-3) * if assisted { 1.0 } else { air };
        let push = |held: f32, share: f32| held * share * acceleration * boost;
        let forward_push = match throttle >= 0.0 {
            true => push(throttle, 1.0),
            false => push(throttle, BRAKE_SHARE),
        };
        ahead += (forward_push - drag * ahead) * dt;
        aside += (push(slide, SLIDE_SHARE) - drag * GRIP * aside) * dt;
        // Shift with Q or E rolls it right round to that side, thrown aside
        // as it goes; in the air, and not again until it has come round and
        // the next is ready.
        ship.roll_ready = (ship.roll_ready - dt).max(0.0);
        if shift && rolling != 0.0 && ship.roll.is_none() && ship.roll_ready <= 0.0 && !down {
            ship.roll = Some((rolling, 0.0));
            ship.roll_ready = ROLL_COOLDOWN;
            aside -= rolling * top * ROLL_KICK;
        }
        let mut roll_turn = 0.0;
        let mut roll_angle = 0.0;
        if let Some((side, done)) = ship.roll {
            let done = done + dt / ROLL_TIME;
            if done >= 1.0 {
                ship.roll = None;
            } else {
                ship.roll = Some((side, done));
                // Eased in and out, so it snaps round and settles level.
                let eased = done * done * (3.0 - 2.0 * done);
                roll_angle = side * eased * std::f32::consts::TAU;
                roll_turn = side;
            }
        }
        let (climb_share, climb_grip) = match lift < 0.0 {
            true => (climb_share.max(DIVE_SHARE), climb_grip.min(DIVE_GRIP)),
            false => (climb_share, climb_grip),
        };
        // Its climb is pushed straight up, its share along an aimed nose
        // added to its way ahead.
        let rising = push(lift, climb_share);
        ahead += rising * glide.sin() * dt;
        up += (rising * glide.cos() - drag * climb_grip * up) * dt;
        if down && lift <= 0.0 {
            up = up.max(0.0);
            // Sitting on the ground it does not slide, and with nothing
            // pushing it comes to a stop.
            aside *= (-GROUND_GRIP * dt).exp();
            if throttle == 0.0 {
                ahead *= (-GROUND_GRIP * dt).exp();
            }
            if ahead.abs() < 0.05 && aside.abs() < 0.05 {
                ahead = 0.0;
                aside = 0.0;
            }
        }
        ship.velocity = nose * ahead + right * aside + lifted * up;
        if !assisted && !(down && lift <= 0.0) {
            ship.velocity += pull * dt;
        }
        ship.entering =
            zone.is_none() && !down && (fell > ENTRY_FROM || ship.entering && fell > 0.0);
        if ship.entering {
            let held = entry_fall(fell, at.translation.y - floor, dt);
            ship.velocity.y = ship.velocity.y.max(-held);
        }
        // Out of the air it is held to its geared pace, so coming in it
        // slows as fast as what is ahead nears.
        if aloft.is_some() {
            ship.velocity = ship.velocity.clamp_length_max(top * BOOST);
        }

        match (aloft.and(out), &globe) {
            (Some(place), Some(globe)) => {
                let moved = place + globe.planetward(ship.velocity) * dt as f64;
                let low = globe.planet.radius + BACK_AT as f64;
                let other = bodies
                    .as_ref()
                    .and_then(|b| b.under(moved, BACK_AT as f64, globe.body))
                    .map(|(n, body, outward)| {
                        (n, body.centre, body.radius, outward, body.landable)
                    });
                if let Some((n, centre, radius, outward, landable)) = other {
                    // At the top of another planet's air: held there while
                    // the world is laid on it under the ship.
                    if let Some(fall) = landfall.as_mut().filter(|_| landable) {
                        fall.0 = Some(n);
                    }
                    let falling = globe.planetward(ship.velocity).dot(outward).min(0.0);
                    ship.velocity -= globe.turned(outward * falling);
                    out = Some(centre + outward * (radius + BACK_AT as f64));
                } else if (moved - globe.centre).length() >= low {
                    out = Some(moved);
                } else if let Some(back) = globe
                    .back(moved)
                    .filter(|back| back.x.abs().max(back.z.abs()) < COMES_DOWN_NEAR)
                {
                    at.translation = back;
                    out = None;
                } else {
                    // Held at the top of the air until the world is laid
                    // under it.
                    if let Some(lay) = lay.as_mut() {
                        lay.0 = Some(moved);
                    }
                    let outward = (moved - globe.centre).normalize();
                    out = Some(globe.centre + outward * low);
                }
            }
            _ => {
                let (swept, kept) =
                    under.sweep(entity, at.translation, at.rotation, ship.velocity, dt);
                ship.velocity = kept;
                let mut next = swept;
                // Rising ground lifts it by what it had under it, up to a
                // flying height, so it skims a hill rather than ploughing
                // in; only held down does it come all the way to the ground.
                let kept = match lift < 0.0 {
                    true => 0.0,
                    false => (at.translation.y - floor).clamp(0.0, FLYING_CLEAR),
                };
                let lowest = under.under(entity, next.with_y(next.y.max(at.translation.y))) + kept;
                if next.y < lowest {
                    next.y = lowest;
                    ship.velocity.y = ship.velocity.y.max(0.0);
                }
                if let (Some(zone), Some(globe), true) = (zone, &globe, flown) {
                    out = Some(zone.planet_of(globe, next));
                } else if next.y - SEA >= SPACE_AT {
                    match (&globe, flown && space.is_some()) {
                        (Some(globe), true) => out = Some(globe.out(next)),
                        _ => {
                            next.y = SEA + SPACE_AT;
                            ship.velocity.y = ship.velocity.y.min(0.0);
                        }
                    }
                }
                if at.translation != next {
                    at.translation = next;
                }
            }
        }

        let settle = 1.0 - (-BANK_RATE * dt).exp();
        let bank = turn * BANK + aside / top.max(1e-3) * SLIDE_BANK;
        ship.bank += (bank - ship.bank) * settle;
        // Its climb against the steady rate drag lets it reach.
        let climb = top * climb_share / climb_grip;
        // Its nose points the way it is aimed; level out of the air while
        // nobody is at the helm, for whoever walks it. In the air it tips
        // further as it climbs or falls, as hard as the air is thick.
        let pitch = match aloft {
            Some(_) if piloted => glide,
            Some(_) => 0.0,
            None => glide + (up / climb.max(1e-3)).clamp(-1.0, 1.0) * PITCH * air,
        };
        ship.pitch += (pitch - ship.pitch) * settle;
        ship.throttle = throttle * boost;
        // A ship at rest is not touched: its whole drawn tree and its body
        // would be carried again.
        let turned = match ship.free {
            Some(q) => {
                let (_, pitch, bank) = q.to_euler(EulerRot::YXZ);
                (ship.pitch, ship.bank) = (pitch, bank);
                q
            }
            None => Quat::from_euler(
                EulerRot::YXZ,
                ship.heading,
                ship.pitch,
                ship.bank + roll_angle,
            ),
        };
        if at.rotation != turned {
            at.rotation = turned;
        }

        // The jets, in the ship's frame (z astern): what is held, and, let
        // go, a push back against what drift is left.
        if let Some(mut thrust) = thrust {
            let against = |held: f32, drift: f32| match held == 0.0 && !down && assisted {
                true => (-drift / (top * ASSIST).max(1e-3)).clamp(-1.0, 1.0),
                false => held,
            };
            thrust.set_if_neq(Thrust {
                push: Vec3::new(against(slide, aside), against(lift, up), -throttle),
                turn: Vec3::new(0.0, turn, roll_turn),
                boost,
                running: flown,
                idle: match down {
                    true => crate::craft::jets::PARKED_IDLE,
                    false => crate::craft::jets::IDLE,
                },
                // Held up in the air unless it is being let down.
                hover: match assisted && !down && lift >= 0.0 {
                    true => crate::craft::jets::HOVER,
                    false => 0.0,
                },
            });
        }
    }
    if let Some(space) = space.as_mut()
        && space.at != out
    {
        space.at = out;
    }
}

/// While someone flies, the orbit swings in behind the ship and levels to a
/// chase, unless the mouse is turning it. Flown by the mouse, the orbit is
/// the aim and stays where the mouse put it, but for A or D, which swing it
/// round with the ship. On a course out of the air it looks the way that goes,
/// and once the course is done the aim is handed back level behind the ship.
#[allow(clippy::type_complexity)]
fn chase(
    time: Res<Time>,
    (buttons, keys): (Res<ButtonInput<MouseButton>>, Res<ButtonInput<KeyCode>>),
    (mouse, mut orbit): (Res<MouseFlight>, ResMut<Orbit>),
    pilots: Query<&Aboard>,
    ships: Query<&Ship>,
    (course, space, bodies, globe): (
        Option<Res<crate::world::space::Course>>,
        Option<Res<Space>>,
        Option<Res<Bodies>>,
        Option<Res<Globe>>,
    ),
    mut coursed: Local<bool>,
) {
    let Some(ship) = pilots.iter().find_map(|aboard| ships.get(aboard.ship).ok()) else {
        if orbit.frame.is_some() {
            orbit.frame = None;
        }
        return;
    };
    // Turned on all its axes, the eye rides behind it, its up the ship's.
    if let Some(turned) = ship.free {
        orbit.frame = Some(turned);
        (orbit.yaw, orbit.pitch) = (0.0, CHASE_PITCH);
        return;
    }
    if orbit.frame.take().is_some() {
        (orbit.yaw, orbit.pitch) = (ship.heading, CHASE_PITCH);
    }
    if let (Some(course), Some(at), Some(bodies), Some(globe)) =
        (course, space.and_then(|s| s.at), bodies, globe)
        && let Some(way) = course.way(at, &bodies, &globe)
    {
        let blend = 1.0 - (-CHASE * time.delta_secs()).exp();
        let wanted = (-way.x).atan2(-way.z);
        let gap = (wanted - orbit.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        orbit.yaw += gap * blend;
        let pitch = (COURSE_PITCH - way.y.clamp(-1.0, 1.0).asin()).clamp(-STEEPEST, STEEPEST);
        orbit.pitch += (pitch - orbit.pitch) * blend;
        *coursed = true;
        return;
    }
    if std::mem::take(&mut *coursed) {
        orbit.yaw = ship.heading;
        orbit.pitch = CHASE_PITCH;
    }
    if mouse.0 {
        if keys.any_pressed([KeyCode::KeyA, KeyCode::KeyD]) {
            let blend = 1.0 - (-CHASE * 2.0 * time.delta_secs()).exp();
            let gap = (ship.heading - orbit.yaw + std::f32::consts::PI)
                .rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            orbit.yaw += gap * blend;
        }
        return;
    }
    if buttons.any_pressed([MouseButton::Left, MouseButton::Right]) {
        return;
    }
    let blend = 1.0 - (-CHASE * time.delta_secs()).exp();
    let gap = (ship.heading - orbit.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    orbit.yaw += gap * blend;
    orbit.pitch += (CHASE_PITCH - orbit.pitch) * blend;
}

/// Flown by the mouse, its motion aims: the orbit turns and tilts with it,
/// no button held, the tilt kept within [`AIM_TILT`] of the chase's level,
/// or [`FREE_TILT`] out of the air.
fn aim(
    mouse: Res<MouseFlight>,
    motion: Res<bevy::input::mouse::AccumulatedMouseMotion>,
    space: Option<Res<Space>>,
    mut orbit: ResMut<Orbit>,
) {
    if !mouse.0 || motion.delta == Vec2::ZERO || orbit.frame.is_some() {
        return;
    }
    let tilt = match space.is_some_and(|space| space.at.is_some()) {
        true => FREE_TILT,
        false => AIM_TILT,
    };
    orbit.yaw -= motion.delta.x * AIM_YAW;
    orbit.pitch =
        (orbit.pitch + motion.delta.y * AIM_PITCH).clamp(CHASE_PITCH - tilt, CHASE_PITCH + tilt);
}

/// Aboard, the cursor is locked to the window and hidden, and the mouse
/// flies; Alt held, the map open or out of the ship, it is free. A play
/// test (`RENTEARTH_BACKGROUND`) never takes the pointer.
#[allow(clippy::too_many_arguments)]
fn grab(
    (keys, buttons): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>),
    pilots: Query<(), With<Aboard>>,
    map: Option<Res<crate::world::map::MapView>>,
    mut windows: Query<
        (&Window, &mut bevy::window::CursorOptions),
        With<bevy::window::PrimaryWindow>,
    >,
    mut mouse: ResMut<MouseFlight>,
    sighting: Option<Res<crate::actors::people::Sighting>>,
    bag: Option<Res<crate::ui::inventory::Open>>,
    screen: Option<Res<State<crate::base::Screen>>>,
    mut was_focused: Local<bool>,
) {
    let Ok((window, mut cursor)) = windows.single_mut() else {
        return;
    };
    let hands_off = crate::base::dev::set("RENTEARTH_BACKGROUND");
    // A menu up, the pointer is its.
    let menu = screen.is_some_and(|s| *s.get() != crate::base::Screen::Playing);
    // The bag's screen up, the pointer is its.
    let bag_open = bag.is_some_and(|bag| bag.0);
    let free = hands_off
        || keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight])
        || menu
        || bag_open
        || map.as_ref().is_some_and(|map| map.open);
    let flying = !pilots.is_empty() && !free && window.focused;
    mouse.set_if_neq(MouseFlight(flying));
    // On foot the pointer is kept the same way while a weapon is aimed.
    let aiming = pilots.is_empty()
        && window.focused
        && !free
        && sighting.is_some_and(|sighting| sighting.aiming);
    let (mode, visible) = match flying || aiming {
        true => (bevy::window::CursorGrabMode::Locked, false),
        false => (bevy::window::CursorGrabMode::None, true),
    };
    // macOS lets a lock go on its own (a space switched, a notification)
    // while the component still says Locked: asked again on focus or a click.
    let regained = window.focused && !*was_focused;
    *was_focused = window.focused;
    let clicked = buttons.get_just_pressed().next().is_some();
    if cursor.grab_mode != mode || cursor.visible != visible {
        cursor.grab_mode = mode;
        cursor.visible = visible;
    } else if mode == bevy::window::CursorGrabMode::Locked && (regained || clicked) {
        cursor.set_changed();
    }
}

/// The flown ship's numbers for the HUD, while someone flies: speed and
/// climb in metres a second, throttle nought to one, power to spare, and
/// metres over the ground or the sea, or over the planet out of its air.
#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
pub struct Gauges(pub Option<Gauge>);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Gauge {
    pub speed: f32,
    pub climb: f32,
    pub throttle: f32,
    pub power: f32,
    pub above: f32,
}

fn show(
    pilots: Query<&Aboard>,
    ships: Query<(Entity, &Ship, &Transform)>,
    (globe, bodies): (Option<Res<Globe>>, Option<Res<Bodies>>),
    space: Option<Res<Space>>,
    floor: Floor,
    mut gauges: ResMut<Gauges>,
) {
    let flying = pilots.iter().find_map(|aboard| ships.get(aboard.ship).ok());
    let read = flying.map(|(entity, ship, at)| {
        // Out of the air, over the nearest planet's ground.
        let above = match (space.as_ref().and_then(|space| space.at), &globe, &bodies) {
            (Some(place), _, Some(bodies)) => bodies.clearance(place) as f32,
            (Some(place), Some(globe), None) => {
                ((place - globe.centre).length() - globe.planet.radius) as f32
            }
            _ => at.translation.y - floor.under(entity, at.translation),
        };
        Gauge {
            speed: ship.speed(),
            climb: ship.velocity.y,
            throttle: ship.throttle,
            power: ship.flight.power,
            above: above.max(0.0),
        }
    });
    gauges.set_if_neq(Gauges(read));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On its drive from 3,000 km it is down in under half a minute, into the
    /// air no faster than from 30 km.
    #[test]
    fn a_driven_dive_comes_in_fast_and_is_slowed_by_the_air() {
        let (mut up, mut fall, dt) = (3.0e6f32, 0.0f32, 1.0 / 60.0);
        let (mut took, mut into_air) = (0.0, 0.0);
        while up > 0.0 {
            fall = (fall + 1.0e5 * dt).min(entry_fall(fall, up, dt));
            if up > SPACE_AT && up - fall * dt <= SPACE_AT {
                into_air = fall;
            }
            up -= fall * dt;
            took += dt;
        }
        assert!(took < 30.0, "came down in {took} s");
        assert!(into_air < 8_000.0, "into the air at {into_air}");
        assert!(fall <= ENTRY_TOUCH + 1e-3, "touched down at {fall}");
    }

    /// Dived from 30 km as fast as it is let fall, it is braked smoothly all
    /// the way down and touches down at a walking-off pace, not at orbit's.
    #[test]
    fn a_dive_from_space_is_braked_down_to_a_touch() {
        let (mut up, mut fall, dt) = (30_000.0f32, 9_000.0f32, 1.0 / 60.0);
        let mut took = 0.0;
        let mut was = fall;
        while up > 0.0 {
            fall = (fall + 2_000.0 * dt).min(entry_fall(fall, up, dt));
            assert!(
                was - fall <= SPACE_BRAKE * 1.25 * dt + 1e-2,
                "slowed {} in a frame",
                was - fall
            );
            was = fall;
            up -= fall * dt;
            took += dt;
        }
        assert!(fall <= ENTRY_TOUCH + 1e-3, "touched down at {fall}");
        assert!((5.0..14.0).contains(&took), "came down in {took} s");
    }

    #[test]
    fn out_of_the_air_the_nose_goes_nearly_straight_up_or_down() {
        let aimed = |pitch: f32| Orbit {
            yaw: 0.0,
            pitch,
            distance: 30.0,
            focus: Vec3::ZERO,
            reach: Vec2::ONE,
            frame: None,
        };
        let up = aimed(CHASE_PITCH - FREE_TILT - 1.0);
        let down = aimed(CHASE_PITCH + FREE_TILT + 1.0);
        assert!(aim_glide(&up, false) < 0.8);
        assert_eq!(aim_glide(&up, true), FREE_TILT);
        assert_eq!(aim_glide(&down, true), -FREE_TILT);
        assert_eq!(aim_glide(&aimed(CHASE_PITCH), true), 0.0);
    }

    #[test]
    fn out_of_the_air_a_flick_is_turned_in_full_and_no_faster_than_it_can() {
        let (dt, turn) = (1.0 / 60.0, 2.0);
        let mut owed = Vec3::ZERO;
        let mut turned = spin(&mut owed, Vec3::new(-0.6, 0.0, 0.0), turn, dt);
        assert!(turned.x.abs() <= turn * SPIN_MOST * dt + 1e-6);
        for _ in 0..120 {
            let step = spin(&mut owed, Vec3::ZERO, turn, dt);
            assert!(step.x.abs() <= turn * SPIN_MOST * dt + 1e-6);
            turned += step;
        }
        assert!((turned.x + 0.6).abs() < 1e-3, "{turned}");
        // A key held settles to the rate it asks.
        let mut owed = Vec3::ZERO;
        let mut step = Vec3::ZERO;
        for _ in 0..120 {
            step = spin(&mut owed, Vec3::new(0.0, 0.0, FREE_ROLL * dt), turn, dt);
        }
        assert!((step.z / dt - FREE_ROLL).abs() < 1e-2, "{}", step.z / dt);
    }

    #[test]
    fn a_gap_passed_over_does_not_gear_it_up() {
        // Level over a deck, then a frame over the ground 3.5 km down.
        let clear = geared_clearance(5.0, 3_500.0, 0.0, 1.0 / 60.0);
        assert!(clear < 6.0, "{clear}");
        // Back over the deck it is at once what it is there.
        assert_eq!(geared_clearance(clear, 5.0, 0.0, 1.0 / 60.0), 5.0);
        // Climbing, it gears up as fast as it climbs.
        let climbed = geared_clearance(100.0, 3_500.0, 200.0, 1.0);
        assert!((climbed - 320.0).abs() < 1e-3, "{climbed}");
    }

    #[test]
    fn it_turns_and_climbs_toward_the_aim() {
        let aim = |yaw: f32, pitch: f32| Orbit {
            yaw,
            pitch,
            distance: 30.0,
            focus: Vec3::ZERO,
            reach: crate::actors::camera::ON_FOOT,
            frame: None,
        };
        assert_eq!(toward_aim(0.0, &aim(0.0, CHASE_PITCH)), (0.0, 0.0));
        let (turn, _) = toward_aim(0.0, &aim(1.0, CHASE_PITCH));
        assert_eq!(turn, 1.0);
        let (turn, _) = toward_aim(0.0, &aim(-0.1, CHASE_PITCH));
        assert!(turn < 0.0 && turn > -1.0);
        // Raised (pitch below the chase's) climbs; lowered descends.
        assert!(toward_aim(0.0, &aim(0.0, CHASE_PITCH - 0.3)).1 > 0.0);
        assert!(toward_aim(0.0, &aim(0.0, CHASE_PITCH + 0.3)).1 < 0.0);
        // Across the half turn it goes the short way round.
        assert!(toward_aim(3.0, &aim(-3.0, CHASE_PITCH)).0 > 0.0);
    }

    #[test]
    fn the_fitted_fighter_flies_on_what_the_rows_say() {
        let flight = flight().expect("the starting loadout flies");
        let bend = (10.0_f32 / 16.0).sqrt();
        assert!((flight.top - 600.0 * bend * METRES_A_UNIT).abs() < 1e-3);
        assert!((flight.turn - 3.0 * bend).abs() < 1e-3);
    }

    /// A world with only the flight in it, a fighter parked at the pad, and a
    /// pilot aboard when `piloted`, stepped a tenth of a second a frame.
    fn hangar(piloted: bool) -> (App, Entity) {
        use std::time::Duration;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_millis(100),
            ))
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, fly);
        let at = crate::places::props::PAD;
        let ship = app
            .world_mut()
            .spawn((
                Ship::new(FRAME, flight().unwrap()),
                Transform::from_xyz(at.x, ground(at.x, at.y), at.y),
            ))
            .id();
        if piloted {
            app.world_mut().spawn(Aboard {
                ship,
                distance: 10.0,
            });
        }
        app.update();
        (app, ship)
    }

    fn hold(app: &mut App, keys: &[KeyCode], frames: usize) {
        for key in keys {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(*key);
        }
        for _ in 0..frames {
            app.update();
        }
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.release_all();
        input.clear();
    }

    fn where_is(app: &App, ship: Entity) -> (Vec3, f32, f32) {
        let at = app.world().get::<Transform>(ship).unwrap().translation;
        let state = app.world().get::<Ship>(ship).unwrap();
        (at, state.speed(), at.y - ground(at.x, at.z))
    }

    #[test]
    fn stilled_it_keeps_its_place_and_its_way_and_its_jets_burn() {
        let (mut app, ship) = hangar(true);
        let way = Vec3::new(0.0, 4.0, -40.0);
        let mut entity = app.world_mut().entity_mut(ship);
        entity.insert((Stilled, Thrust::default()));
        entity.get_mut::<Transform>().unwrap().translation.y += 50.0;
        entity.get_mut::<Ship>().unwrap().velocity = way;
        let (before, ..) = where_is(&app, ship);
        hold(&mut app, &[KeyCode::KeyA, KeyCode::Space], 20);
        assert_eq!(where_is(&app, ship).0, before);
        assert_eq!(app.world().get::<Ship>(ship).unwrap().velocity, way);
        let thrust = app.world().get::<Thrust>(ship).unwrap();
        assert!(thrust.running && thrust.push.z < 0.0 && thrust.push.y > 0.0);
    }

    #[test]
    fn nobody_aboard_it_stays_parked() {
        let (mut app, ship) = hangar(false);
        let (before, ..) = where_is(&app, ship);
        hold(&mut app, &[KeyCode::KeyW, KeyCode::Space], 20);
        let (after, speed, _) = where_is(&app, ship);
        assert_eq!(before, after);
        assert_eq!(speed, 0.0);
    }

    #[test]
    fn it_lifts_off_flies_nose_first_and_holds_its_height() {
        let (mut app, ship) = hangar(true);
        let (start, ..) = where_is(&app, ship);
        hold(&mut app, &[KeyCode::Space], 10);
        let (_, _, up) = where_is(&app, ship);
        assert!(up > FLYING_CLEAR, "a second of climb takes it {up} m up");

        hold(&mut app, &[KeyCode::KeyW], 30);
        let (at, speed, still_up) = where_is(&app, ship);
        assert!(at.z < start.z - 50.0, "nose first is toward -z: {at}");
        assert!((at.x - start.x).abs() < 1e-3, "straight on: {at}");
        assert!(speed > 0.0);
        assert!(still_up > FLYING_CLEAR, "it holds its height: {still_up}");
    }

    /// Flown at a wall, it stops at it rather than going through, and slides
    /// along it when flown at it aslant, and is never held there.
    #[test]
    fn it_flies_into_a_wall_and_no_further() {
        use avian3d::prelude::PhysicsPlugins;
        use std::time::Duration;
        for slant in [0.0, 0.5] {
            let mut app = App::new();
            app.add_plugins((
                MinimalPlugins,
                TransformPlugin,
                bevy::asset::AssetPlugin::default(),
                bevy::mesh::MeshPlugin,
                PhysicsPlugins::default(),
            ))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_millis(50),
            ))
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, fly);
            app.finish();
            app.cleanup();
            let at = crate::places::props::PAD;
            let floor = ground(at.x, at.y);
            let mut shipped = Ship::new(FRAME, flight().unwrap());
            shipped.heading = slant;
            let ship = app
                .world_mut()
                .spawn((
                    shipped,
                    Transform::from_xyz(at.x, floor, at.y),
                    RigidBody::Kinematic,
                ))
                .with_child((
                    Collider::cuboid(8.0, 1.6, 10.0),
                    CollisionLayers::new(Layer::Prop, LayerMask::ALL),
                    Transform::from_xyz(0.0, 0.8, 0.0),
                ))
                .id();
            app.world_mut().spawn(Aboard {
                ship,
                distance: 10.0,
            });
            let wall = at.y - 80.0;
            app.world_mut().spawn((
                Transform::from_xyz(at.x, floor + 30.0, wall),
                crate::places::solid::prop(Collider::cuboid(400.0, 60.0, 2.0)),
            ));
            app.update();
            hold(&mut app, &[KeyCode::Space], 20);
            let start = app.world().get::<Transform>(ship).unwrap().translation;
            hold(&mut app, &[KeyCode::KeyW], 120);
            let end = app.world().get::<Transform>(ship).unwrap().translation;
            assert!(
                end.z > wall + 1.0 + 4.0,
                "{slant}: its nose went past the wall to {end}"
            );
            assert!(end.z < wall + 12.0, "{slant}: it stopped short at {end}");
            if slant != 0.0 {
                assert!(
                    end.x < start.x - 20.0,
                    "aslant, it slid along: {start} to {end}"
                );
            }
            // Turned about against it, it flies off again.
            hold(&mut app, &[KeyCode::KeyA], 27);
            hold(&mut app, &[KeyCode::KeyW], 60);
            let away = app.world().get::<Transform>(ship).unwrap().translation;
            assert!(
                away.z > wall + 30.0,
                "{slant}: it stuck at the wall, at {away}"
            );
        }
    }

    /// Diving, it comes down harder than it climbs.
    #[test]
    fn it_dives_faster_than_it_climbs() {
        let (mut app, ship) = hangar(true);
        hold(&mut app, &[KeyCode::Space], 30);
        hold(&mut app, &[], 30);
        let rate = |app: &App| app.world().get::<Ship>(ship).unwrap().velocity.y;
        hold(&mut app, &[KeyCode::Space], 5);
        let climbing = rate(&app);
        hold(&mut app, &[], 40);
        hold(&mut app, &[KeyCode::ControlLeft], 5);
        let diving = -rate(&app);
        assert!(
            diving > climbing * 1.5,
            "dives at {diving}, climbs at {climbing}"
        );
    }

    /// Flown by the mouse at full push, aimed down it goes the way it is
    /// aimed: on and down together, steeper the lower it is aimed.
    #[test]
    fn aimed_down_it_flies_down_its_aim() {
        let dropped = |aim: f32| {
            let (mut app, ship) = hangar(true);
            hold(&mut app, &[KeyCode::Space], 30);
            app.world_mut().insert_resource(MouseFlight(true));
            app.world_mut().insert_resource(Orbit {
                yaw: 0.0,
                pitch: CHASE_PITCH + aim,
                distance: 30.0,
                focus: Vec3::ZERO,
                reach: Vec2::new(10.0, 60.0),
                frame: None,
            });
            let (start, ..) = where_is(&app, ship);
            hold(&mut app, &[KeyCode::KeyW], 15);
            let (end, ..) = where_is(&app, ship);
            let (nose, _) = state(&app, ship).attitude();
            assert!(nose < -0.5 * (aim - AIM_DEAD) * GLIDE, "nose at {nose}");
            (start.z - end.z, start.y - end.y)
        };
        let (on, down) = dropped(0.3);
        let (_, steeper) = dropped(0.7);
        assert!(on > 20.0 && down > 5.0, "on {on}, down {down}");
        assert!(
            steeper > down * 1.3,
            "aimed lower it drops {steeper}, not {down}"
        );
    }

    #[test]
    fn it_comes_down_only_when_held_down_and_then_stops() {
        let (mut app, ship) = hangar(true);
        hold(&mut app, &[KeyCode::Space], 10);
        hold(&mut app, &[KeyCode::KeyW], 10);
        hold(&mut app, &[KeyCode::KeyS], 40);
        hold(&mut app, &[KeyCode::ControlLeft], 40);
        let (_, speed, up) = where_is(&app, ship);
        assert!(up <= DOWN, "held down, it lands: {up} m up");
        assert_eq!(speed, 0.0);
    }

    #[test]
    fn a_turn_comes_round_toward_the_key_and_banks() {
        let (mut app, ship) = hangar(true);
        hold(&mut app, &[KeyCode::Space], 10);
        hold(&mut app, &[KeyCode::KeyA], 5);
        let state = app.world().get::<Ship>(ship).unwrap();
        assert!(
            state.heading > 0.0,
            "A turns to port, anticlockwise from above"
        );
        assert!(state.bank > 0.0);
    }

    fn state(app: &App, ship: Entity) -> &Ship {
        app.world().get::<Ship>(ship).unwrap()
    }

    /// `hold`, put back where it was after each frame: speed in a world a
    /// few seconds across at full throttle.
    fn hold_in_place(app: &mut App, ship: Entity, keys: &[KeyCode], frames: usize) {
        let at = app.world().get::<Transform>(ship).unwrap().translation;
        for key in keys {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(*key);
        }
        for _ in 0..frames {
            app.update();
            app.world_mut()
                .get_mut::<Transform>(ship)
                .unwrap()
                .translation = at;
        }
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.release_all();
        input.clear();
    }

    #[test]
    fn it_settles_at_the_fits_top_speed_and_boost_goes_past_it() {
        let (mut app, ship) = hangar(true);
        hold(&mut app, &[KeyCode::Space], 10);
        hold_in_place(&mut app, ship, &[KeyCode::KeyW], 200);
        let top = state(&app, ship).flight.top;
        let cruising = state(&app, ship).speed();
        assert!(
            (cruising - top).abs() < top * 0.03,
            "{cruising} against {top}"
        );
        hold_in_place(&mut app, ship, &[KeyCode::KeyW, KeyCode::ShiftLeft], 200);
        let boosted = state(&app, ship).speed();
        assert!(boosted > top * 1.4, "{boosted} against {top}");
    }

    #[test]
    fn unassisted_and_let_go_in_the_air_it_falls() {
        let (mut app, ship) = hangar(true);
        hold(&mut app, &[KeyCode::Space], 30);
        hold(&mut app, &[KeyCode::KeyW], 30);
        hold(&mut app, &[KeyCode::KeyV], 1);
        assert!(!state(&app, ship).assist);
        let flying = state(&app, ship).velocity;
        hold(&mut app, &[], 20);
        let after = state(&app, ship).velocity;
        assert!(after.y < flying.y - 1.0, "it falls: {after} from {flying}");
        hold(&mut app, &[KeyCode::KeyV], 1);
        hold(&mut app, &[], 60);
        assert!(state(&app, ship).assist);
        assert!(
            state(&app, ship).velocity.y > after.y,
            "assisted, it is held up again"
        );
    }

    #[test]
    fn let_go_it_coasts_and_slows() {
        let (mut app, ship) = hangar(true);
        hold(&mut app, &[KeyCode::Space], 10);
        hold(&mut app, &[KeyCode::KeyW], 30);
        let flying = state(&app, ship).speed();
        hold(&mut app, &[], 5);
        let coasting = state(&app, ship).speed();
        assert!(
            coasting > flying * 0.5,
            "it carries its way: {coasting} of {flying}"
        );
        assert!(
            coasting < flying,
            "and drag takes it: {coasting} of {flying}"
        );
    }

    #[test]
    fn q_and_e_slide_it_to_port_and_starboard() {
        let (mut app, ship) = hangar(true);
        hold(&mut app, &[KeyCode::Space], 10);
        let (start, ..) = where_is(&app, ship);
        hold(&mut app, &[KeyCode::KeyE], 20);
        let (at, ..) = where_is(&app, ship);
        assert!(
            at.x > start.x + 5.0,
            "E slides to starboard, +x at heading nought: {at}"
        );
        assert!((at.z - start.z).abs() < 1.0, "without going ahead: {at}");
    }

    #[test]
    fn a_fast_turn_slides_then_grips() {
        let (mut app, ship) = hangar(true);
        hold(&mut app, &[KeyCode::Space], 10);
        hold(&mut app, &[KeyCode::KeyW], 40);
        hold(&mut app, &[KeyCode::KeyA], 5);
        let s = state(&app, ship);
        let right = Vec3::new(s.heading.cos(), 0.0, -s.heading.sin());
        let drift = s.velocity.dot(right).abs();
        assert!(
            drift > 2.0,
            "just round, it still carries its old way: {drift}"
        );
        hold(&mut app, &[KeyCode::KeyW], 30);
        let s = state(&app, ship);
        let right = Vec3::new(s.heading.cos(), 0.0, -s.heading.sin());
        assert!(s.velocity.dot(right).abs() < 0.5, "then it grips");
    }

    #[test]
    fn its_nose_lifts_as_it_climbs() {
        let (mut app, ship) = hangar(true);
        hold(&mut app, &[KeyCode::Space], 10);
        let rotation = app.world().get::<Transform>(ship).unwrap().rotation;
        let nose = rotation * Vec3::NEG_Z;
        assert!(nose.y > 0.1, "climbing, its nose is up: {nose}");
    }

    #[test]
    fn let_go_in_a_slide_the_jets_push_back() {
        let (mut app, ship) = hangar(true);
        app.world_mut().entity_mut(ship).insert(Thrust::default());
        hold(&mut app, &[KeyCode::Space], 10);
        hold(&mut app, &[KeyCode::KeyE], 10);
        hold(&mut app, &[], 1);
        let thrust = app.world().get::<Thrust>(ship).unwrap();
        assert!(
            thrust.push.x < 0.0,
            "drifting to starboard, they push to port: {thrust:?}"
        );
    }

    /// Presses `key` with Shift held for one frame, then lets go of both.
    fn shift_tap(app: &mut App, key: KeyCode) {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.press(KeyCode::ShiftLeft);
        input.press(key);
        app.update();
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.release_all();
        input.clear();
    }

    fn rolled(app: &App, ship: Entity) -> f32 {
        let rotation = app.world().get::<Transform>(ship).unwrap().rotation;
        let (_, _, roll) = rotation.to_euler(EulerRot::YXZ);
        roll
    }

    #[test]
    fn shift_q_rolls_it_right_round_to_port_and_throws_it_aside() {
        let (mut app, ship) = hangar(true);
        hold(&mut app, &[KeyCode::Space], 10);
        let (start, ..) = where_is(&app, ship);
        shift_tap(&mut app, KeyCode::KeyQ);
        hold(&mut app, &[], 2);
        assert!(rolled(&app, ship).abs() > 0.5, "part way round");
        hold(&mut app, &[], 10);
        let (at, ..) = where_is(&app, ship);
        assert!(
            at.x < start.x - 3.0,
            "thrown to port, -x at heading nought: {at}"
        );
        assert!(rolled(&app, ship).abs() < 0.1, "round and level again");
        assert!(state(&app, ship).roll.is_none());
    }

    #[test]
    fn a_roll_waits_for_the_last_and_never_on_the_ground() {
        let (mut app, ship) = hangar(true);
        shift_tap(&mut app, KeyCode::KeyE);
        assert!(state(&app, ship).roll.is_none(), "sat on the pad, no roll");

        hold(&mut app, &[KeyCode::Space], 10);
        shift_tap(&mut app, KeyCode::KeyE);
        assert!(state(&app, ship).roll.is_some());
        hold(&mut app, &[], 8);
        shift_tap(&mut app, KeyCode::KeyE);
        assert!(state(&app, ship).roll.is_none(), "not again so soon");
    }
}
