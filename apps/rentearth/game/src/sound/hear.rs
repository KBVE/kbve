//! Where the ear is and what is about it, and the beds set by that: the
//! wind, the sea, the rain, the city, and whatever flies.

use bevy::prelude::*;

use super::bank::{Bed, Sound};
use super::mix::{Desk, Heard};
use super::pitched;
use crate::actors::camera::Eye;
use crate::actors::figure::Figure;
use crate::actors::people::Player;
use crate::actors::vitals::Vitals;
use crate::combat::hostile::Hostile;
use crate::craft::drone::Drone;
use crate::craft::jets::Thrust;
use crate::craft::ship::{Aboard, Ship};
use crate::items::cooking::Cooking;
use crate::world::clouds::Held;
use crate::world::planet::Globe;
use crate::world::sky::{Day, Roofed};
use crate::world::space::{Space, air_at};
use crate::world::terrain::{SEA, height};
use crate::world::weathering::falling::Falling;
use crate::world::weathering::lightning::{SLOT, STORMS, strike_in};
use crate::world::wind::Wind;

const CLEAR: f32 = 17_000.0;
/// Of the way from the eye to the player, where they are heard from: at the
/// eye, ten metres back, their own feet were faint.
const TOWARD: f32 = 0.7;
/// Metres from the player past which the eye hears for itself.
const APART: f32 = 45.0;
/// Metres a second sound goes.
const PACE: f32 = 340.0;
/// Of how thick the air is, under which it carries sound worse.
const THIN: f32 = 0.2;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Listens;

pub struct HearPlugin;

impl Plugin for HearPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ear>().add_systems(
            PostUpdate,
            (listen, (air, water, city, craft, rotors, pans))
                .chain()
                .in_set(Listens)
                .after(bevy::transform::TransformSystems::Propagate),
        );
    }
}

/// What is heard from, and what about it changes how.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Ear {
    pub at: Vec3,
    pub right: Vec3,
    pub ahead: Vec3,
    /// How thick the air is, of the ground's.
    pub air: f32,
    /// How roofed over it is, and how much of a city is about it.
    pub roofed: f32,
    pub streets: f32,
    pub drowned: bool,
    /// Metres a second it is carried through the air.
    pub rush: f32,
    /// The ship it flies.
    pub aboard: Option<Entity>,
}

impl Default for Ear {
    fn default() -> Self {
        Self {
            at: Vec3::ZERO,
            right: Vec3::X,
            ahead: Vec3::NEG_Z,
            air: 1.0,
            roofed: 0.0,
            streets: 0.0,
            drowned: false,
            rush: 0.0,
            aboard: None,
        }
    }
}

/// How a place is heard from the ear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub loud: f32,
    pub side: f32,
    pub tone: f32,
    /// Seconds it takes to get here.
    pub after: f32,
}

impl Ear {
    /// How much of a sound the air carries, nought to one.
    pub fn carried(&self) -> f32 {
        let x = (self.air / THIN).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }

