//! A player walked with WASD against the camera's turn, and a crowd that
//! wanders.
//!
//! Speed eases toward what is asked of it and facing turns toward where it is
//! going, and a figure moves along its facing: started, stopped and turned at
//! once, it slid off the mark and spun on the spot.
//!
//! The player wades into the sea and, past chest deep, swims: held with the
//! feet a set depth under the real surface, so the shoulders ride the swell,
//! and slower. Where the seabed comes up under them they stand again.
//!
//! Space jumps, off the ground and out of the water's reach: up at [`JUMP`],
//! brought down by [`GRAVITY`], still carried along at the pace it left at.

use std::f32::consts::TAU;

use bevy::prelude::*;

use crate::world::anchor::{Carried, Rebased};

mod acts;
pub mod baked;
pub mod brawler;
pub mod citizens;
mod couriers;
pub mod crowd;
pub mod decks;
mod garb;
mod gather;
pub mod guard;
pub mod mark;
pub mod nav;
mod rehearse;
pub mod talk;

use crate::actors::camera::{Followed, Orbit};
use crate::actors::figure::{Dodge, Figure, Landing, MAGAZINE, RELOAD, ROLL, yaw_of};
use crate::actors::vitals::Vitals;
use crate::craft::landing::{Clearing, LandingSpot};
use crate::places::solid::{AHEAD, Body, CLIMB, Climb, LEDGE, RADIUS, Reach, STEP, Solids, embody};
use crate::world::ocean::waves;
use crate::world::terrain::shore::Shore;
use crate::world::terrain::{EDGE, SEA, WADE, height, wading};

/// The walk's and the jog's own speeds, as Blender measured them from their
/// travel, so at a steady pace each plays as authored.
const WALK: f32 = 2.04;
/// With Shift held.
const RUN: f32 = 5.08;
/// With Shift held a while: a run kept up breaks into a sprint.
const SPRINT: f32 = 7.0;
const BREAKS_INTO: f32 = 1.2;
/// Crouched, with C.
const CREEP: f32 = 1.5;
/// Stamina a second a run or a hard swim costs.
const EXERTION: f32 = 12.0;
/// Of [`WALK`], for the crowd: 1.69 m/s, the pace of the walk it is drawn
/// with at its ease, as measured. At 0.6 that walk played at seven tenths
/// its speed.
const STROLL: f32 = 0.83;
/// Metres a second gained a second, and lost.
const SPEED_UP: f32 = 9.0;
const SLOW_DOWN: f32 = 14.0;
/// How fast a figure turns toward where it is going, as a rate of closing the
/// gap: about a fifth of a second to come round.
const TURN: f32 = 12.0;
const CROWD: u32 = 40;
/// A swimmer's feet under the surface: the shoulders just clear of it.
pub const SUBMERGED: f32 = 1.35;
/// How far over a swimmer's depth the feet may be and it still swim: a
/// swell lifts it that much before it has risen with it.
const AFLOAT: f32 = 0.5;
/// Swimming, and swimming hard with Shift.
const SWIM: f32 = 1.3;
const SWIM_HARD: f32 = 2.0;
/// Metres a second upward a jump leaves the ground at, and what brings it
/// down: a metre high and two thirds of a second in the air.
/// As the sample's own jump goes, measured off its sequence: 1.06 m up in
/// the third of a second after its feet leave the ground. At 4 m/s under
/// 9.8 the figure hung a quarter longer in the air than the body it was
/// drawn with, to four fifths the height.
const JUMP: f32 = 6.4;
const GRAVITY: f32 = 19.5;
/// Seconds after coming down that a figure is still landing.
pub const LANDING: f32 = 0.6;
/// Drop below its feet past which a figure walking off a prop falls rather
/// than steps down.
const FALL: f32 = 0.3;
/// How fast a figure steps up onto a prop's top, as a rate of closing the gap.
const STEP_UP: f32 = 25.0;
/// Steepest its feet follow the floor up or down, rise over run, and metres a
/// second they follow it standing: a flight of stairs is gone up and down as
/// the slope it is, not a riser at a time.
const PITCH: f32 = 0.8;
const SETTLE: f32 = 1.5;
/// Rise a metre along of the steepest slope walked up.
const SLOPE: f32 = 1.0;
/// Seconds a wanderer pushes against a prop before it goes round it.
const STUCK: f32 = 0.35;
/// Metres within which one of the crowd steers aside from another, how
/// hard, and how fast its stride comes down to the pace it makes.
const APART: f32 = 1.3;
const STEERS: f32 = 1.6;
const FEET_FOLLOW: f32 = 12.0;
/// How much of its steering aside goes to passing by the right, and metres
/// to a side it steps round what the ground does not show.
const PASSES: f32 = 0.7;
const ASIDE: f32 = 1.2;
/// A slide: C at a sprint. Metres a second it must be going to go down into
/// one, metres a second lost a second along the ground, and the pace and
/// the seconds it ends at, down on its haunches.
const SLIDES_FROM: f32 = RUN + 0.6;
const SLIDE_DRAG: f32 = 3.5;
const SLIDE_ENDS: f32 = 2.4;
const SLIDE_LASTS: f32 = 1.6;
/// Benches set about for the crowd, seconds one sits at least, and seconds
/// it takes getting up.
/// A roll: Ctrl with a way held, or with Q or E for left or right. Metres a
/// second it sets off at, of which it has half left when it is up, and the
/// stamina it costs.
/// Seconds a toss takes: the length of the sequence it is drawn with.
const TOSS: f32 = 1.0;
/// Seconds after a shot that the weapon is kept up.
const RAISED: f32 = 1.2;
const ROLL_PACE: f32 = 5.5;
const ROLL_COSTS: f32 = 15.0;
const BENCHES: usize = 5;
const SITS: f32 = 14.0;
const GETS_UP: f32 = 1.5;
/// A bench's seat: metres wide, high and deep. And metres ahead of its
/// middle that one going to sit walks to, and behind it that one sat is:
/// where the sample's sitting has the hips over the seat, as measured.
const SEAT: Vec3 = Vec3::new(1.7, 0.45, 0.45);
const BEFORE_IT: f32 = 0.75;
const SAT_BACK: f32 = 0.155;

pub struct PeoplePlugin;

/// What the player's weapon asks of the mouse: with one in hand the left
/// button fires rather than turning the eye, and aiming, the pointer is
/// kept and hidden and the mouse turns the eye by itself.
#[derive(Resource, Default, PartialEq, Eq, Clone, Copy)]
pub struct Sighting {
    pub armed: bool,
    pub aiming: bool,
}

impl Plugin for PeoplePlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.init_resource::<Sighting>()
            .add_plugins((
                nav::NavPlugin,
                decks::DecksPlugin,
                talk::TalkPlugin,
                brawler::BrawlersPlugin,
                couriers::CouriersPlugin,
            ))
            .init_resource::<Benches>()
            .init_resource::<garb::Vats>()
            .carry_resource::<Benches>()
            .carry_resource::<citizens::Spots>()
            .carry_resource::<citizens::Survey>()
            .carry::<Wander>()
            .carry::<Route>()
            .init_resource::<citizens::Spots>()
            .add_systems(Update, citizens::survey)
            .add_observer(crowd::hidden_until_ready)
            .add_systems(Startup, (spawn, furnish))
            .add_systems(
                Update,
                (post, acts::kit, mark::appear.after(post), mark::fell),
            )
            .add_systems(
                Update,
                (
                    walk,
                    (rest, rehearse::rehearse),
                    steady,
                    come_round.after(walk),
                    (
                        crowd::tier,
                        crowd::figures,
                        garb::dye,
                        crowd::bodies,
                        crowd::drift,
                        crowd::talks,
                        crowd::gives_way,
                        crowd::pace,
                        wander,
                    )
                        .chain(),
                    (guard::engage.after(walk), accompany.after(guard::engage))
                        .run_if(crate::tools::views::ally_free),
                ),
            );
    }
}

#[derive(Component)]
pub struct Player;

/// Where the player walks to on its own while no way is held.
#[derive(Component, Clone, Copy, Debug)]
pub struct Going(pub Vec3);

impl Carried for Wander {
    fn carry(&mut self, by: &Rebased) {
        self.goal.carry(by);
        self.way.carry(by);
        self.yaw += by.yaw();
    }
}

#[derive(Component)]
#[require(crowd::Tier, Seat)]
struct Wander {
    seed: u32,
    goal: Vec2,
    /// The way it last went, for when it is made a figure again.
    yaw: f32,
    /// The places of a way round what held it, to go by in turn.
    way: Vec<Vec2>,
    resting: f32,
    /// Seconds it has been held by a prop on its way.
    stuck: f32,
    /// One of the city's, that goes by its streets' spots (`citizens`).
    city: bool,
}

/// The bench one of the crowd is going to or on, seconds it has yet to sit
/// there, and seconds it has yet to take getting up.
#[derive(Component, Default)]
struct Seat {
    bench: Option<usize>,
    sat: f32,
    rising: f32,
}

/// A bench: where its middle is, and the way one sat on it faces.
#[derive(Clone, Copy)]
struct Bench {
    at: Vec3,
    yaw: f32,
    taken: bool,
}

impl Bench {
    fn ahead(&self) -> Vec2 {
        Vec2::new(-self.yaw.sin(), -self.yaw.cos())
    }
}

#[derive(Resource, Default)]
struct Benches(Vec<Bench>);

impl Carried for Benches {
    fn carry(&mut self, by: &Rebased) {
        for bench in &mut self.0 {
            bench.at.carry(by);
            bench.yaw += by.yaw();
        }
    }
}

/// Where the benches are: the first level places clear of what is scattered
/// that the crowd's own goals come to, each facing the world's middle.
fn bench_sites() -> Vec<Bench> {
    (0..400)
        .map(|n| goal(7919 + n, 0))
        .filter(|at| {
            let level = height(at.x, at.y);
            at.length() > 5.0
                && level > wading() + 0.5
                && crate::places::props::clear(*at, 2.2)
                && [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y]
                    .into_iter()
                    .all(|off| (height(at.x + off.x, at.y + off.y) - level).abs() < 0.1)
        })
        .fold(Vec::<Bench>::new(), |mut sites, at| {
            if sites.len() < BENCHES && sites.iter().all(|b| b.at.xz().distance(at) > 6.0) {
                sites.push(Bench {
                    at: Vec3::new(at.x, height(at.x, at.y), at.y),
                    yaw: yaw_of(-at.normalize()),
                    taken: false,
                });
            }
            sites
        })
}

fn furnish(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let sites = bench_sites();
    let wood = materials.add(StandardMaterial {
        base_color: Color::srgb(0.45, 0.32, 0.2),
        perceptual_roughness: 0.85,
        ..default()
    });
    let seat = meshes.add(Cuboid::new(SEAT.x, 0.07, SEAT.z));
    let back = meshes.add(Cuboid::new(SEAT.x, 0.4, 0.06));
    let leg = meshes.add(Cuboid::new(0.08, SEAT.y - 0.07, SEAT.z - 0.06));
    for bench in &sites {
        commands
            .spawn((
                Transform::from_translation(bench.at)
                    .with_rotation(Quat::from_rotation_y(bench.yaw)),
                Visibility::default(),
            ))
            .with_children(|parts| {
                parts.spawn((
                    Mesh3d(seat.clone()),
                    MeshMaterial3d(wood.clone()),
                    Transform::from_xyz(0.0, SEAT.y - 0.035, 0.0),
                ));
                parts.spawn((
                    Mesh3d(back.clone()),
                    MeshMaterial3d(wood.clone()),
                    Transform::from_xyz(0.0, SEAT.y + 0.3, SEAT.z / 2.0 + 0.03),
                ));
                for side in [-1.0, 1.0] {
                    parts.spawn((
                        Mesh3d(leg.clone()),
                        MeshMaterial3d(wood.clone()),
                        Transform::from_xyz(
                            side * (SEAT.x / 2.0 - 0.12),
                            (SEAT.y - 0.07) / 2.0,
                            0.0,
                        ),
                    ));
                }
                parts.spawn((
                    Transform::from_xyz(0.0, SEAT.y / 2.0, 0.0),
                    crate::places::solid::prop(avian3d::prelude::Collider::cuboid(
                        SEAT.x, SEAT.y, SEAT.z,
                    )),
                ));
            });
    }
    info!(
        "people: benches at {:?}",
        sites.iter().map(|b| b.at.xz()).collect::<Vec<_>>()
    );
    commands.insert_resource(Benches(sites));
}

fn spawn(mut commands: Commands) {
    // `RENTEARTH_START=x,z` stands the player elsewhere, for a shot of it.
    let start = crate::base::dev::get("RENTEARTH_START")
        .and_then(|v| {
            let (x, z) = v.split_once(',')?;
            Some(Vec2::new(x.trim().parse().ok()?, z.trim().parse().ok()?))
        })
        .unwrap_or(Vec2::ZERO);
    // `RENTEARTH_OUTFIT=<name>` dresses the player in another, or in none;
    // `<name>,head=0` or `<name>,feet=<other>` by the piece (`gear::Wears::parse`).
    let outfit = crate::base::dev::get("RENTEARTH_OUTFIT")
        .unwrap_or("soldier_v1")
        .to_string();
    // `RENTEARTH_CROUCH=1` starts the player down, for a shot of it.
    let crouched = crate::base::dev::get("RENTEARTH_CROUCH").is_some_and(|v| v == "1");
    let mut player = commands.spawn((
        Player,
        Followed,
        Figure {
            crouched,
            // `RENTEARTH_SIT=1` has the player sat, for a shot of it.
            seated: crate::base::dev::get("RENTEARTH_SIT").is_some_and(|v| v == "1"),
            ..default()
        },
        Vitals::adventurer(),
        Transform::from_xyz(start.x, height(start.x, start.y), start.y),
    ));
    if !outfit.is_empty() && outfit != "0" {
        player.insert(crate::items::gear::Wears::parse(&outfit));
    }
    // `RENTEARTH_CARRIAGE=<name>` has the player carry themselves that way.
    if let Some(carriage) = crate::base::dev::get("RENTEARTH_CARRIAGE") {
        player.insert(crate::actors::model::Carriage(carriage.into()));
    }
    let player = player.id();
    embody(&mut commands, player);
    // `RENTEARTH_ALLY=<cast>` brings another character along, `0` none.
    let ally = crate::base::dev::get("RENTEARTH_ALLY")
        .unwrap_or(ALLY)
        .to_string();
    if ally != "0" && crate::actors::model::exported_as(&ally) {
        let at = start + BESIDE;
        let ally = commands
            .spawn((
                Ally,
                Route::default(),
                guard::Fight::default(),
                Npc(ally.clone()),
                crate::actors::model::Cast(ally),
                Figure::default(),
                Transform::from_xyz(at.x, height(at.x, at.y), at.y),
            ))
            .id();
        embody(&mut commands, ally);
        // `RENTEARTH_ALLY_CARRIAGE=<name>` has her carry herself that way.
        if let Some(carriage) = crate::base::dev::get("RENTEARTH_ALLY_CARRIAGE") {
            commands
                .entity(ally)
                .insert(crate::actors::model::Carriage(carriage.into()));
        }
        // `RENTEARTH_ALLY_OUTFIT=<name>` dresses her in another, or in none,
        // or by the piece as the player's.
        let outfit = crate::base::dev::get("RENTEARTH_ALLY_OUTFIT")
            .unwrap_or("soldier_v1,head=0")
            .to_string();
        commands.entity(ally).insert(garb::ALLY);
        if !outfit.is_empty() && outfit != "0" {
            commands
                .entity(ally)
                .insert(crate::items::gear::Wears::parse(&outfit));
        }
    }
    let at = start + BROKER;
    let broker = commands
        .spawn((
            Npc(BROKER_ROW.into()),
            Figure {
                yaw: BROKER.x.atan2(BROKER.y),
                ..default()
            },
            garb::BROKER.wears(),
            garb::BROKER,
            Transform::from_xyz(at.x, height(at.x, at.y), at.y),
        ))
        .id();
    embody(&mut commands, broker);
    // `RENTEARTH_CROWD=<n>` is how many there are: the nearest are figures
    // (`crowd::tier`), the rest only go about.
    let crowd = crate::base::dev::get("RENTEARTH_CROWD")
        .and_then(|v| v.parse().ok())
        .unwrap_or(CROWD);
    for seed in 1..=crowd {
        let at = goal(seed, 0);
        commands.spawn((
            Wander {
                seed,
                goal: at,
                yaw: 0.0,
                way: Vec::new(),
                resting: 0.0,
                stuck: 0.0,
                city: false,
            },
            Transform::from_xyz(at.x, height(at.x, at.y), at.y),
            Visibility::default(),
        ));
    }
}

/// Who someone is, by their npcdb ref, whatever model they are drawn in.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Npc(pub String);

/// The bounty broker: where they stand from the start, facing it, metres
/// off the player once set down away from the ship.
pub(crate) const BROKER_ROW: &str = "rentearth-broker";
const BROKER: Vec2 = Vec2::new(-3.0, -4.0);
const BROKER_OFF: f32 = 4.0;

/// Stands the broker by the player once the city has set them down, and
/// again once the starship lands them beside it: on the side away from the
/// nearest ship, facing them.
#[allow(clippy::type_complexity)]
fn post(
    arrival: Option<Res<crate::places::city::Arrival>>,
    player: Query<&Transform, (With<Player>, Without<Npc>)>,
    ships: Query<
        &Transform,
        (
            Or<(
                With<crate::craft::ship::Ship>,
                With<crate::craft::starship::Starship>,
            )>,
            Without<Npc>,
            Without<Player>,
        ),
    >,
    landed: Query<(), Added<crate::craft::starship::Starship>>,
    mut npcs: Query<
        (Entity, &Npc, &mut Transform, &mut Figure),
        (
            Without<Player>,
            Without<crate::craft::ship::Ship>,
            Without<crate::craft::starship::Starship>,
        ),
    >,
    (mut commands, time, sight): (Commands, Res<Time>, crate::actors::sight::Sight),
    (mut posted, mut stood, mut waited): (Local<bool>, Local<bool>, Local<f32>),
) {
    if !landed.is_empty() {
        *posted = false;
    }
    if *posted || arrival.is_none_or(|arrival| *arrival != crate::places::city::Arrival::Arrived) {
        return;
    }
    let Ok(stand) = player.single() else {
        return;
    };
    let from = stand.translation.xz();
    let away = ships
        .iter()
        .map(|ship| from - ship.translation.xz())
        .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
        .unwrap_or(BROKER)
        .normalize_or(Vec2::NEG_Y);
    let Some((broker, _, mut at, mut figure)) =
        npcs.iter_mut().find(|(_, npc, ..)| npc.0 == BROKER_ROW)
    else {
        return;
    };
    let to = from + away * BROKER_OFF;
    let to = Vec3::new(to.x, stand.translation.y, to.y);
    let yaw = away.x.atan2(away.y);
    if *stood && (sight.sees(at.translation) || sight.sees(to)) {
        *waited += time.delta_secs();
        if *waited > crate::actors::sight::PATIENCE {
            (*posted, *waited) = (true, 0.0);
            commands
                .entity(broker)
                .insert(crate::actors::sight::Comes::there(to, yaw));
        }
        return;
    }
    (*posted, *stood, *waited) = (true, true, 0.0);
    at.translation = to;
    figure.on = Some(stand.translation.y);
    figure.yaw = yaw;
    info!("people: the broker stands at {:.1}", at.translation);
}