    /// A sound at `at`, heard whole `near` metres off and gone by `far`.
    pub fn place(&self, at: Vec3, near: f32, far: f32) -> Option<Placed> {
        let to = at - self.at;
        let off = to.length();
        if off >= far || !off.is_finite() {
            return None;
        }
        let way = to / off.max(1e-3);
        let left = 1.0 - (off / far).powi(2);
        let loud = near / near.max(off) * left * left;
        let behind = (-way.dot(self.ahead)).max(0.0);
        // Close by it is all round; far off it keeps to its side, and the
        // air has taken the top off it.
        let side = way.dot(self.right) * 0.85 * off / (off + 2.0);
        let tone =
            CLEAR / (1.0 + (off / 180.0).powf(1.2)) * (1.0 - 0.4 * behind * off / (off + 2.0));
        Some(Placed {
            loud,
            side,
            tone: tone.max(300.0),
            after: (off / PACE).min(2.5),
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn listen(
    eye: Query<&GlobalTransform, With<Eye>>,
    player: Query<(&GlobalTransform, &Figure, Option<&Aboard>), With<Player>>,
    ships: Query<&Ship>,
    space: Option<Res<Space>>,
    globe: Option<Res<Globe>>,
    roofed: Option<Res<Roofed>>,
    mut ear: ResMut<Ear>,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    let mut at = eye.translation();
    let (mut rush, mut aboard, mut up) = (0.0, None, at.y - SEA);
    if let Ok((body, figure, flies)) = player.single() {
        aboard = flies.map(Aboard::ship);
        match aboard.and_then(|ship| ships.get(ship).ok()) {
            Some(ship) => {
                rush = ship.speed();
                if space.as_ref().is_some_and(|space| space.at.is_some()) {
                    up = ship.clearance();
                }
            }
            None => {
                let head = body.translation() + Vec3::Y * 1.6;
                if head.distance(at) < APART {
                    at = at.lerp(head, TOWARD);
                    let falling = figure.aloft.map_or(0.0, |_| figure.rising.abs());
                    rush = (figure.speed * 0.6).hypot(falling);
                }
            }
        }
    }
    let wet = globe.as_ref().is_none_or(|globe| globe.land.sea);
    *ear = Ear {
        at,
        right: *eye.right(),
        ahead: *eye.forward(),
        air: air_at(f64::from(up.max(0.0))),
        roofed: roofed.map_or(0.0, |roofed| roofed.0.clamp(0.0, 1.0)),
        streets: ear.streets,
        drowned: wet && eye.translation().y < SEA - 0.4,
        rush,
        aboard,
    };
}

fn step(from: f32, to: f32, x: f32) -> f32 {
    let x = ((x - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// How loud the wind's three beds are: how hard it blows here, of a breeze
/// at the ground, how exposed the ear is, and how fast it goes through it.
pub(super) fn winds(breeze: f32, exposed: f32, rush: f32, carried: f32) -> [f32; 3] {
    let blows = (0.32 * breeze).clamp(0.0, 0.8);
    let goes = rushing(rush);
    [
        0.085 * blows + 0.75 * goes,
        0.07 * blows + 0.95 * goes,
        0.04 * exposed * (blows - 0.12).max(0.0) + 0.5 * goes * goes,
    ]
    .map(|loud| loud * carried)
}

fn rushing(rush: f32) -> f32 {
    step(0.0, 140.0, rush).powf(0.7)
}

/// What the weather is about the ear, as `Weather` takes it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Felt {
    /// How hard it blows here, of a breeze at the ground, the storm in it.
    pub breeze: f32,
    pub rain: f32,
    pub storm: f32,
    pub exposed: f32,
    pub rush: f32,
    pub carried: f32,
    pub roofed: f32,
    pub aboard: bool,
}

/// The wind and rain beds, eased: the wind's strength over seconds, so a
/// gust swells rather than jumps, and held near how it has blown of late;
/// rain as slowly as the sky; a roof or a hull closing over the ear as fast
/// as a door.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Weather {
    breeze: Option<[f32; 2]>,
    wet: [f32; 2],
    inside: f32,
}

/// Seconds the wind's strength, rain and storm, and being shut in take to
/// follow; how shut in a hull is.
const BLOWS: f32 = 2.5;
/// Seconds the wind is averaged over, and the most a gust is over that.
const LATELY: f32 = 20.0;
const GUSTS: f32 = 1.41;
const COMES: f32 = 4.0;
const SHUTS: f32 = 0.6;
const HULL: f32 = 0.75;

impl Weather {
    pub(super) fn heard(&mut self, dt: f32, felt: Felt) -> [(Bed, Heard); 5] {
        let by = |secs: f32| 1.0 - (-dt / secs).exp();
        let [breeze, lately] = self.breeze.get_or_insert([felt.breeze; 2]);
        *breeze += (felt.breeze - *breeze) * by(BLOWS);
        *lately += (felt.breeze - *lately) * by(LATELY);
        let (breeze, gust) = (*breeze, breeze.min(GUSTS * *lately));
        for (eased, wanted) in self.wet.iter_mut().zip([felt.rain, felt.storm]) {
            *eased += (wanted - *eased) * by(COMES);
        }
        let shut = felt.roofed.max(if felt.aboard { HULL } else { 0.0 });
        self.inside += (shut - self.inside) * by(SHUTS);
        let inside = self.inside;

        let goes = rushing(felt.rush);
        let loud = winds(
            gust * (1.0 - 0.8 * inside),
            felt.exposed,
            felt.rush,
            felt.carried,
        );
        let wind = Heard {
            rate: 0.92
                + 0.12 * (breeze - 1.0).clamp(-0.5, 1.5)
                + 0.35 * step(0.0, 400.0, felt.rush),
            tone: pitched(600.0, CLEAR, 1.0 - inside * (1.0 - goes)),
            ..default()
        };

        let falls = self.wet[0] * felt.carried;
        let rain = Heard {
            tone: pitched(700.0, CLEAR, 1.0 - inside),
            ..default()
        };
        let under = 1.0 - 0.7 * inside;
        [
            (
                Bed::WindLow,
                Heard {
                    loud: loud[0],
                    ..wind
                },
            ),
            (
                Bed::WindBody,
                Heard {
                    loud: loud[1],
                    ..wind
                },
            ),
            (
                Bed::WindHigh,
                Heard {
                    loud: loud[2],
                    ..wind
                },
            ),
            (
                Bed::Rain,
                Heard {
                    loud: 0.115 * step(0.0, 0.6, falls) * under,
                    ..rain
                },
            ),
            (
                Bed::Downpour,
                Heard {
                    loud: 0.22 * step(0.35, 1.0, falls) * under,
                    ..rain
                },
            ),
        ]
    }

    pub(super) fn storm(&self) -> f32 {
        self.wet[1]
    }
}

/// The wind, the rain and the thunder.
#[allow(clippy::too_many_arguments)]
fn air(
    time: Res<Time>,
    ear: Res<Ear>,
    desk: Res<Desk>,
    wind: Option<Res<Wind>>,
    held: Option<Res<Held>>,
    space: Option<Res<Space>>,
    falling: Option<Res<Falling>>,
    mut weather: Local<Weather>,
    mut heard: Local<Option<u32>>,
) {
    let t = time.elapsed_secs();
    let up = (ear.at.y - SEA).max(0.0);
    let out = space.is_some_and(|space| space.at.is_some());
    let sky = held.map(|held| held.weather(t)).filter(|_| !out);
    let breeze = wind.map_or(0.0, |wind| {
        let aloft = (up / 4_000.0).clamp(0.0, 1.0) * 0.3;
        wind.at(ear.at.xz(), aloft, time.elapsed_secs_wrapped())
            .length()
            / wind.ground.max(0.1)
    });
    let stormy = sky.map_or(0.0, |w| w.dark * w.cover * 0.5 + w.dust * 0.3);
    let (rain, storm) = match out {
        true => (0.0, 0.0),
        false => falling.map_or((0.0, 0.0), |f| (f.rain, f.storm)),
    };
    let felt = Felt {
        breeze: breeze + stormy,
        rain,
        storm,
        exposed: (0.3 + up / 1_500.0).min(1.0),
        rush: ear.rush,
        carried: ear.carried(),
        roofed: ear.roofed,
        aboard: ear.aboard.is_some(),
    };
    for (bed, heard) in weather.heard(time.delta_secs(), felt) {
        desk.bed(bed, heard);
    }

    let n = (t / SLOT).max(0.0) as u32;
    let struck = strike_in(n);
    let storm = weather.storm();
    if storm <= STORMS || struck.at > t || *heard == Some(n) {
        return;
    }
    *heard = Some(n);
    let mut cue = thunder(struck.near, struck.toward, &ear);
    cue.after = (cue.after - (t - struck.at)).max(0.0);
    cue.loud *= step(STORMS, 0.6, storm);
    desk.cue(cue);
}

/// Metres off the nearest stroke falls, and the farthest; of the nearest,
/// the share close enough to crack.
const STRUCK: (f32, f32) = (250.0, 9_000.0);
const CRACKS: f32 = 0.08;

/// Thunder after a stroke `near` (nought to one), `toward` it: a crack if it
/// is one of the few close by, a roll muffled by the way it came otherwise,
/// heard as late as sound takes to come that far.
pub(super) fn thunder(near: f32, toward: Vec3, ear: &Ear) -> super::mix::Cue {
    let close = near > 1.0 - CRACKS;
    let off = match close {
        true => STRUCK.0,
        false => STRUCK.0 * 4.0 + (STRUCK.1 - STRUCK.0 * 4.0) * (1.0 - near / (1.0 - CRACKS)),
    };
    let side = toward.dot(ear.right).clamp(-1.0, 1.0) * 0.7;
    let roofed = pitched(400.0, CLEAR, 1.0 - ear.roofed);
    let (sound, loud, tone) = match close {
        true => (Sound::Crack, 1.0, CLEAR),
        false => (
            Sound::Thunder,
            (STRUCK.0 * 4.0 / off).powf(0.6),
            CLEAR / (1.0 + (off / 500.0).powf(1.3)),
        ),
    };
    super::mix::Cue {
        sound,
        nth: (near * 977.0) as usize,
        loud: loud * ear.carried() * (1.0 - 0.45 * ear.roofed),
        rate: 0.9 + 0.15 * near,
        side,
        tone: tone.min(roofed).max(150.0),
        after: off / PACE,
    }
}

/// Looking for the shore, a place a frame round the ear: whether the ear is
/// over water, and metres to where that stops being so.
#[derive(Default)]
struct Shores {
    from: Vec3,
    over: bool,
    nth: usize,
    found: f32,
    off: f32,
    afloat: f32,
    came: bool,
}

const RINGS: [f32; 5] = [7.0, 18.0, 40.0, 85.0, 170.0];
const ROUND: usize = 12;
/// Metres up by which the sea is not heard.
const SEA_HEARD: f32 = 700.0;

/// How loud the surf and the open water are, `off` metres from the shore,
/// `up` over the sea, `afloat` as far as the ear is over water.
fn seas(off: f32, up: f32, afloat: f32) -> [f32; 2] {
    let left = 1.0 - step(0.0, SEA_HEARD, up);
    let surf = 1.0 / (1.0 + (off.hypot(up) / 38.0).powf(1.6));
    let open = (0.16 + 0.34 * afloat) / (1.0 + (off * (1.0 - afloat)).hypot(up) / 60.0);
    [0.9 * surf * left, open * left]
}

fn water(
    time: Res<Time>,
    ear: Res<Ear>,
    desk: Res<Desk>,
    globe: Option<Res<Globe>>,
    space: Option<Res<Space>>,
    mut shores: Local<Shores>,
) {
    let up = (ear.at.y - SEA).max(0.0);
    let dry = globe.is_some_and(|globe| !globe.land.sea);
    let out = space.is_some_and(|space| space.at.is_some());
    if dry || out || up > SEA_HEARD {
        shores.came = false;
        for bed in [Bed::Surf, Bed::OpenSea] {
            desk.bed(bed, Heard::default());
        }
        return;
    }
    // Twice a frame, so a round of it is half a second.
    for _ in 0..2 {
        if shores.nth == 0 || shores.from.xz().distance(ear.at.xz()) > 60.0 {
            shores.from = ear.at;
            shores.over = height(ear.at.x, ear.at.z) < SEA;
            shores.found = f32::INFINITY;
            shores.nth = 0;
        }
        let (ring, turn) = (RINGS[shores.nth / ROUND], shores.nth % ROUND);
        if ring < shores.found {
            let turned = (turn as f32 + 0.5 * (shores.nth / ROUND) as f32) / ROUND as f32;
            let p = shores.from.xz() + Vec2::from_angle(turned * std::f32::consts::TAU) * ring;
            if (height(p.x, p.y) < SEA) != shores.over {
                shores.found = ring;
            }
        }
        shores.nth = (shores.nth + 1) % (RINGS.len() * ROUND);
        if shores.nth == 0 {
            let off = shores.found.min(1_000.0);
            let afloat = if shores.over { 1.0 } else { 0.0 };
            if !std::mem::replace(&mut shores.came, true) {
                (shores.off, shores.afloat) = (off, afloat);
            }
        }
    }
    let by = 1.0 - (-time.delta_secs() / 1.5).exp();
    let (off, afloat) = (
        shores.found.min(1_000.0),
        if shores.over { 1.0 } else { 0.0 },
    );
    if shores.came && (shores.found.is_finite() || shores.nth == 0) {
        shores.off += (off - shores.off) * by;
        shores.afloat += (afloat - shores.afloat) * by;
    }
    let heard = match shores.came {
        true => seas(shores.off, up, shores.afloat),
        false => [0.0; 2],
    };
    for (bed, loud) in [Bed::Surf, Bed::OpenSea].into_iter().zip(heard) {
        desk.bed(
            bed,
            Heard {
                loud: loud * ear.carried(),
                tone: pitched(2_400.0, CLEAR, 1.0 - ear.roofed) / (1.0 + shores.off / 160.0),
                ..default()
            },
        );
    }
}

/// The city's built-up part, in its own frame (`docs/mapdb/cirrus-*`), and
/// metres off it that it is still heard.
const BUILT: (Vec3, Vec3) = (
    Vec3::new(-213.0, -40.0, -876.0),
    Vec3::new(667.0, 300.0, 218.0),
);
const CITY_HEARD: f32 = 1_800.0;
/// How loud the city is from its streets: a murmur, never a roar.
const CITY: f32 = 0.12;

/// How much of the city's sound reaches `off` metres from it.
fn streets(off: f32) -> f32 {
    (1.0 - step(0.0, CITY_HEARD, off)) / (1.0 + off / 140.0)
}

fn city(
    time: Res<Time>,
    desk: Res<Desk>,
    globe: Option<Res<Globe>>,
    space: Option<Res<Space>>,
    day: Option<Res<Day>>,
    mut ear: ResMut<Ear>,
    mut stood: Local<(Option<Globe>, Transform)>,
) {
    if crate::base::dev::get("RENTEARTH_CITY") == Some("0") {
        return;
    }
    let home = globe.as_deref().is_none_or(|globe| globe.body == 0);
    let out = space.is_some_and(|space| space.at.is_some());
    let wanted = match home && !out {
        true => {
            let now = globe.as_deref().copied();
            if stood.0 != now || now.is_none() {
                *stood = (now, crate::places::scene::city_frame());
            }
            let at = stood.1.compute_affine().inverse().transform_point3(ear.at);
            streets(at.distance(at.clamp(BUILT.0, BUILT.1)))
        }
        false => 0.0,
    };
    let by = 1.0 - (-time.delta_secs() / 1.2).exp();
    ear.streets += (wanted - ear.streets) * by;
    // Fewer are about by night.
    let busy = 0.6 + 0.4 * day.map_or(1.0, |day| day.light());
    desk.bed(
        Bed::City,
        Heard {
            loud: CITY * ear.streets * busy * ear.carried(),
            tone: pitched(1_500.0, CLEAR, (1.0 - ear.roofed) * ear.streets.sqrt()),
            ..default()
        },
    );
}

/// How hard a craft's engines burn, nought cold to one at full boost.
fn burning(thrust: &Thrust) -> f32 {
    if !thrust.running {
        return 0.0;
    }
    let push = thrust.push.length().min(1.0);
    let boost = (thrust.boost - 1.0).clamp(0.0, 1.4) / 1.4;
    let turn = thrust.turn.length().min(1.0);
    (0.14 + 0.52 * push + 0.26 * boost + 0.08 * turn + 0.1 * thrust.hover).min(1.0)
}

/// Seconds an engine's sound takes to spool to what is asked.
const SPOOLS: f32 = 0.4;

#[derive(Default)]
struct Engine {
    load: f32,
    hover: f32,
    heat: f32,
    placed: Option<Placed>,
    heavy: f32,
}

type Craft<'a> = (Entity, &'a GlobalTransform, &'a Thrust, Option<&'a Ship>);

/// The engines of whatever craft is heard most, the one flown before any
/// other, and the air it burns through coming in from space. Out of the air
/// nothing carries them.
fn craft(
    time: Res<Time>,
    ear: Res<Ear>,
    desk: Res<Desk>,
    craft: Query<Craft>,
    mut engine: Local<Engine>,
) {
    let mut most: Option<(f32, Placed, &Thrust, Option<&Ship>)> = None;
    for (entity, at, thrust, ship) in &craft {
        let own = ear.aboard == Some(entity);
        let placed = match own {
            true => Some(Placed {
                loud: 1.0,
                side: 0.0,
                tone: CLEAR,
                after: 0.0,
            }),
            false => ear.place(at.translation(), 16.0, 1_100.0),
        };
        let Some(placed) = placed else {
            continue;
        };
        let score = match own {
            true => f32::INFINITY,
            false => placed.loud * burning(thrust),
        };
        if score > 0.0 && most.as_ref().is_none_or(|most| score > most.0) {
            most = Some((score, placed, thrust, ship));
        }
    }
    let dt = time.delta_secs();
    let by = 1.0 - (-dt / SPOOLS).exp();
    let (load, hover) = most.as_ref().map_or((0.0, 0.0), |(_, _, thrust, _)| {
        (burning(thrust), thrust.hover)
    });
    engine.load += (load - engine.load) * by;
    engine.hover += (hover - engine.hover) * by;
    let heat = match most {
        Some((score, _, _, Some(ship))) if score.is_infinite() => entered(ship),
        _ => 0.0,
    };
    engine.heat += (heat - engine.heat) * by;
    if let Some((_, placed, _, ship)) = most {
        engine.placed = Some(placed);
        engine.heavy = match ship {
            Some(ship) if ship.frame == "starship" => 1.0,
            _ => 0.0,
        };
    }
    let placed = engine.placed.unwrap_or(Placed {
        loud: 0.0,
        side: 0.0,
        tone: CLEAR,
        after: 0.0,
    });
    for (bed, loud, rate) in engines(engine.load, engine.hover, engine.heavy) {
        desk.bed(
            bed,
            Heard {
                loud: loud * placed.loud * ear.air,
                rate,
                side: placed.side,
                tone: placed.tone,
            },
        );
    }
    desk.bed(
        Bed::Entry,
        Heard {
            loud: 1.5 * engine.heat,
            rate: 0.85 + 0.3 * engine.heat,
            ..default()
        },
    );
}

/// How hot the air makes a ship coming in, as `entry` lights it.
fn entered(ship: &Ship) -> f32 {
    crate::craft::entry::heat_at(ship.speed(), ship.clearance())
}

/// The engines' beds, each with how loud and how fast: a rumble always, a
/// roar that comes up past it as they burn, the turbines' pitch over both.
fn engines(load: f32, hover: f32, heavy: f32) -> [(Bed, f32, f32); 4] {
    let lit = step(0.0, 0.1, load);
    let deep = 1.0 - 0.25 * heavy;
    [
        (
            Bed::EngineRumble,
            lit * (0.3 + (0.75 + 0.2 * heavy) * load),
            (0.85 + 0.3 * load) * deep,
        ),
        (
            Bed::EngineRoar,
            1.15 * load.powf(1.6),
            (0.8 + 0.4 * load) * deep,
        ),
        (
            Bed::EngineWhine,
            lit * (0.07 + 0.1 * load),
            (0.6 + 0.8 * load) * (1.0 - 0.4 * heavy),
        ),
        (Bed::Hover, 0.45 * hover.min(1.0), 0.9 + 0.2 * load),
    ]
}

/// The nearest rogue's rotors, and the nearest companion's.
#[allow(clippy::type_complexity)]
fn rotors(
    time: Res<Time>,
    ear: Res<Ear>,
    desk: Res<Desk>,
    rogues: Query<(&GlobalTransform, &Vitals), (With<Hostile>, Without<Drone>)>,
    own: Query<(&GlobalTransform, &Vitals, &InheritedVisibility), With<Drone>>,
) {
    let louder = |a: &Placed, b: &Placed| a.loud.total_cmp(&b.loud);
    let rogue = rogues
        .iter()
        .filter(|(_, vitals)| vitals.health.now > 0.0)
        .filter_map(|(at, _)| ear.place(at.translation(), 5.0, 110.0))
        .max_by(louder);
    let drone = own
        .iter()
        .filter(|(_, vitals, seen)| vitals.health.now > 0.0 && seen.get())
        .filter_map(|(at, ..)| ear.place(at.translation(), 1.6, 26.0))
        .max_by(louder);
    let t = time.elapsed_secs_wrapped();
    for (bed, placed, loud) in [(Bed::Rotor, rogue, 0.9), (Bed::OwnRotor, drone, 0.1)] {
        let heard = placed.map_or(Heard::default(), |placed| Heard {
            loud: loud * placed.loud * ear.air,
            rate: 1.0 + 0.035 * (t * 1.7).sin() + 0.02 * (t * 4.1).sin(),
            side: placed.side,
            tone: placed.tone,
        });
        desk.bed(bed, heard);
    }
}

/// What the player has on the heat.
fn pans(ear: Res<Ear>, desk: Res<Desk>, cooks: Query<(&Cooking, &GlobalTransform), With<Player>>) {
    let heard = cooks.single().ok().and_then(|(cooking, at)| {
        let hot = 0.3 + 0.05 * cooking.stage()? as f32;
        let placed = ear.place(at.translation() + Vec3::Y, 3.0, 25.0)?;
        Some(Heard {
            loud: hot * placed.loud,
            side: placed.side,
            tone: placed.tone,
            ..default()
        })
    });
    desk.bed(Bed::Sizzle, heard.unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_is_to_its_side_fainter_and_duller_the_further_off() {
        let ear = Ear::default();
        let near = ear.place(Vec3::new(4.0, 0.0, 0.0), 5.0, 100.0).unwrap();
        let far = ear.place(Vec3::new(60.0, 0.0, 0.0), 5.0, 100.0).unwrap();
        assert!(near.side > 0.4 && far.side > near.side);
        assert!(near.loud > 0.95 && far.loud < 0.1 && far.tone < near.tone);
        assert!(ear.place(Vec3::new(101.0, 0.0, 0.0), 5.0, 100.0).is_none());
        assert!(
            ear.place(Vec3::new(-9.0, 0.0, 0.0), 5.0, 100.0)
                .unwrap()
                .side
                < 0.0
        );
        assert!(ear.place(Vec3::ZERO, 5.0, 100.0).unwrap().side.abs() < 0.01);
    }

    #[test]
    fn the_wind_blows_harder_fast_and_high_and_not_out_of_the_air() {
        let ground = winds(1.0, 0.3, 0.0, 1.0);
        let high = winds(2.3, 1.0, 0.0, 1.0);
        let fast = winds(1.0, 0.3, 250.0, 1.0);
        for n in 0..3 {
            assert!(high[n] > ground[n] && fast[n] > ground[n], "{n}");
        }
        assert_eq!(winds(2.0, 1.0, 900.0, 0.0), [0.0; 3]);
    }

    fn settled(felt: Felt) -> [(Bed, Heard); 5] {
        let mut weather = Weather::default();
        for _ in 0..60 * 40 {
            weather.heard(1.0 / 60.0, felt);
        }
        weather.heard(1.0 / 60.0, felt)
    }

    fn outside(breeze: f32, rain: f32) -> Felt {
        Felt {
            breeze,
            rain,
            exposed: 0.4,
            carried: 1.0,
            ..default()
        }
    }

    fn sum(heard: &[(Bed, Heard)], beds: &[Bed]) -> f32 {
        heard
            .iter()
            .filter(|(bed, _)| beds.contains(bed))
            .map(|(_, heard)| heard.loud * heard.loud)
            .sum::<f32>()
            .sqrt()
    }

    const WIND: [Bed; 3] = [Bed::WindLow, Bed::WindBody, Bed::WindHigh];
    const RAIN: [Bed; 2] = [Bed::Rain, Bed::Downpour];

    #[test]
    fn wind_and_rain_stay_a_bed_under_everything() {
        for breeze in [0.0, 1.0, 3.0, 10.0] {
            for rain in [0.0, 0.3, 1.0] {
                let heard = settled(outside(breeze, rain));
                assert!(
                    heard
                        .iter()
                        .all(|(_, h)| h.loud >= 0.0 && h.loud.is_finite())
                );
                assert!(sum(&heard, &WIND) < 0.1, "{breeze} {rain}");
                assert!(sum(&heard, &RAIN) < 0.3, "{breeze} {rain}");
            }
        }
        let light = sum(&settled(outside(1.0, 0.25)), &RAIN);
        let heavy = sum(&settled(outside(1.0, 1.0)), &RAIN);
        assert!(light > 0.0 && light < heavy * 0.3, "{light} {heavy}");
    }

    #[test]
    fn under_a_roof_or_aboard_the_weather_is_faint_and_dull() {
        let open = settled(outside(1.5, 1.0));
        let roofed = settled(Felt {
            roofed: 1.0,
            ..outside(1.5, 1.0)
        });
        let aboard = settled(Felt {
            aboard: true,
            ..outside(1.5, 1.0)
        });
        for shut in [roofed, aboard] {
            for beds in [&WIND[..], &RAIN[..]] {
                assert!(sum(&shut, beds) < sum(&open, beds) * 0.5);
            }
            for ((_, shut), (_, open)) in shut.iter().zip(&open) {
                assert!(shut.tone < open.tone * 0.2);
            }
        }
    }

    #[test]
    fn a_gust_or_a_shower_swells_rather_than_jumps() {
        let mut weather = Weather::default();
        let both = |heard: [(Bed, Heard); 5]| sum(&heard, &WIND) + sum(&heard, &RAIN);
        let mut was = both(weather.heard(1.0 / 60.0, outside(0.5, 0.0)));
        let (mut most, mut half) = (0.0f32, 0.0);
        for n in 1..60 * 20 {
            let now = both(weather.heard(1.0 / 60.0, outside(3.0, 1.0)));
            most = most.max((now - was).abs());
            was = now;
            if n == 30 {
                half = now;
            }
        }
        assert!(most < 0.004, "{most} in a frame");
        assert!(half < was * 0.5, "{half} of {was} in half a second");
    }

    #[test]
    fn a_strong_gust_swells_no_more_than_3_db_over_the_wind_about_it() {
        let mut weather = Weather::default();
        let mut wind = Vec::new();
        for n in 0..60 * 120 {
            let t = n as f32 / 60.0;
            let gusting = 1.5 + 1.2 * (t * 0.9).sin().max(0.0).powi(2) * (t * 0.23).cos();
            let heard = weather.heard(1.0 / 60.0, outside(gusting, 0.0));
            if t > 60.0 {
                wind.push(sum(&heard, &WIND));
            }
        }
        let mean = wind.iter().sum::<f32>() / wind.len() as f32;
        let most = wind.iter().fold(0.0f32, |a, b| a.max(*b));
        assert!(most < mean * 1.45, "{most} over {mean}");
    }

    #[test]
    fn the_city_is_a_murmur_from_its_streets() {
        assert!(streets(0.0) == 1.0 && streets(CITY_HEARD) == 0.0);
        assert!(CITY * streets(0.0) <= 0.2);
    }

    #[test]
    fn the_sea_is_loud_at_its_shore_and_lost_from_the_city() {
        let [surf, _] = seas(5.0, 2.0, 0.0);
        let [inland, _] = seas(170.0, 5.0, 0.0);
        assert!(surf > 0.7 && inland < 0.2);
        assert_eq!(seas(5.0, 3_500.0, 0.0), [0.0; 2]);
        assert!(seas(1_000.0, 2.0, 1.0)[1] > seas(1_000.0, 2.0, 0.0)[1]);
    }

    #[test]
    fn engines_are_louder_and_higher_the_harder_they_burn() {
        let cold = Thrust::default();
        let idle = Thrust {
            running: true,
            ..default()
        };
        let full = Thrust {
            push: Vec3::NEG_Z,
            boost: 2.4,
            ..idle
        };
        assert_eq!(burning(&cold), 0.0);
        assert!(burning(&idle) > 0.1 && burning(&full) > 0.9);
        assert!(
            engines(0.0, 0.0, 0.0)
                .iter()
                .all(|(_, loud, _)| *loud == 0.0)
        );
        let (low, high) = (engines(0.2, 0.0, 0.0), engines(1.0, 0.0, 0.0));
        for (low, high) in low.iter().zip(&high).take(3) {
            assert!(high.1 > low.1 && high.2 > low.2);
        }
    }
}