/// The player's ally: another character, who keeps at the player's side.
#[derive(Component)]
pub struct Ally;

/// The character the ally is drawn as, by default.
const ALLY: &str = "rentearth-lucky";
/// Where the ally keeps, in the player's own frame: metres to the right and
/// behind.
const BESIDE: Vec2 = Vec2::new(1.6, 1.4);
/// Metres from that place within which the ally stands rather than goes.
const ALLY_CLOSE: f32 = 0.5;
/// Metres off beyond which the ally runs rather than keeps pace, and beyond
/// which she is lost (the player flew, or fell) and joins them where they are.
const ALLY_HURRIES: f32 = 6.0;
const ALLY_LOST: f32 = 40.0;
/// Metres from them she joins them, out of the eye's sight.
const JOINS_FROM: f32 = 9.0;
/// Metres ahead of her the ally looks for footing before she steps.
const LOOKS_AHEAD: f32 = 0.7;

/// Where the ally keeps beside a leader at `at` facing `yaw`.
fn beside(at: Vec2, yaw: f32) -> Vec2 {
    let turn = Quat::from_rotation_y(yaw);
    let right = (turn * Vec3::X).xz();
    let back = (turn * Vec3::Z).xz();
    at + right * BESIDE.x + back * BESIDE.y
}

/// How fast the ally goes `off` metres from her place beside a leader going
/// at `pace`: the leader's pace and the gap closed over a second or so, up
/// to a run, or a sprint when far behind; nothing when there.
fn keeping_up(off: f32, pace: f32) -> f32 {
    if off < ALLY_CLOSE {
        return 0.0;
    }
    let most = if off > ALLY_HURRIES { SPRINT } else { RUN };
    (pace + off * 1.2).min(most)
}

type Following = (
    &'static mut Transform,
    &'static mut Figure,
    Option<&'static Body>,
    &'static mut Route,
    Option<&'static mut crate::actors::model::Weapon>,
    &'static guard::Fight,
    Option<&'static crate::craft::seat::Joining>,
);

/// What the ally follows: where her leader is, how they go, whether they
/// fly, and their weapon.
type Leading = (
    &'static Transform,
    &'static Figure,
    Has<crate::craft::ship::Aboard>,
    Option<&'static crate::actors::model::Weapon>,
);

/// The way the ally is going by: the places yet to go by, where it led
/// when it was found, and seconds since it was.
#[derive(Component, Default)]
struct Route {
    way: Vec<Vec2>,
    led_to: Vec2,
    since: f32,
}

impl Carried for Route {
    fn carry(&mut self, by: &Rebased) {
        self.way.carry(by);
        self.led_to.carry(by);
    }
}

/// Seconds a route is gone by before another is looked for, and metres its
/// end may be from where the ally is now wanted before one is at once.
const REROUTED: f32 = 0.5;
const LED_ASTRAY: f32 = 1.5;
/// Metres from a place on the way at which it is gone by.
const GONE_BY: f32 = 0.6;
/// Metres past a landing ship's clearing that those caught in it run to.
const CLEAR_BY: f32 = 4.0;

/// The ally keeps beside the player on foot, faces the way they face when
/// they stand, and waits where she is while they fly.
#[allow(clippy::type_complexity)]
fn accompany(
    time: Res<Time>,
    leader: Query<Leading, (With<Player>, Without<Ally>)>,
    mut allies: Query<
        Following,
        (
            With<Ally>,
            Without<Player>,
            Without<crate::craft::seat::Sitting>,
            Without<crate::actors::crew::Boarding>,
            Without<crate::actors::crew::Inside>,
        ),
    >,
    nav: Res<nav::Nav>,
    decks: Res<decks::Decks>,
    solids: Solids,
    sight: crate::actors::sight::Sight,
) {
    let dt = time.delta_secs();
    let Ok((lead, leading, aboard, armed)) = leader.single() else {
        return;
    };
    for (mut transform, mut figure, body, mut route, weapon, fight, joining) in &mut allies {
        // Fighting, she is where the fight has her.
        if fight.target.is_some() {
            continue;
        }
        // She has her weapon out when her leader has theirs.
        if let (Some(mut weapon), Some(armed)) = (weapon, armed)
            && weapon.drawn != armed.drawn
        {
            weapon.drawn = armed.drawn;
        }
        // Her place beside her leader, or on their other side, or behind,
        // wherever there is footing: beside a leader at an edge was over it.
        let at = lead.translation.xz();
        let aside = beside(at, leading.yaw) - at;
        // Or where she stands to sit, joining her leader sat.
        let place = match joining {
            Some(joining) => joining.stand.xz(),
            None => [
                0.0,
                -std::f32::consts::FRAC_PI_2,
                std::f32::consts::FRAC_PI_2,
                std::f32::consts::PI,
            ]
            .into_iter()
            .map(|turn| at + Vec2::from_angle(turn).rotate(aside))
            .find(|place| nav::footing(*place, lead.translation.y, &solids))
            .unwrap_or(at),
        };
        let off = (place - transform.translation.xz()).length();
        // Round what stands between, by a route found again as her place
        // moves; straight at it where there is none known.
        route.since += dt;
        if route.since > REROUTED || route.led_to.distance(place) > LED_ASTRAY {
            // Over what is built by its mesh, which knows one floor from
            // another; over the ground by the survey of it.
            let built = (leading.on.is_some() || figure.on.is_some())
                .then(|| {
                    decks.route(
                        transform.translation,
                        Vec3::new(place.x, lead.translation.y, place.y),
                    )
                })
                .flatten()
                .map(|way| way.into_iter().map(|at| at.xz()).collect::<Vec<_>>())
                .filter(|way| !way.is_empty());
            route.way = built
                .or_else(|| nav.route(transform.translation.xz(), place))
                .unwrap_or_else(|| vec![place]);
            route.led_to = place;
            route.since = 0.0;
        }
        while route.way.len() > 1 && route.way[0].distance(transform.translation.xz()) < GONE_BY {
            route.way.remove(0);
        }
        // The last of the way is her place as it was when the way was
        // found, and her leader has gone on since: with nothing between she
        // goes at her place as it is. Gone at as it was, she overran it,
        // turned back on it, and went round in circles behind a leader
        // walking.
        let next = match route.way.len() > 1 {
            true => route.way[0],
            false => place,
        };
        let to = match (next - transform.translation.xz()).try_normalize() {
            Some(way) => way * off.max(1e-3),
            None => place - transform.translation.xz(),
        };
        if !aboard && off > ALLY_LOST {
            let y = lead.translation.y;
            let joins = (0..8)
                .map(|n| at + Vec2::from_angle(n as f32 * TAU / 8.0) * JOINS_FROM)
                .filter(|to| nav::footing(*to, y, &solids))
                .find(|to| !sight.sees(Vec3::new(to.x, y, to.y)))
                .unwrap_or(place);
            transform.translation = Vec3::new(joins.x, y, joins.y);
            figure.speed = 0.0;
            figure.yaw = leading.yaw;
            route.way.clear();
            route.since = REROUTED;
            continue;
        }
        // Nor a step off an edge on the way.
        let ahead = transform.translation.xz() + to.normalize_or_zero() * LOOKS_AHEAD;
        let wanted = if aboard || !nav::footing(ahead, transform.translation.y, &solids) {
            0.0
        } else if joining.is_some() {
            (off * 2.0).min(WALK) * f32::from(u8::from(off > 0.1))
        } else {
            keeping_up(off, leading.speed)
        };
        figure.yaw = match wanted > 0.0 {
            true => turned(figure.yaw, yaw_of(to / off), dt),
            false if !aboard => turned(figure.yaw, leading.yaw, dt),
            false => figure.yaw,
        };
        figure.speed = eased(figure.speed, wanted, dt);
        advance(&mut transform, &mut figure, body, dt, None, &solids, true);
    }
}

fn goal(seed: u32, step: u32) -> Vec2 {
    let mix = |salt: u32| {
        let mut z = seed.wrapping_mul(0x27d4_eb2d) ^ step.wrapping_mul(0x1656_67b1) ^ salt;
        z ^= z >> 15;
        z = z.wrapping_mul(0x85eb_ca6b);
        (z ^ (z >> 13)) as f32 / u32::MAX as f32
    };
    let reach = 18.0_f32.min(EDGE - 2.0);
    let at_home = Vec2::new(mix(1) * 2.0 - 1.0, mix(2) * 2.0 - 1.0) * reach;
    Rebased::from_home(&crate::world::planet::now()).ground(at_home)
}

/// The player on foot: aboard a ship, the ship's controls have the keys, and
/// sat, the seat has them.
type OnFoot = (
    With<Player>,
    Without<crate::craft::ship::Aboard>,
    Without<crate::craft::seat::Sitting>,
);

/// The player sat, or at a ship's controls.
type Resting = (
    With<Player>,
    Or<(
        With<crate::craft::ship::Aboard>,
        With<crate::craft::seat::Sitting>,
    )>,
);

/// Sat or at a ship's controls, the player rests as it would standing still.
pub(crate) fn rest(time: Res<Time>, mut player: Query<&mut Vitals, Resting>) {
    let dt = time.delta_secs();
    for mut vitals in &mut player {
        let mut rested = *vitals;
        rested.health.rest(dt);
        rested.mana.rest(dt);
        rested.stamina.rest(dt);
        vitals.set_if_neq(rested);
    }
}

/// Seconds the player lies emptied of health before they get up, whole.
const DOWN: f32 = 6.0;

/// The player down gets up again a while after, whole: not one floored,
/// nor still going down by a move, whose getting up is their own.
#[allow(clippy::type_complexity)]
fn come_round(
    mut player: Query<
        (&mut Figure, &mut Vitals),
        (With<Player>, Without<crate::combat::melee::Pair>),
    >,
) {
    for (mut figure, mut vitals) in &mut player {
        if figure.fallen.is_some_and(|since| since >= DOWN) && !figure.floored {
            figure.fallen = None;
            vitals.health.now = vitals.health.most;
        }
    }
}

/// Sat or at a ship's controls nothing moves the player but the seat, and
/// nothing would end their reeling.
pub(crate) fn steady(mut player: Query<&mut Figure, Resting>) {
    for mut figure in &mut player {
        if figure.reeling() {
            figure.steady();
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn walk(
    time: Res<Time>,
    sea_time: Res<Time<Virtual>>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    orbit: Res<Orbit>,
    shore: Option<Res<Shore>>,
    mut player: Query<
        (
            &mut Transform,
            &mut Figure,
            &mut Vitals,
            Option<&Body>,
            Option<&crate::actors::model::Weapon>,
            Option<&Going>,
        ),
        OnFoot,
    >,
    solids: Solids,
    mut ran: Local<f32>,
    mut sighting: Local<bool>,
    mut mouse: ResMut<Sighting>,
) {
    let Ok((mut transform, mut figure, mut vitals, body, weapon, going)) = player.single_mut()
    else {
        return;
    };
    let mut input = Vec2::ZERO;
    for (key, way) in [
        (KeyCode::KeyW, Vec2::NEG_Y),
        (KeyCode::KeyS, Vec2::Y),
        (KeyCode::KeyA, Vec2::NEG_X),
        (KeyCode::KeyD, Vec2::X),
    ] {
        if keys.pressed(key) {
            input += way;
        }
    }
    if input == Vec2::ZERO
        && let Some(Going(to)) = going
        && let Some(way) = (to.xz() - transform.translation.xz()).try_normalize()
    {
        input = Vec2::from_angle(orbit.yaw).rotate(way);
    }
    let dt = time.delta_secs();
    if keys.just_pressed(KeyCode::Space)
        && may_jump(&figure)
        && figure.climb.is_none()
        && !figure.helpless()
    {
        figure.rising = JUMP;
        figure.aloft = Some(0.0);
        figure.landed = None;
    }
    // C at a sprint goes down into a slide, which carries it on the way it
    // was going, slowing, and leaves it on its haunches; C at any other
    // pace goes down onto them, or up. `RENTEARTH_SLIDE=1` holds one, for a
    // shot.
    static HELD: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let held =
        *HELD.get_or_init(|| crate::base::dev::get("RENTEARTH_SLIDE").is_some_and(|v| v == "1"));
    let down = figure.aloft.is_none() && !figure.swimming && figure.climb.is_none();
    if (keys.just_pressed(KeyCode::KeyC) || held) && down && figure.sliding.is_none() {
        match (figure.speed > SLIDES_FROM && !figure.crouched) || held {
            true => figure.sliding = Some(0.0),
            false => figure.crouched = !figure.crouched,
        }
    }
    if let Some(since) = figure.sliding {
        let over = !down || ((since > SLIDE_LASTS || figure.speed < SLIDE_ENDS) && !held);
        figure.sliding = (!over).then_some(since + dt);
        figure.crouched = over && down;
    }
    // G tosses a smoke grenade, if it has one and is not about another.
    figure.tossed += dt;
    if keys.just_pressed(KeyCode::KeyG)
        && figure.grenades > 0
        && figure.tossed > TOSS
        && figure.reloading.is_none()
        && figure.rolling.is_none()
        && figure.sliding.is_none()
        && figure.climb.is_none()
        && !figure.swimming
        && !figure.helpless()
    {
        figure.tossed = 0.0;
        figure.grenades = figure.grenades.saturating_sub(1);
    }
    // R changes the magazine of a weapon in hand, if it is not full.
    figure.clicked += dt;
    let in_hand = weapon.is_some_and(|weapon| weapon.in_hand());
    // V strikes with the weapon in hand.
    figure.bashed += dt;
    if keys.just_pressed(KeyCode::KeyV)
        && in_hand
        && figure.bashed > crate::actors::figure::BASH
        && figure.reloading.is_none()
        && figure.rolling.is_none()
        && figure.sliding.is_none()
        && figure.climb.is_none()
        && !figure.swimming
        && !figure.helpless()
    {
        figure.bashed = 0.0;
    }
    if keys.just_pressed(KeyCode::KeyR)
        && in_hand
        && figure.rounds < MAGAZINE
        && figure.reloading.is_none()
    {
        figure.reloading = Some(0.0);
    }
    figure.reloading = match figure.reloading {
        Some(_) if !in_hand => None,
        Some(since) if since + dt >= RELOAD => {
            figure.rounds = MAGAZINE;
            None
        }
        Some(since) => Some(since + dt),
        None => None,
    };
    // A hit taken and going down are set by what hurts it (`beast`).
    figure.struck += dt;
    figure.fallen = figure.fallen.map(|since| since + dt);
    figure.getting_up = figure
        .getting_up
        .map(|into| into + dt)
        .filter(|into| *into < crate::actors::figure::GETS_UP + 1.0);
    if figure.helpless() {
        input = Vec2::ZERO;
    }
    // Ctrl with a way held rolls that way, and with Q or E to the left or
    // the right of where the eye looks.
    let aside = match (keys.pressed(KeyCode::KeyQ), keys.pressed(KeyCode::KeyE)) {
        (true, false) => Vec2::NEG_X,
        (false, true) => Vec2::X,
        _ => input,
    };
    let asked = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight])
        && aside != Vec2::ZERO
        && keys.any_just_pressed([
            KeyCode::ControlLeft,
            KeyCode::ControlRight,
            KeyCode::KeyW,
            KeyCode::KeyA,
            KeyCode::KeyS,
            KeyCode::KeyD,
            KeyCode::KeyQ,
            KeyCode::KeyE,
        ]);
    if asked
        && down
        && !figure.helpless()
        && figure.rolling.is_none()
        && figure.sliding.is_none()
        && figure.landed.is_none()
        && vitals.stamina.now >= ROLL_COSTS
    {
        // Ahead of where it faces it turns to and rolls; back or aside it
        // leaps without turning.
        let heading = Vec2::from_angle(-orbit.yaw).rotate(aside.normalize());
        let off = yaw_of(heading) - figure.yaw;
        let off = off.sin().atan2(off.cos());
        figure.dodge = Dodge::toward(off);
        match figure.dodge {
            Dodge::Roll => {
                figure.yaw = yaw_of(heading);
                figure.bearing = 0.0;
            }
            _ => figure.bearing = off,
        }
        figure.crouched = false;
        figure.rolling = Some(0.0);
        vitals.stamina.spend(ROLL_COSTS);
    }
    if let Some(since) = figure.rolling {
        figure.rolling = (down && since + dt < ROLL).then_some(since + dt);
    }
    // Nor crouched off the ground, or in the water.
    if figure.aloft.is_some() || figure.swimming || figure.climb.is_some() {
        figure.crouched = false;
    }
    // No rest while Shift is held, or an empty run stutters on and off.
    let pressing =
        keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) && input != Vec2::ZERO;
    let hard = pressing
        && vitals.stamina.now > 0.0
        && !figure.crouched
        && figure.sliding.is_none()
        && figure.rolling.is_none();
    *ran = if hard { *ran + dt } else { 0.0 };
    let mut spent = *vitals;
    spent.health.rest(dt);
    spent.mana.rest(dt);
    if hard {
        spent.stamina.spend(EXERTION * dt);
    } else if !pressing {
        spent.stamina.rest(dt);
    }
    if tireless() {
        spent.stamina.now = spent.stamina.most;
    }
    vitals.set_if_neq(spent);
    // The shader's clock, so the swell swum in is the swell drawn.
    let sea = shore
        .as_deref()
        .filter(|_| wet())
        .map(|s| (s, sea_time.elapsed_secs_wrapped()));
    // Measured from what it stands on: on a prop's top (a deck, the city's
    // floors over the sea) it is not in the water below.
    let on = figure.on;
    let feet = transform.translation.y;
    figure.swimming = sea.is_some_and(|(s, t)| {
        let at = transform.translation.xz();
        let ground = on.unwrap_or_else(|| height(at.x, at.y));
        let surface = waves::surface(s, at, t).0;
        // And down in it: falling from a deck far over deep water it swam
        // the whole way down.
        surface - ground > SUBMERGED && feet < surface - SUBMERGED + AFLOAT
    });
    let wanted = match (input == Vec2::ZERO, figure.swimming) {
        (true, _) => 0.0,
        (false, true) if hard => SWIM_HARD,
        (false, true) => SWIM,
        (false, false) if figure.crouched => CREEP,
        // A sprint goes the way it faces.
        (false, false) if hard && *ran > BREAKS_INTO && figure.bearing.abs() < 0.4 => SPRINT,
        (false, false) if hard => RUN,
        (false, false) => WALK,
    };
    // Aiming, with the right button held, it faces where the eye looks and
    // steps aside or back to go another way; otherwise, weapon or none, it
    // turns to face the way it goes. `RENTEARTH_AIM=toggle` has a press of
    // the button take up the aim and another let it go, and
    // `RENTEARTH_AIM=1` holds it, for a shot.
    static HOW: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let how = HOW.get_or_init(|| {
        crate::base::dev::get("RENTEARTH_AIM")
            .unwrap_or_default()
            .to_string()
    });
    if buttons.just_pressed(MouseButton::Right) {
        *sighting = !*sighting;
    }
    let asked = match how.as_str() {
        "toggle" => *sighting,
        "1" => true,
        _ => buttons.pressed(MouseButton::Right),
    };
    let aiming = asked
        && weapon.is_some_and(|weapon| weapon.drawn)
        && !figure.swimming
        && figure.climb.is_none()
        && figure.sliding.is_none()
        && figure.rolling.is_none();
    mouse.set_if_neq(Sighting {
        armed: weapon.is_some_and(|weapon| weapon.in_hand()),
        aiming,
    });
    // A shot from the hip has the weapon up and the body round to where
    // the eye looks for a while after: fired as it was carried, the barrel
    // was at the floor and the shot went where the eye looked.
    let aiming = aiming
        || (in_hand
            && figure.fired < RAISED
            && !figure.swimming
            && figure.climb.is_none()
            && figure.sliding.is_none()
            && figure.rolling.is_none());
    figure.aiming = aiming;
    if aiming {
        let ahead = Vec2::from_angle(-orbit.yaw).rotate(Vec2::NEG_Y);
        figure.yaw = turned(figure.yaw, yaw_of(ahead), dt);
        if input != Vec2::ZERO {
            let heading = Vec2::from_angle(-orbit.yaw).rotate(input.normalize());
            let off = yaw_of(heading) - figure.yaw;
            figure.bearing = off.sin().atan2(off.cos());
        }
    } else {
        if figure.rolling.is_none() {
            figure.bearing = 0.0;
        }
        // A slide goes the way it went down.
        if input != Vec2::ZERO && figure.sliding.is_none() && figure.rolling.is_none() {
            let heading = Vec2::from_angle(-orbit.yaw).rotate(input.normalize());
            figure.yaw = turned(figure.yaw, yaw_of(heading), dt);
        }
    }
    // Down hard, it is not going anywhere until it is up.
    let wanted = match figure.landed {
        Some(_) if figure.landing == Landing::Heavy => 0.0,
        _ => wanted,
    };
    figure.speed = match (figure.rolling, figure.sliding) {
        (Some(since), _) => ROLL_PACE * (1.0 - 0.5 * since / ROLL),
        (None, Some(_)) => (figure.speed - SLIDE_DRAG * dt).max(0.0),
        (None, None) => eased(figure.speed, wanted, dt),
    };
    // `RENTEARTH_GOTO=x,y,z@seconds` sets the player down there once, that
    // long into the run, and `RENTEARTH_TRACE=1` logs where it is each
    // frame: for following a fault at one place in the city.
    static GOTO: std::sync::OnceLock<Option<(Vec3, f32)>> = std::sync::OnceLock::new();
    static GONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let goto = *GOTO.get_or_init(|| {
        let given = crate::base::dev::get("RENTEARTH_GOTO")?;
        let (place, when) = given.split_once('@')?;
        let at: Vec<f32> = place
            .split(',')
            .filter_map(|v| v.trim().parse().ok())
            .collect();
        Some((
            Vec3::new(*at.first()?, *at.get(1)?, *at.get(2)?),
            when.parse().ok()?,
        ))
    });
    if let Some((at, when)) = goto
        && time.elapsed_secs() >= when
        && !GONE.swap(true, std::sync::atomic::Ordering::Relaxed)
    {
        transform.translation = at;
        figure.on = Some(at.y);
        figure.aloft = None;
        figure.rising = 0.0;
    }
    if crate::base::dev::set("RENTEARTH_TRACE") {
        info!(
            "TRACE t {:.2} at {:.2} {:.2} {:.2} speed {:.1} aloft {:?} rising {:.1} on {:?} climb {:?}",
            time.elapsed_secs(),
            transform.translation.x,
            transform.translation.y,
            transform.translation.z,
            figure.speed,
            figure.aloft.map(|a| (a * 100.0).round() / 100.0),
            figure.rising,
            figure.on,
            figure
                .climb
                .map(|c| (c.reach, (c.since * 100.0).round() / 100.0, c.to.y)),
        );
    }
    // It looks where the eye does: the eye above it looks down.
    figure.aim = if aiming { -orbit.pitch } else { 0.0 };
    // Rolled or slid into a wall it does not get up onto it: the climb took
    // the roll's place half way through.
    let climbs = figure.rolling.is_none() && figure.sliding.is_none();
    advance(&mut transform, &mut figure, body, dt, sea, &solids, climbs);
}

/// `RENTEARTH_STAMINA=infinite` keeps the player's stamina full, to cross
/// the city testing it.
fn tireless() -> bool {
    static TIRELESS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TIRELESS
        .get_or_init(|| crate::base::dev::get("RENTEARTH_STAMINA").is_some_and(|v| v == "infinite"))
}

/// Whether a figure can leave the ground: on it, and not swimming.
fn may_jump(figure: &Figure) -> bool {
    figure.aloft.is_none() && !figure.swimming
}

/// A body at `y` going up at `rising`, a step `dt` on under gravity, over
/// ground at `under`: where it is, how fast it rises, and whether it came
/// down on the ground this step.
fn flown(y: f32, rising: f32, under: f32, dt: f32) -> (f32, f32, bool) {
    let rising = rising - GRAVITY * dt;
    let y = y + rising * dt;
    match y <= under && rising <= 0.0 {
        true => (under, 0.0, true),
        false => (y, rising, false),
    }
}

/// Metres a deck may be dropped off onto another, and the land far enough
/// below it that a step off is a step into space.
const DROP: f32 = 8.0;
const VOID: f32 = 100.0;
/// Metres a second the decks draw back one gone off them over the void, and
/// how near the deck they stood on last they are set down on it.
const DRAWN_BACK: f32 = 8.0;
const SET_BACK: f32 = 0.3;

/// Where a figure off the ground at `feet` over the void is drawn to this
/// step, toward the deck it last stood on, and whether it is back on it.
fn drawn_back(feet: Vec3, deck: Vec3, dt: f32) -> (Vec3, bool) {
    let way = deck - feet;
    let step = DRAWN_BACK * dt;
    match way.length() <= step.max(SET_BACK) {
        true => (deck, true),
        false => (feet + way.normalize() * step, false),
    }
}

/// Whether under `at`, for a figure with its feet at `feet`, is the void:
/// the land far below, and no deck within a drop.
fn void_under(solids: &Solids, feet: Vec3, at: Vec2) -> bool {
    feet.y - height(at.x, at.y) > VOID
        && solids
            .top(at, feet.y + STEP + 0.5)
            .is_none_or(|top| feet.y - top > DROP)
}

/// `to`, or as near as the deck under `feet` lets: over the void, out in
/// space, the decks are the ground, and a step off them is slid along the
/// edge instead.
fn decked(solids: &Solids, feet: Vec3, to: Vec2) -> Vec2 {
    let open = |at: Vec2| void_under(solids, feet, at);
    if !open(to) {
        return to;
    }
    [Vec2::new(to.x, feet.z), Vec2::new(feet.x, to.y)]
        .into_iter()
        .find(|along| !open(*along))
        .unwrap_or(feet.xz())
}

/// `speed` toward `wanted`, gaining at [`SPEED_UP`] and losing at [`SLOW_DOWN`].
fn eased(speed: f32, wanted: f32, dt: f32) -> f32 {
    match wanted > speed {
        true => (speed + SPEED_UP * dt).min(wanted),
        false => (speed - SLOW_DOWN * dt).max(wanted),
    }
}

/// `yaw` round toward `wanted` the short way, closing [`TURN`] of the gap a
/// second.
fn turned(yaw: f32, wanted: f32, dt: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let gap = (wanted - yaw + PI).rem_euclid(TAU) - PI;
    yaw + gap * (1.0 - (-TURN * dt).exp())
}

/// Whether the world's low ground lies under a sea.
fn wet() -> bool {
    crate::world::planet::now().land.sea
}

/// Along the way a figure faces, at its speed, slid along the props in its
/// way, and onto the ground or the prop's top under it: returns how far it
/// went. With `sea` (the shore and the sea's clock) a figure may go into deep
/// water and swim; without, it stops at wading depth. One that `climbs`, held
/// by a prop it could get up onto, climbs onto it.
fn advance(
    transform: &mut Transform,
    figure: &mut Figure,
    body: Option<&Body>,
    dt: f32,
    sea: Option<(&Shore, f32)>,
    solids: &Solids,
    climbs: bool,
) -> f32 {
    figure.reel(dt);
    if let Some(mut climb) = figure.climb {
        climb.since += dt;
        let at = climb.at();
        let went = transform.translation.xz().distance(at.xz());
        transform.translation = at;
        figure.climb = (!climb.done()).then_some(climb);
        if climb.done() {
            figure.on = Some(climb.to.y).filter(|top| *top > height(at.x, at.z) + 0.01);
        }
        return went;
    }
    // Knocked back it is carried the blow's way whatever it was about, and
    // stunned it stands where it is.
    let (going, pace) = match (figure.carried(), figure.stunned) {
        (Some((way, pace)), _) => (figure.yaw + way, pace),
        (None, Some(_)) => (figure.yaw, 0.0),
        (None, None) => (figure.yaw + figure.bearing, figure.speed),
    };
    let facing = Vec2::new(-going.sin(), -going.cos());
    // Water to the knee halves a stride; a swimmer's pace is its own.
    let wading = match figure.swimming || !wet() {
        true => 0.0,
        false => ((SEA - transform.translation.y) / (SEA - WADE)).clamp(0.0, 1.0),
    };
    let feet = transform.translation;
    let wish = facing * pace * (1.0 - 0.5 * wading);
    let to = solids.slide(feet, wish, dt, body);
    let to = solids.keep(feet.xz(), to);
    let to = decked(solids, feet, to);
    // Gone off the decks over the void, the station draws one back to where
    // they last stood on it, rather than letting them fall to the planet.
    if figure.aloft.is_some()
        && let Some(deck) = figure.deck
        && void_under(solids, feet, to)
    {
        let (at, back) = drawn_back(feet, deck, dt);
        transform.translation = at;
        figure.rising = 0.0;
        if back {
            figure.aloft = None;
            figure.landed = Some(0.0);
            figure.on = Some(deck.y);
        }
        return at.xz().distance(feet.xz());
    }
    let went = to.distance(feet.xz());
    // Held by what is ahead: little way made toward where it faces. Slid
    // along a face it met slantwise it still went its distance, sideways,
    // and pushed against a block a second and more before it climbed.
    let ahead_by = (to - feet.xz()).dot(facing);
    let held = wish.length() * dt > 1e-4 && ahead_by < 0.5 * wish.length() * dt;
    // Only what it faces: backed or sidestepped against a ledge, weapon
    // up, it went up it with its back to it.
    let faced = figure.bearing.abs() < std::f32::consts::FRAC_PI_4 && !figure.helpless();
    if climbs && held && faced && !figure.swimming {
        let ahead = feet.xz() + facing * (RADIUS + AHEAD);
        // Off the ground, a ledge within its reach is caught and pulled up
        // onto; on it, what it can climb is climbed.
        let reach = match figure.aloft {
            Some(_) => solids
                .top(ahead, feet.y + LEDGE + 0.1)
                .filter(|top| top - feet.y > STEP)
                .map(|top| (top, Reach::Ledge)),
            None => solids
                .top(ahead, feet.y + CLIMB + 0.1)
                .and_then(|top| Some((top, Reach::for_rise(top - feet.y)?))),
        };
        // Only onto what it can stand on once up, with room over its head on
        // the way.
        let reach = reach.filter(|(top, _)| {
            solids.headroom(feet, *top) && solids.stands(Vec3::new(ahead.x, *top, ahead.y))
        });
        if let Some((top, reach)) = reach {
            figure.aloft = None;
            figure.rising = 0.0;
            figure.climb = Some(Climb {
                from: feet,
                to: Vec3::new(ahead.x, top, ahead.y),
                reach,
                since: 0.0,
            });
            return 0.0;
        }
    }
    let ground = height(to.x, to.y);
    // Looked for from what it stands on, not its eased feet, and a slope's
    // rise higher: from inside a ramp only the ground under it is found.
    let stood = match figure.aloft {
        None => figure.on.map_or(feet.y, |on| on.max(feet.y)),
        Some(_) => feet.y,
    };
    let top = solids.top(to, stood + STEP + 0.05 + went * SLOPE);
    let floor = top.map_or(ground, |top| top.max(ground));
    figure.on = top.filter(|top| *top > ground + 0.01);
    let y = match sea {
        // Standing where the ground is high enough, held up by the water
        // where it is not.
        Some((shore, t)) => floor.max(waves::surface(shore, to, t).0 - SUBMERGED),
        None if floor < WADE && wet() => return 0.0,
        None => floor,
    };
    figure.landed = figure
        .landed
        .map(|since| since + dt)
        .filter(|since| *since < figure.landing.seconds());
    let y = match figure.aloft {
        Some(since) => {
            let fell = -figure.rising;
            let (at, rising, down) = flown(transform.translation.y, figure.rising, y, dt);
            figure.rising = rising;
            figure.aloft = (!down).then_some(since + dt);
            if down {
                figure.landed = Some(0.0);
                figure.flew = since + dt;
                // The ground takes something out of the stride it lands in.
                // `RENTEARTH_LANDING=stumble|heavy|roll` has every landing
                // that one, for a shot of it.
                static EVERY: std::sync::OnceLock<Option<Landing>> = std::sync::OnceLock::new();
                let every =
                    *EVERY.get_or_init(|| match crate::base::dev::get("RENTEARTH_LANDING")? {
                        "stumble" => Some(Landing::Stumble),
                        "heavy" => Some(Landing::Heavy),
                        "roll" => Some(Landing::Roll),
                        _ => None,
                    });
                figure.landing = every.unwrap_or(Landing::of(fell, figure.speed));
                figure.speed *= figure.landing.keeps();
            }
            at
        }
        // Off the edge of what it stood on: it falls, and lands.
        None if y < feet.y - FALL => {
            figure.aloft = Some(0.0);
            figure.rising = 0.0;
            figure.landed = None;
            feet.y
        }
        None => stepped(feet.y, y, dt, went / dt.max(1e-4)),
    };
    transform.translation = Vec3::new(to.x, y, to.y);
    if figure.aloft.is_none()
        && figure.on.is_some()
        && transform.translation.y - height(to.x, to.y) > VOID
    {
        figure.deck = Some(transform.translation);
    }
    went
}

/// Where a figure with its feet at `feet`, carried toward `to` by a
/// sequence, gets to: short of any prop in its way, on the ground and not off
/// the edge of it. With the top of the prop it stands on there.
pub(crate) fn borne(solids: &Solids, feet: Vec3, to: Vec2, dt: f32) -> (Vec3, Option<f32>) {
    let to = solids.past(feet, to);
    let to = decked(solids, feet, solids.keep(feet.xz(), to));
    let ground = height(to.x, to.y);
    let on = |at: Vec2, ground: f32| {
        (solids.top(at, feet.y + STEP + 0.05)).filter(|top| *top > ground + 0.01)
    };
    let top = on(to, ground);
    let floor = top.unwrap_or(ground);
    if !may_stand(feet.y, floor) {
        return (feet, on(feet.xz(), height(feet.x, feet.z)));
    }
    let pace = to.distance(feet.xz()) / dt.max(1e-4);
    (Vec3::new(to.x, stepped(feet.y, floor, dt, pace), to.y), top)
}

/// Whether one with its feet at `feet` may be carried onto a floor at
/// `floor`: out of the water, and not off an edge.
fn may_stand(feet: f32, floor: f32) -> bool {
    floor >= wading() && floor > feet - FALL
}

/// From `y` toward the floor at `floor`, going `pace` across it: up onto it
/// quickly, so a step onto a low rock is a step and not a jolt, and either way
/// no steeper than `PITCH`.
fn stepped(y: f32, floor: f32, dt: f32, pace: f32) -> f32 {
    let most = (pace * PITCH).max(SETTLE) * dt;
    match floor > y {
        true => (y + (floor - y) * (1.0 - (-STEP_UP * dt).exp())).min(y + most),
        false => floor.max(y - most),
    }
}

/// A figure that is not one of the crowd.
type NotCrowd = (With<Figure>, Without<Wander>);

type Walking<'a> = (
    Entity,
    &'a mut Transform,
    &'a mut Figure,
    &'a mut Wander,
    &'a mut Seat,
    Option<&'a Body>,
    Option<&'a talk::Says>,
);

#[allow(clippy::too_many_arguments)]
fn wander(
    time: Res<Time>,
    mut crowd: Query<Walking>,
    others: Query<(Entity, &Transform), NotCrowd>,
    mut benches: ResMut<Benches>,
    spots: Res<citizens::Spots>,
    nav: Res<nav::Nav>,
    spot: Res<LandingSpot>,
    solids: Solids,
) {
    let dt = time.delta_secs();
    let places: Vec<(Entity, Vec2)> = crowd
        .iter()
        .map(|(entity, at, ..)| (entity, at.translation.xz()))
        .chain(
            others
                .iter()
                .map(|(entity, at)| (entity, at.translation.xz())),
        )
        .collect();
    for (entity, mut transform, mut figure, mut wander, mut seat, body, says) in &mut crowd {
        let away = spot.clearing.as_ref().and_then(|clearing| {
            let city = wander.city;
            scatter(transform.translation.xz(), wander.seed, clearing, |at| {
                stands(city, at, &nav, &spots)
            })
        });
        if away.is_some() && seat.sat > 0.0 {
            seat.sat = seat.sat.min(1e-4);
        }
        // On a bench, or getting up off one: it is where the bench has it,
        // not where its feet would take it.
        if let Some(bench) = seat.bench.map(|n| benches.0[n])
            && (seat.sat > 0.0 || seat.rising > 0.0)
        {
            figure.speed = 0.0;
            figure.yaw = turned(figure.yaw, bench.yaw, dt);
            let place = match seat.sat > 0.0 {
                true => bench.at.xz() - bench.ahead() * SAT_BACK,
                false => bench.at.xz() + bench.ahead() * BEFORE_IT,
            };
            let at = transform
                .translation
                .xz()
                .lerp(place, 1.0 - (-3.0 * dt).exp());
            transform.translation = Vec3::new(at.x, bench.at.y, at.y);
            if seat.sat > 0.0 {
                seat.sat -= dt;
                figure.seated = seat.sat > 0.0;
                if !figure.seated {
                    seat.rising = GETS_UP;
                }
            } else {
                seat.rising -= dt;
                if seat.rising <= 0.0 {
                    onward(&mut wander, &mut seat, &mut benches, &spots);
                }
            }
            continue;
        }
        // Stopped by the player: still, and facing them while it talks.
        if let Some(says) = says {
            let to = says.toward - transform.translation.xz();
            if to.length() > 1e-3 {
                figure.yaw = turned(figure.yaw, yaw_of(to), dt);
            }
            wander.yaw = figure.yaw;
            figure.speed = eased(figure.speed, 0.0, dt);
            advance(&mut transform, &mut figure, body, dt, None, &solids, false);
            continue;
        }
        let here = transform.translation.xz();
        if let Some(to) = away {
            flee(&mut wander, &mut seat, &mut benches, to);
        }
        while wander
            .way
            .first()
            .is_some_and(|next| next.distance(here) < GONE_BY)
        {
            wander.way.remove(0);
        }
        let to = wander.goal - here;
        let toward = wander.way.first().map_or(to, |next| *next - here);
        let wanted = if wander.resting > 0.0 {
            wander.resting -= dt;
            0.0
        } else if to.length() < 0.3 && seat.bench.is_some() {
            seat.sat = SITS + (wander.seed % 13) as f32;
            0.0
        } else if to.length() < 0.3 {
            wander.resting = 1.0 + (wander.seed % 5) as f32;
            elsewhere(&mut wander, &mut seat, &mut benches, &nav, &spots);
            0.0
        } else {
            // Aside from whoever is close, and round them by its right.
            let aside: Vec2 = places
                .iter()
                .filter(|(other, _)| *other != entity)
                .filter_map(|(_, at)| {
                    let off = here - *at;
                    let near = off.length();
                    (near < APART && near > 1e-3).then(|| {
                        (off + Vec2::new(-off.y, off.x) * PASSES) / near * (APART - near) / APART
                    })
                })
                .sum();
            let heading = (toward.normalize_or_zero() + aside * STEERS).normalize_or_zero();
            if heading != Vec2::ZERO {
                figure.yaw = turned(figure.yaw, yaw_of(heading), dt);
            }
            wander.yaw = figure.yaw;
            // Slowing into the goal rather than overshooting it.
            match away {
                Some(_) => RUN,
                None => (WALK * STROLL).min(to.length() * 2.0),
            }
        };
        figure.speed = eased(figure.speed, wanted, dt);
        let pushed = figure.speed;
        let went = advance(&mut transform, &mut figure, body, dt, None, &solids, false);
        // Its legs go at the pace it makes, not the pace it meant.
        let made = went / dt.max(1e-4);
        if made < figure.speed {
            figure.speed += (made - figure.speed) * (1.0 - (-FEET_FOLLOW * dt).exp());
        }
        // Held: round by the ground's way, else a step aside, else elsewhere.
        let held = pushed > 0.2 && made < 0.3 * pushed;
        wander.stuck = if held { wander.stuck + dt } else { 0.0 };
        if wander.stuck > STUCK {
            wander.stuck = 0.0;
            let round = match wander.way.is_empty() {
                true => nav
                    .route(here, wander.goal)
                    .filter(|way| way.len() > 1)
                    .or_else(|| {
                        let ahead = Vec2::new(-figure.yaw.sin(), -figure.yaw.cos());
                        [ahead.perp(), -ahead.perp()]
                            .into_iter()
                            .map(|side| here + side * ASIDE - ahead * 0.3)
                            .find(|at| solids.room(Vec3::new(at.x, transform.translation.y, at.y)))
                            .map(|at| vec![at])
                    }),
                false => None,
            };
            match round {
                Some(way) => wander.way = way,
                None => elsewhere(&mut wander, &mut seat, &mut benches, &nav, &spots),
            }
        }
    }
}

/// Out of a landing ship's `clearing` from `here`, to ground it `stands`
/// on, each its own way; None when it is not in it.
fn scatter(
    here: Vec2,
    seed: u32,
    clearing: &Clearing,
    stands: impl Fn(Vec2) -> bool,
) -> Option<Vec2> {
    let off = here - clearing.at;
    if off.length() >= clearing.reach {
        return None;
    }
    let out = off.try_normalize().unwrap_or(Vec2::from_angle(seed as f32));
    let own = ((seed % 7) as f32 - 3.0) * 0.12;
    let far = clearing.reach + CLEAR_BY + (seed % 5) as f32;
    let to = |turn: f32| clearing.at + Vec2::from_angle(own + turn).rotate(out) * far;
    [
        0.0,
        0.5,
        -0.5,
        1.0,
        -1.0,
        1.6,
        -1.6,
        2.3,
        -2.3,
        std::f32::consts::PI,
    ]
    .into_iter()
    .map(to)
    .find(|at| stands(*at))
    .or(Some(to(0.0)))
}

/// Whether one of the crowd may stand at `at`: one of the city's on its
/// streets' floor, any other on open ground.
fn stands(city: bool, at: Vec2, nav: &nav::Nav, spots: &citizens::Spots) -> bool {
    match city {
        true => spots.floor(at).is_some(),
        false => nav.open(at),
    }
}

/// Bound for `to`, out of a clearing, leaving any bench it was going to.
fn flee(wander: &mut Wander, seat: &mut Seat, benches: &mut Benches, to: Vec2) {
    if wander.goal == to {
        return;
    }
    if let Some(left) = seat.bench.take() {
        benches.0[left].taken = false;
    }
    wander.goal = to;
    wander.way.clear();
    wander.resting = 0.0;
}

/// Its next goal, one it can stand at where the ground is known.
fn elsewhere(
    wander: &mut Wander,
    seat: &mut Seat,
    benches: &mut Benches,
    nav: &nav::Nav,
    spots: &citizens::Spots,
) {
    for _ in 0..6 {
        onward(wander, seat, benches, spots);
        if wander.city || seat.bench.is_some() || nav.open(wander.goal) {
            return;
        }
    }
}

/// A wanderer's next goal: every third a bench, if one is free, which it
/// has until it goes on from it; one of the city's, a spot of its streets.
fn onward(wander: &mut Wander, seat: &mut Seat, benches: &mut Benches, spots: &citizens::Spots) {
    bound(wander, seat, benches, spots, true);
}

/// As [`onward`], but never to a bench.
fn onward_afoot(
    wander: &mut Wander,
    seat: &mut Seat,
    benches: &mut Benches,
    spots: &citizens::Spots,
) {
    bound(wander, seat, benches, spots, false);
}

fn bound(
    wander: &mut Wander,
    seat: &mut Seat,
    benches: &mut Benches,
    spots: &citizens::Spots,
    sits: bool,
) {
    wander.way.clear();
    // One of the city's goes on by its streets, or stays where it is.
    if wander.city {
        wander.seed = wander.seed.wrapping_add(CROWD);
        if let Some(to) = spots.onward(wander.goal, wander.seed) {
            wander.goal = to;
        }
        return;
    }
    if let Some(left) = seat.bench.take() {
        benches.0[left].taken = false;
    }
    wander.seed = wander.seed.wrapping_add(CROWD);
    let turn = wander.seed / CROWD + wander.seed % CROWD;
    let free = (sits && turn.is_multiple_of(3))
        .then(|| {
            let from = turn as usize;
            (0..benches.0.len())
                .map(|n| (from + n) % benches.0.len())
                .find(|n| !benches.0[*n].taken)
        })
        .flatten();
    wander.goal = match free {
        Some(n) => {
            benches.0[n].taken = true;
            seat.bench = Some(n);
            benches.0[n].at.xz() + benches.0[n].ahead() * BEFORE_IT
        }
        None => goal(wander.seed, wander.seed / CROWD),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_carried_is_not_carried_off_an_edge_or_into_the_sea() {
        assert!(may_stand(WADE + 1.0, WADE + 1.0));
        assert!(may_stand(WADE + 1.0, WADE + 1.0 - FALL * 0.5));
        assert!(!may_stand(WADE + 1.0, WADE + 1.0 - FALL * 2.0), "an edge");
        assert!(!may_stand(WADE, WADE - 0.1), "the sea");
    }

    #[test]
    fn one_emptied_of_health_comes_round_whole_and_one_floored_is_left() {
        let mut app = App::new();
        app.add_systems(Update, come_round);
        for (floored, up) in [(false, true), (true, false)] {
            let mut vitals = Vitals::adventurer();
            vitals.health.now = 5.0;
            let figure = Figure {
                fallen: Some(DOWN),
                floored,
                ..default()
            };
            let who = app.world_mut().spawn((Player, figure, vitals)).id();
            app.update();
            let world = app.world();
            assert_eq!(world.get::<Figure>(who).unwrap().fallen.is_none(), up);
            let health = world.get::<Vitals>(who).unwrap().health;
            assert_eq!(health.now == health.most, up);
            app.world_mut().despawn(who);
        }
    }

    /// Gone off a deck over the void, a figure is drawn straight back to
    /// where it last stood, no faster than the pull, and set down on it
    /// once near.
    #[test]
    fn one_gone_off_a_deck_is_drawn_back_to_it() {
        let deck = Vec3::new(0.0, 100.0, 0.0);
        let mut at = Vec3::new(4.0, 96.0, 3.0);
        let dt = 1.0 / 60.0;
        let mut frames = 0;
        loop {
            let (next, back) = drawn_back(at, deck, dt);
            assert!(next.distance(at) <= (DRAWN_BACK * dt).max(SET_BACK) + 1e-4);
            at = next;
            frames += 1;
            if back {
                break;
            }
            assert!(frames < 600, "never back: {at}");
        }
        assert_eq!(at, deck);
    }

    #[test]
    fn one_called_over_is_not_sent_on_to_a_bench() {
        let spots = citizens::Spots::default();
        let sent = |seed: u32, afoot: bool| {
            let mut wander = Wander {
                seed,
                goal: Vec2::ZERO,
                yaw: 0.0,
                way: Vec::new(),
                resting: 0.0,
                stuck: 0.0,
                city: false,
            };
            let mut seat = Seat::default();
            let mut benches = Benches(vec![Bench {
                at: Vec3::ZERO,
                yaw: 0.0,
                taken: false,
            }]);
            match afoot {
                true => onward_afoot(&mut wander, &mut seat, &mut benches, &spots),
                false => onward(&mut wander, &mut seat, &mut benches, &spots),
            }
            seat.bench.is_some() || benches.0[0].taken
        };
        assert!((0..9).any(|seed| sent(seed, false)));
        assert!((0..9).all(|seed| !sent(seed, true)));
    }

    #[test]
    fn the_ally_keeps_to_the_right_and_behind() {
        // Facing forward (-z): right is +x, behind is +z.
        let at = beside(Vec2::ZERO, 0.0);
        assert!((at - BESIDE).length() < 1e-5, "{at}");
        // Turned half round, so is her place.
        let at = beside(Vec2::ZERO, std::f32::consts::PI);
        assert!((at + BESIDE).length() < 1e-5, "{at}");
    }

    #[test]
    fn the_ally_stands_when_there_and_hurries_when_behind() {
        assert_eq!(keeping_up(0.2, WALK), 0.0);
        assert!(keeping_up(2.0, WALK) <= RUN);
        assert!(keeping_up(2.0, WALK) > WALK);
        assert_eq!(keeping_up(30.0, WALK), SPRINT);
    }

    /// Those under a landing ship run out past its clearing, each its own
    /// way, round ground they cannot stand on; those outside it stay.
    #[test]
    fn the_crowd_scatters_out_of_a_landing_clearing() {
        let clearing = Clearing {
            at: Vec2::ZERO,
            reach: 20.0,
        };
        assert_eq!(scatter(Vec2::new(25.0, 0.0), 1, &clearing, |_| true), None);
        for seed in 0..12 {
            for here in [Vec2::new(5.0, 1.0), Vec2::new(-3.0, -8.0), Vec2::ZERO] {
                let to = scatter(here, seed, &clearing, |_| true).unwrap();
                assert!(to.length() > clearing.reach + CLEAR_BY - 0.01, "{to}");
                if here != Vec2::ZERO {
                    assert!(to.dot(here) > 0.0, "{here} ran to {to}");
                }
            }
        }
        let west = scatter(Vec2::new(5.0, 0.0), 3, &clearing, |at| at.x < 0.0).unwrap();
        assert!(west.x < 0.0, "{west}");
    }

    #[test]
    fn speed_eases_both_ways() {
        assert_eq!(eased(0.0, WALK, 0.1), SPEED_UP * 0.1);
        assert_eq!(eased(WALK, WALK, 0.1), WALK);
        assert_eq!(
            eased(WALK, 0.0, 1.0),
            0.0,
            "braking never overshoots into reverse"
        );
    }

    /// A jump flown at sixty frames a second over level ground at nought:
    /// its highest, and the seconds it was up.
    fn jumped() -> (f32, f32) {
        let (mut y, mut rising, mut highest, mut up) = (0.0, JUMP, 0.0_f32, 0.0);
        loop {
            let (at, now, down) = flown(y, rising, 0.0, 1.0 / 60.0);
            (y, rising) = (at, now);
            highest = highest.max(y);
            up += 1.0 / 60.0;
            if down {
                assert_eq!(y, 0.0, "landed off the ground");
                return (highest, up);
            }
            assert!(up < 5.0, "never came down");
        }
    }

    #[test]
    fn a_jump_goes_as_high_as_its_speed_carries_it_and_comes_down() {
        let (highest, up) = jumped();
        let apex = JUMP * JUMP / (2.0 * GRAVITY);
        // Flown in frames it falls short of that by up to a frame's rise.
        assert!(
            (highest - apex).abs() < JUMP / 60.0,
            "{highest} high, not {apex}"
        );
        let airtime = 2.0 * JUMP / GRAVITY;
        assert!((up - airtime).abs() < 0.05, "{up} s up, not {airtime}");
    }

    #[test]
    fn a_jump_does_not_land_on_its_way_up() {
        let (_, _, down) = flown(-0.01, JUMP, 0.0, 1.0 / 60.0);
        assert!(!down, "a takeoff from just under the ground landed at once");
    }

    #[test]
    fn a_jump_up_a_rise_lands_on_the_rise() {
        let (y, rising, down) = flown(0.1, -1.0, 0.3, 1.0 / 60.0);
        assert!(down);
        assert_eq!((y, rising), (0.3, 0.0));
    }

    #[test]
    fn only_a_figure_standing_jumps() {
        assert!(may_jump(&Figure::default()));
        let aloft = Figure {
            aloft: Some(0.2),
            ..default()
        };
        assert!(!may_jump(&aloft), "jumped again in the air");
        let swimming = Figure {
            swimming: true,
            ..default()
        };
        assert!(!may_jump(&swimming), "jumped out of the sea");
    }

    #[test]
    fn a_step_is_quick_either_way() {
        let up = stepped(0.0, 0.3, 1.0 / 60.0, 0.0);
        assert!(up > 0.0 && up < 0.3, "{up}");
        let (mut up, mut down) = (0.0, 1.0);
        for _ in 0..30 {
            up = stepped(up, 0.3, 1.0 / 60.0, 0.0);
            down = stepped(down, 0.8, 1.0 / 60.0, 0.0);
        }
        assert!((up - 0.3).abs() < 0.01, "half a second on, still {up}");
        assert_eq!(down, 0.8);
    }

    /// Run down the starship's stairs (0.218 m risers on 0.395 m treads),
    /// the feet go down as a slope, never more than a riser behind, and
    /// never as far behind as a figure falls.
    #[test]
    fn stairs_are_run_down_as_a_slope() {
        let (riser, tread, pace, dt) = (0.218, 0.395, 5.6, 1.0 / 60.0);
        let (mut y, mut along) = (0.0f32, 0.0f32);
        let mut most_drop = 0.0f32;
        let mut behind = 0.0f32;
        for _ in 0..120 {
            along += pace * dt;
            let floor = -riser * (along / tread).floor().min(14.0);
            let was = y;
            y = stepped(y, floor, dt, pace);
            most_drop = most_drop.max(was - y);
            behind = behind.max(y - floor);
        }
        assert!(most_drop < riser * 0.5, "dropped {most_drop} in a frame");
        assert!(behind < FALL, "{behind} above the step");
        assert!((y + riser * 14.0).abs() < 1e-3, "ended at {y}");
    }

    #[test]
    fn a_turn_goes_the_short_way() {
        use std::f32::consts::PI;
        let from = PI - 0.1;
        let to = -PI + 0.1;
        let step = turned(from, to, 0.05);
        assert!(
            step > from,
            "crossing the seam forwards, not unwinding through nought"
        );
    }

    /// Run up a ramp through long frames, a figure stays on it.
    #[test]
    fn a_figure_running_up_a_ramp_in_long_frames_stays_on_it() {
        use avian3d::prelude::*;
        use bevy::ecs::system::RunSystemOnce;
        let ground = height(0.0, 0.0);
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            bevy::asset::AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::default(),
        ))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f32(1.0 / 60.0),
        ));
        app.finish();
        app.cleanup();
        // Twenty-five degrees up toward -z, its middle three metres up.
        app.world_mut().spawn((
            Transform::from_xyz(0.0, ground + 3.0, 0.0)
                .with_rotation(Quat::from_rotation_x(25f32.to_radians())),
            crate::places::solid::prop(Collider::cuboid(3.0, 0.3, 12.0)),
        ));
        for _ in 0..5 {
            app.update();
        }
        for dt in [1.0 / 60.0, 0.1, 0.15] {
            let lowest = app
                .world_mut()
                .run_system_once(move |solids: Solids| {
                    let start = solids.top(Vec2::new(0.0, 3.0), ground + 10.0).unwrap();
                    let mut transform = Transform::from_xyz(0.0, start, 3.0);
                    let mut figure = Figure {
                        speed: SPRINT,
                        yaw: 0.0,
                        on: Some(start),
                        ..default()
                    };
                    let mut lowest = f32::MAX;
                    while transform.translation.z > -3.0 {
                        advance(&mut transform, &mut figure, None, dt, None, &solids, false);
                        let at = transform.translation;
                        let surface = solids.top(at.xz(), ground + 10.0).unwrap();
                        lowest = lowest.min(at.y - surface);
                    }
                    lowest
                })
                .unwrap();
            assert!(
                lowest > -0.5,
                "at {dt} s a frame it sank {lowest} m under the ramp"
            );
        }
    }
}
