//! Creatures the zone moves, each an entity of its own: whoever is by one sees
//! it in the same place, doing the same, as hurt or as dead.

use bevy_ecs::prelude::*;

use crate::foe::Foes;
use crate::folk::{Folk, hour};
use crate::ground::Valley;
use crate::raid::NIGHTS;
use crate::rows;
use crate::woods::{Spot, Woods, apart};
use crate::zone::{PlayerId, TICK_HZ};

const DT: f32 = 1.0 / TICK_HZ as f32;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Wolf,
    Villager,
}

/// A creature's number, which is the same as long as the zone runs.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Creature(pub u32);

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Stance {
    pub foot: [f32; 3],
    pub yaw: f32,
}

impl Stance {
    fn spot(&self) -> Spot {
        [self.foot[0], self.foot[2]]
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Health {
    pub now: f32,
    pub most: f32,
}

/// Where it belongs, and which way about whom it hunts it waits its turn.
#[derive(Component, Clone, Copy, Debug)]
pub struct Den {
    /// Which of `DENS`: those of one den hear each other.
    pub pack: usize,
    pub at: Spot,
    place: f32,
}

/// Whom a creature may go for: a player, one who goes with them, or one of the
/// village, who has no player and their creature's id for a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quarry {
    pub player: PlayerId,
    /// The number of the one who goes with them, or none for the player.
    pub ally: Option<u32>,
}

impl Quarry {
    pub fn villager(id: u32) -> Self {
        Self {
            player: 0,
            ally: Some(id),
        }
    }

    fn as_villager(self) -> Option<u32> {
        self.ally.filter(|_| self.player == 0)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Prey {
    pub who: Quarry,
    pub at: Spot,
    /// How high their feet are, if that is known.
    pub y: Option<f32>,
}

impl Prey {
    fn foot(&self, land: &Valley) -> [f32; 3] {
        let [x, z] = self.at;
        [x, self.y.unwrap_or_else(|| land.height(x, z)), z]
    }
}

/// All that can be hunted in the valley this tick.
#[derive(Resource, Default)]
pub struct Preys(pub Vec<Prey>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bite {
    pub by: u32,
    pub who: Quarry,
    pub harm: f32,
    /// Which way it goes, a unit vector on the ground.
    pub way: Spot,
}

/// The bites of late that nobody has been told of.
#[derive(Resource, Default)]
pub struct Bites(pub Vec<Bite>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Idle,
    Walk,
    Rest,
    Howl,
    Hunt,
    Bite,
    Leap,
    Shaken,
    Home,
    Dead,
    /// Struck down but not dead, and in bed until they are well.
    Down,
    Abed,
}

/// What is told of a creature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreatureState {
    pub id: u32,
    pub kind: Kind,
    pub foot: [f32; 3],
    pub yaw: f32,
    /// What it has left, 0 to 1.
    pub left: f32,
    pub does: Does,
    /// How many things it has begun to do, so that two bites in a row are two.
    pub begun: u32,
    pub after: Option<Quarry>,
}

#[derive(Component, Debug)]
pub struct Mind {
    pub does: Does,
    pub begun: u32,
    pub after: Option<Quarry>,
    /// How long it has done that, and until when it does, seconds.
    t: f32,
    until: f32,
    to: Option<Spot>,
    /// Until it may bite again, seconds.
    breath: f32,
    bit: bool,
    stuck: f32,
    /// Set by whatever is to set the rest of its pack on whom it hunts.
    roused: bool,
    way: Vec<Spot>,
    routed: f32,
    /// Until it looks for a wall before whom it is near enough to bite again,
    /// seconds, and whether there was one.
    looks: f32,
    walled: bool,
    /// Where it was before it hunted, and whether it is on its way to where its
    /// pack keeps, and not back from a hunt.
    from: Spot,
    treks: bool,
    /// How long one of the village it hunts has been out of its sight, and how
    /// long nobody has been near, seconds.
    lost: f32,
    alone: f32,
    /// How long whom it hunts has been out of its reach over it, seconds.
    under: f32,
    dice: u32,
}

impl Mind {
    fn new(seed: u32) -> Self {
        let mut mind = Self {
            does: Does::Idle,
            begun: 0,
            after: None,
            t: 0.0,
            until: 0.0,
            to: None,
            breath: 0.0,
            bit: false,
            stuck: 0.0,
            roused: false,
            way: Vec::new(),
            routed: 0.0,
            looks: 0.0,
            walled: false,
            from: [0.0; 2],
            treks: false,
            lost: 0.0,
            alone: 0.0,
            under: 0.0,
            dice: seed.wrapping_mul(0x9e37_79b9) | 1,
        };
        mind.until = mind.between(IDLES);
        mind
    }

    /// 0 to 1.
    fn chance(&mut self) -> f32 {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 17;
        self.dice ^= self.dice << 5;
        (self.dice >> 8) as f32 / (1u32 << 24) as f32
    }

    fn between(&mut self, [low, high]: [f32; 2]) -> f32 {
        low + self.chance() * (high - low)
    }

    fn begin(&mut self, does: Does) {
        self.does = does;
        self.begun = self.begun.wrapping_add(1);
        (self.t, self.bit, self.stuck) = (0.0, false, 0.0);
        match does {
            Does::Idle => self.until = self.between(IDLES),
            Does::Rest => self.until = self.between(RESTS),
            _ => {}
        }
    }

    pub fn hunts(&self) -> bool {
        use Does::*;
        matches!(self.does, Howl | Hunt | Bite | Leap | Shaken)
    }
}

/// The dens of `src/den.ts`, and how many wolves have each.
pub const DENS: [(Spot, u32); 2] = [(DEN, 3), ([-154.0, -632.0], 4)];
const DEN: Spot = [16.0, -60.0];

/// As `src/den.ts` has them: where the first pack keeps on nights without a
/// raid, and from which hour until which.
const HAUNT: Spot = [15.0, 68.0];
const PROWLS: [f64; 2] = [18.0, 22.5];

/// Where a pack keeps at that hour.
fn keeps(pack: usize, hours: f64) -> Spot {
    let (night, now) = ((hours / 24.0) as u64, hours % 24.0);
    if pack == 0 && !night.is_multiple_of(NIGHTS) && (PROWLS[0]..PROWLS[1]).contains(&now) {
        HAUNT
    } else {
        DENS[pack].0
    }
}

/// From docs/npcdb/timber-wolf.mdx.
const HP: f32 = rows::TIMBER_WOLF_HP;
const ATTACK: f32 = rows::TIMBER_WOLF_ATTACK;
const RUNS: f32 = rows::TIMBER_WOLF_SPEED;
const NOTICES: f32 = rows::TIMBER_WOLF_AGGRO_RANGE;
const HEARS: f32 = rows::TIMBER_WOLF_CALL_FOR_HELP_RADIUS;
const WANDERS: f32 = rows::TIMBER_WOLF_WANDER_RADIUS;
const LEASH: f32 = rows::TIMBER_WOLF_LEASH_DISTANCE;
/// How far from where it keeps it goes back there of itself, and how far ahead
/// it looks for a way, metres.
const STRAYS: f32 = WANDERS + 6.0;
const LEG: f32 = 30.0;
/// How long it looks for one of the village it lost sight of, and how long
/// nobody has been by before it is put where it keeps, seconds.
const SEEKS: f32 = 3.0;
const ALONE: f32 = 5.0;

/// As `src/wolf.ts` has them: metres, metres a second, radians a second.
const WALKS: f32 = 1.1;
const TURNS: [f32; 2] = [2.2, 4.5];
const BITES: f32 = 1.55;
/// How far over or under its own feet it bites, less than from floor to floor.
const HIGH: f32 = 2.0;
/// How long it stays under whom it cannot reach, seconds.
const TIRES: f32 = 6.0;
const LEAPS: [f32; 2] = [2.6, 4.4];
const LUNGE: f32 = 2.6;
const RING: f32 = 3.2;
const LOSES: f32 = NOTICES * 2.0;
const SLIDES: [f32; 7] = [0.0, 0.5, -0.5, 1.0, -1.0, 1.5, -1.5];
/// Seconds.
const IDLES: [f32; 2] = [3.0, 9.0];
const RESTS: [f32; 2] = [16.0, 26.0];
const BREATHES: [f32; 2] = [1.1, 2.2];
const REROUTES: f32 = 0.6;
const SEES: f32 = 0.25;
const SHAKEN: f32 = 0.45;
/// How long each clip of wolf.glb is, seconds, and when in it the jaws close.
const HOWL: f32 = 2.833;
const BITE: (f32, [f32; 2]) = (0.667, [0.3, 0.55]);
const LEAP: (f32, [f32; 2]) = (0.833, [0.4, 0.65]);
/// How long one lies dead, and how near anyone may be for another to come.
const LIES: f32 = 900.0;
const UNSEEN: f32 = 110.0;
/// How near someone has to be for a pack to stir at all, metres.
const STIRS: f32 = 120.0;

fn round(a: f32) -> f32 {
    a.sin().atan2(a.cos())
}

fn toward(a: Spot, b: Spot) -> f32 {
    (b[0] - a[0]).atan2(b[1] - a[1])
}

fn along(at: Spot, yaw: f32, far: f32) -> Spot {
    [at[0] + yaw.sin() * far, at[1] + yaw.cos() * far]
}

/// The cuts a wolf has lost what is past, by `SEAMS` in src/wolf.ts, and those
/// of its tail, which comes off while it stands.
#[derive(Component, Clone, Copy, Default)]
pub struct Gone(u32);
const CUTS: u32 = (1 << 7) - 1;
const TAIL: u32 = 0b110;
const NAMED: &str = "wolf ";

/// The number of the wolf an id is of, if it is of one.
pub fn wolf(id: &str) -> Option<u32> {
    id.strip_prefix(NAMED)?.parse().ok()
}

/// Has a wolf within `far` of `foot` lose more. Returns whether it did.
pub(crate) fn sever(world: &mut World, id: u32, by: Spot, far: f32, gone: u32) -> bool {
    let mut all = world.query::<(&Creature, &Stance, &Mind, &mut Gone)>();
    let one = all.iter_mut(world).find(|(c, ..)| c.0 == id);
    let Some((_, _, mind, mut had)) = one.filter(|(_, s, ..)| apart(by, s.spot()) <= far) else {
        return false;
    };
    let may = if mind.does == Does::Dead { CUTS } else { TAIL };
    let lost = had.0 | (gone & may);
    let more = lost != had.0;
    had.0 = lost;
    more
}

/// What each wolf that is not whole has lost, by its id, and whether it is dead.
pub(crate) fn maimed(world: &World) -> Vec<(String, u32, bool)> {
    let entities = world.iter_entities();
    let mut all: Vec<_> = entities
        .filter_map(|e| Some((e.get::<Creature>()?.0, e.get::<Gone>()?.0, e.get::<Mind>()?)))
        .filter(|&(_, gone, _)| gone != 0)
        .map(|(id, gone, mind)| (format!("{NAMED}{id}"), gone, mind.does == Does::Dead))
        .collect();
    all.sort();
    all
}

/// Whether somebody has set to skinning it where it lies.
#[derive(Component, Default)]
pub struct Skinned(bool);
/// How far from it they may stand, metres.
const SKINS: f32 = 6.0;

/// Has one who is by a dead wolf be the only one to skin it. Returns whether
/// they are.
pub(crate) fn skin(world: &mut World, id: u32, by: Spot) -> bool {
    let mut all = world.query::<(&Creature, &Stance, &Mind, &mut Skinned)>();
    let one = all.iter_mut(world).find(|(c, ..)| c.0 == id);
    one.is_some_and(|(_, at, mind, mut had)| {
        mind.does == Does::Dead
            && apart(by, at.spot()) <= SKINS
            && !std::mem::replace(&mut had.0, true)
    })
}

/// How long one lies dead, seconds.
#[derive(Component, Default)]
pub struct Lain(f32);

/// Puts a pack about each den.
pub(crate) fn settle(world: &mut World) {
    let mut id = 0;
    for (pack, (at, many)) in DENS.into_iter().enumerate() {
        for n in 0..many {
            let place = n as f32 / many as f32 * std::f32::consts::TAU;
            id += 1;
            let den = Den { pack, at, place };
            world.spawn((
                Creature(id),
                Kind::Wolf,
                born(&den),
                Health { now: HP, most: HP },
                den,
                Mind::new(id),
                Lain::default(),
                Gone::default(),
                Skinned::default(),
            ));
        }
    }
}

fn born(den: &Den) -> Stance {
    let [x, z] = along(den.at, den.place, 2.5);
    Stance {
        foot: [x, 0.0, z],
        yaw: round(den.place + std::f32::consts::FRAC_PI_2),
    }
}

/// Takes from a creature's health and sets it on whoever did it. Returns
/// whether there was anything to take from.
pub fn strike(
    (health, mind): (&mut Health, &mut Mind),
    by: Option<Quarry>,
    harm: f32,
    shakes: bool,
) -> bool {
    if health.now <= 0.0 || !harm.is_finite() || harm < 0.0 {
        return false;
    }
    health.now = (health.now - harm).max(0.0);
    mind.after = by.or(mind.after);
    mind.roused = true;
    if health.now <= 0.0 {
        mind.begin(Does::Dead);
    } else if shakes && mind.does != Does::Leap {
        mind.begin(Does::Shaken);
    }
    true
}

/// One creature as it moves: what it is, and the land it is on.
struct Body<'a> {
    stance: &'a mut Stance,
    mind: &'a mut Mind,
    woods: &'a Woods,
    land: &'a Valley,
}

impl Body<'_> {
    /// Turns toward `to`, and returns how far off that it still is, radians.
    fn face(&mut self, to: Spot, rate: f32) -> f32 {
        let off = round(toward(self.stance.spot(), to) - self.stance.yaw);
        let turn = off.clamp(-rate * DT, rate * DT);
        self.stance.yaw = round(self.stance.yaw + turn);
        off - turn
    }

    fn put(&mut self, [x, z]: Spot) {
        (self.stance.foot[0], self.stance.foot[2]) = (x, z);
    }

    /// Goes the way it faces, or slides off aside along what stands there.
    fn go(&mut self, speed: f32) {
        let (at, yaw, far) = (self.stance.spot(), self.stance.yaw, speed * DT);
        for turn in SLIDES {
            if !self.woods.clear(at, along(at, yaw + turn, far * 5.0)) {
                continue;
            }
            // Aside it goes slower, the further off it turns.
            self.put(along(at, yaw + turn, far * (turn * 0.6).cos()));
            self.mind.stuck = if turn == 0.0 {
                0.0
            } else {
                self.mind.stuck + DT * 0.25
            };
            return;
        }
        self.mind.stuck += DT;
        // Pushed in against a trunk, it backs out to where it has most room.
        let out = (0..8)
            .map(|k| along(at, k as f32 * std::f32::consts::FRAC_PI_4, far))
            .map(|p| (self.woods.room(p), p))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, p)) = out.filter(|(room, _)| *room > self.woods.room(at)) {
            self.put(p);
        }
    }

    fn barred(&self, them: &Prey) -> bool {
        self.woods.walls(self.stance.foot, them.foot(self.land))
    }

    /// Where to head for `goal`: straight at it, or along a way round.
    fn steer(&mut self, goal: Spot) -> Spot {
        let at = self.stance.spot();
        self.mind.routed -= DT;
        if self.woods.clear(at, goal) {
            self.mind.way.clear();
            return goal;
        }
        if self.mind.routed <= 0.0
            && let Some(way) = self.woods.turn(at, goal)
        {
            (self.mind.way, self.mind.routed) = (way, REROUTES);
        }
        let way = &mut self.mind.way;
        while way.len() > 1 && apart(at, way[0]) < 0.4 {
            way.remove(0);
        }
        way.iter()
            .rev()
            .find(|&&p| self.woods.clear(at, p))
            .or(way.first())
            .copied()
            .unwrap_or(goal)
    }

    /// Somewhere with room on the way to `goal`, not too far to look for a way.
    fn leg(&self, goal: Spot) -> Spot {
        let at = self.stance.spot();
        let (way, far) = (toward(at, goal), apart(at, goal));
        (0..8)
            .map(|k| LEG - 3.0 * k as f32)
            .find_map(|leg| {
                let to = along(at, way, leg);
                (leg < far && self.woods.room(to) > 1.0).then_some(to)
            })
            .unwrap_or(goal)
    }

    fn stroll(&mut self, den: Spot) -> Option<Spot> {
        (0..8).find_map(|_| {
            let way = self.mind.chance() * std::f32::consts::TAU;
            let to = along(den, way, self.mind.chance().sqrt() * WANDERS);
            self.woods.clear(self.stance.spot(), to).then_some(to)
        })
    }
}

/// One tick of every wolf that has anyone near enough to see it.
pub(crate) fn prowl(
    woods: Res<Woods>,
    land: Res<super::zone::Land>,
    preys: Res<Preys>,
    foes: Res<Foes>,
    mut bites: ResMut<Bites>,
    mut all: Query<(&Creature, &mut Den, &mut Stance, &mut Health, &mut Mind)>,
) {
    woods.renew();
    let hours = hour(foes.now);
    for (id, mut den, mut stance, mut health, mut mind) in &mut all {
        let seat = keeps(den.pack, hours);
        if !mind.hunts() && den.at != seat {
            den.at = seat;
            mind.treks |= mind.does == Does::Home;
        }
        // One driven home does not begin a hunt anew wherever it is struck.
        if !mind.hunts() && (mind.treks || mind.does != Does::Home) {
            mind.from = stance.spot();
        }
        let seen = preys
            .0
            .iter()
            .any(|p| apart(p.at, stance.spot()) < STIRS || apart(p.at, den.at) < STIRS);
        if mind.does == Does::Dead {
            continue;
        }
        if !seen {
            // Nobody sees the way it goes there.
            mind.alone += DT;
            if mind.alone > ALONE && apart(stance.spot(), seat) > STRAYS {
                den.at = seat;
                *stance = born(&den);
                stance.foot[1] = settled(&land.0, &stance);
                health.now = health.most;
                mind.after = None;
                (mind.treks, mind.roused) = (false, false);
                mind.begin(Does::Idle);
            }
            continue;
        }
        mind.alone = 0.0;
        let at = stance.spot();
        mind.lost += DT;
        let (after, mut lost) = (mind.after.filter(|_| mind.hunts()), mind.lost);
        // One of the village who is within walls is out of its reach.
        let mut had = |p: &&Prey| {
            if p.who.as_villager().is_none() {
                return true;
            }
            let near = apart(p.at, at) <= LOSES;
            let seen = near && woods.open(at, p.at);
            if after != Some(p.who) {
                return seen;
            }
            if seen {
                lost = 0.0;
            }
            near && lost < SEEKS
        };
        let preys: Vec<Prey> = preys.0.iter().filter(&mut had).copied().collect();
        mind.lost = lost;
        let hunted = mind.after;
        let mut body = Body {
            stance: &mut stance,
            mind: &mut mind,
            woods: &woods,
            land: &land.0,
        };
        let bite = think(&mut body, &den, &mut health, &preys);
        body.stance.foot[1] = settled(body.land, body.stance);
        if let Some((who, harm, way)) = bite {
            // From where a leap has brought it.
            let to = preys.iter().find(|p| p.who == who);
            if to.is_some_and(|p| !body.barred(p)) {
                bites.0.push(Bite {
                    by: id.0,
                    who,
                    harm,
                    way,
                });
            }
        }
        if mind.after != hunted {
            mind.lost = 0.0;
        }
    }
}

/// How high it stands: on the ground, or over it where that is hollow.
fn settled(land: &Valley, stance: &Stance) -> f32 {
    let height = |[x, z]: Spot| land.height(x, z);
    let at = stance.spot();
    let ends = height(along(at, stance.yaw, 0.8)) + height(along(at, stance.yaw, -0.8));
    height(at).max(ends / 2.0)
}

fn think(
    body: &mut Body,
    den: &Den,
    health: &mut Health,
    preys: &[Prey],
) -> Option<(Quarry, f32, Spot)> {
    body.mind.t += DT;
    body.mind.breath -= DT;
    let at = body.stance.spot();
    let land = body.land;
    let low = |p: &Prey| {
        p.y.is_none_or(|y| (y - land.height(p.at[0], p.at[1])).abs() < HIGH)
    };
    // Whoever it can reach comes before one on a floor over it.
    let last = |p: &Prey| !(low(p) && apart(p.at, at) <= LOSES);
    let nearest = preys.iter().min_by(|a, b| {
        let far = |p: &Prey| apart(p.at, at);
        last(a).cmp(&last(b)).then(far(a).total_cmp(&far(b)))
    });
    let was = preys.iter().find(|p| Some(p.who) == body.mind.after);
    // It keeps to whom it is after, unless another comes a good deal nearer.
    let on = match (was, nearest) {
        (Some(was), Some(near))
            if body.mind.hunts()
                && last(was) == last(near)
                && apart(near.at, at) > apart(was.at, at) - 2.5 =>
        {
            Some(was)
        }
        _ => nearest,
    };
    let far = on.map_or(f32::INFINITY, |p| apart(p.at, at));
    let level = on.is_none_or(low);
    body.mind.under = if level || !body.mind.hunts() {
        0.0
    } else {
        body.mind.under + DT
    };
    let goes_home = body.mind.does == Does::Home && !body.mind.treks;
    if !body.mind.hunts() && !goes_home && far < NOTICES && level {
        body.mind.roused = true;
        body.mind
            .begin(if far > 6.0 { Does::Howl } else { Does::Hunt });
    }
    if body.mind.hunts() {
        body.mind.after = on.map(|p| p.who).or(body.mind.after);
    } else {
        body.mind.after = None;
    }
    let astray = apart(at, den.at).min(apart(at, body.mind.from)) > LEASH;
    let settles = matches!(body.mind.does, Does::Idle | Does::Walk | Does::Rest);
    if settles && apart(at, den.at) > STRAYS {
        body.mind.begin(Does::Home);
        body.mind.treks = true;
    }
    match body.mind.does {
        Does::Dead | Does::Down | Does::Abed => {}
        Does::Idle => {
            if body.mind.t >= body.mind.until {
                let to = (body.mind.chance() >= 0.15)
                    .then(|| body.stroll(den.at))
                    .flatten();
                body.mind.to = to;
                body.mind
                    .begin(if to.is_some() { Does::Walk } else { Does::Rest });
            }
        }
        Does::Walk => {
            let to = body.mind.to.unwrap_or(den.at);
            body.face(to, TURNS[0]);
            body.go(WALKS);
            if apart(to, body.stance.spot()) < 0.8 || body.mind.stuck > 1.5 {
                body.mind.begin(Does::Idle);
            }
        }
        Does::Rest => {
            if body.mind.t >= body.mind.until {
                body.mind.begin(Does::Idle);
            }
        }
        Does::Howl => {
            if let Some(p) = on {
                body.face(p.at, TURNS[0]);
            }
            if body.mind.t >= HOWL {
                body.mind.begin(Does::Hunt);
            }
        }
        Does::Hunt => match on {
            Some(p) if far <= LOSES && !astray && body.mind.under < TIRES => {
                hunt(body, den.place, p, far)
            }
            _ => {
                body.mind.treks &= !astray;
                body.mind.begin(Does::Home);
            }
        },
        Does::Bite => return snap(body, on, BITE, 1.3, 0.0),
        Does::Leap => return snap(body, on, LEAP, 1.8, LUNGE),
        Does::Shaken => {
            if body.mind.t > SHAKEN {
                body.mind.begin(Does::Hunt);
            }
        }
        Does::Home => {
            let leg = body.leg(den.at);
            let to = body.steer(leg);
            body.face(to, TURNS[0]);
            body.go(WALKS * 1.6);
            if apart(den.at, body.stance.spot()) < 2.0 || body.mind.stuck > 3.0 {
                health.now = health.most;
                body.mind.treks = false;
                body.mind.roused = false;
                body.mind.begin(Does::Idle);
            }
        }
    }
    None
}

fn hunt(body: &mut Body, place: f32, prey: &Prey, far: f32) {
    let (at, them) = (body.stance.spot(), prey.at);
    let waits = body.mind.breath > 0.0;
    // While it waits its turn it keeps its own place about them, and closes in
    // for the bite.
    let a = toward(them, at);
    let side = if round(place - a) < 0.0 { -0.4 } else { 0.4 };
    let ring = if waits {
        along(them, a + side, RING)
    } else {
        them
    };
    let to = body.steer(ring);
    let near = !waits && far < BITES;
    body.mind.looks = if near { body.mind.looks - DT } else { 0.0 };
    if near && body.mind.looks <= 0.0 {
        (body.mind.looks, body.mind.walled) = (SEES, body.barred(prey));
    }
    let reaches = near && !body.mind.walled;
    // Its way may lead aside of whom it already reaches.
    let off = body.face(if reaches { them } else { to }, TURNS[1]);
    let aims = round(toward(at, them) - body.stance.yaw).abs();
    if reaches && aims < 0.6 {
        body.mind.begin(Does::Bite);
    } else if !waits
        && far > LEAPS[0]
        && far < LEAPS[1]
        && aims < 0.25
        && body.mind.chance() < DT * 1.5
        && !body.barred(prey)
    {
        body.mind.begin(Does::Leap);
    } else if waits {
        body.go((RUNS * 0.6).min(apart(ring, at) * 2.0));
    } else if !reaches {
        body.go(RUNS * (1.0 - off.abs() / 2.0).max(0.3));
    }
}

/// Its jaws closing, in the time of a clip, going `lunge` metres meanwhile.
fn snap(
    body: &mut Body,
    on: Option<&Prey>,
    (long, [from, to]): (f32, [f32; 2]),
    much: f32,
    lunge: f32,
) -> Option<(Quarry, f32, Spot)> {
    let k = body.mind.t / long;
    let mut bite = None;
    if lunge > 0.0 && k < to {
        body.go(lunge / (long * to));
    } else if let Some(p) = on.filter(|_| k < from) {
        body.face(p.at, TURNS[1]);
    }
    if let Some(p) = on.filter(|_| !body.mind.bit && k >= from && k <= to) {
        let at = body.stance.spot();
        let aims = round(toward(at, p.at) - body.stance.yaw).cos();
        let level = p.y.is_none_or(|y| (y - body.stance.foot[1]).abs() < HIGH);
        if level && apart(at, p.at) < BITES + 0.35 && aims > 0.5 {
            body.mind.bit = true;
            let yaw = body.stance.yaw;
            bite = Some((p.who, ATTACK * much, [yaw.sin(), yaw.cos()]));
        }
    }
    if k >= 1.0 {
        body.mind.breath = body.mind.between(BREATHES);
        body.mind.begin(Does::Hunt);
    }
    bite
}

/// Takes from the health of those of the village who were bitten: no page is
/// told of those bites.
pub(crate) fn maul(
    foes: Res<Foes>,
    mut bites: ResMut<Bites>,
    mut folk: ResMut<Folk>,
    all: Query<(&Creature, &Stance)>,
) {
    bites.0.retain(|bite| {
        let Some(id) = bite.who.as_villager() else {
            return true;
        };
        let by = all.iter().find(|(c, _)| c.0 == bite.by);
        folk.strike(
            id,
            by.map_or([0.0; 3], |(_, s)| s.foot),
            bite.harm,
            foes.now,
        );
        false
    });
}

/// Has those of a pack who hear one that hunts go along with it.
pub(crate) fn hear(
    woods: Res<Woods>,
    preys: Res<Preys>,
    mut all: Query<(&Den, &Stance, &mut Mind)>,
) {
    let calls: Vec<_> = all
        .iter()
        .filter(|(_, _, m)| m.roused && m.hunts())
        .map(|(d, s, m)| (d.pack, s.spot(), m.after))
        .collect();
    for (den, stance, mut mind) in &mut all {
        if mind.hunts() || mind.does == Does::Dead || mind.does == Does::Home && !mind.treks {
            continue;
        }
        let call = calls.iter().find(|(pack, at, after)| {
            let own = stance.spot();
            let sees = |p: &Prey| apart(own, p.at) <= LOSES && woods.open(own, p.at);
            *pack == den.pack
                && apart(*at, own) < HEARS
                && after.is_none_or(|q| {
                    q.as_villager().is_none() || preys.0.iter().any(|p| p.who == q && sees(p))
                })
        });
        if let Some(&(_, _, after)) = call {
            mind.after = after;
            mind.lost = 0.0;
            mind.begin(Does::Hunt);
        }
    }
}

/// Has another take the place of one that has lain dead for long, once nobody
/// is by to see it.
/// All of a wolf that is made anew.
type Buried = (
    &'static Creature,
    &'static Den,
    &'static mut Stance,
    &'static mut Health,
    &'static mut Mind,
    &'static mut Lain,
    &'static mut Gone,
    &'static mut Skinned,
);

pub(crate) fn renew(preys: Res<Preys>, mut foes: ResMut<Foes>, mut all: Query<Buried>) {
    for (id, den, mut stance, mut health, mut mind, mut lain, mut gone, mut skinned) in &mut all {
        if mind.does != Does::Dead {
            continue;
        }
        lain.0 += DT;
        let by = |at: Spot| preys.0.iter().any(|p| apart(p.at, at) < UNSEEN);
        if lain.0 < LIES || by(den.at) || by(stance.spot()) {
            continue;
        }
        *stance = born(den);
        health.now = health.most;
        lain.0 = 0.0;
        skinned.0 = false;
        if std::mem::take(&mut gone.0) != 0 {
            foes.changed.push(format!("{NAMED}{}", id.0));
        }
        mind.after = None;
        mind.roused = false;
        mind.begin(Does::Idle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::woods::Solid;
    use std::collections::{HashMap, HashSet};

    const ME: Quarry = Quarry {
        player: 1,
        ally: None,
    };
    const ALLY: Quarry = Quarry {
        player: 1,
        ally: Some(7),
    };

    fn valley() -> (World, Schedule) {
        let mut world = World::new();
        let valley = Valley::baked();
        world.insert_resource(Woods::of(&valley));
        world.insert_resource(super::super::zone::Land(valley));
        world.init_resource::<Foes>();
        world.init_resource::<Preys>();
        world.init_resource::<Bites>();
        world.init_resource::<Folk>();
        settle(&mut world);
        let mut schedule = Schedule::default();
        schedule.add_systems((prowl, maul, hear, renew).chain());
        (world, schedule)
    }

    fn pack(world: &mut World) -> Vec<(u32, Stance, Does, f32)> {
        let mut q = world.query::<(&Creature, &Den, &Stance, &Mind, &Health)>();
        let mut all: Vec<_> = q
            .iter(world)
            .filter(|(_, d, ..)| d.pack == 0)
            .map(|(c, _, s, m, h)| (c.0, *s, m.does, h.now))
            .collect();
        all.sort_by_key(|w| w.0);
        all
    }

    /// Steps with whoever `prey` has there, and returns the bites with when they
    /// were.
    fn run(
        (world, schedule): &mut (World, Schedule),
        seconds: f32,
        prey: impl Fn(f32) -> Vec<(Quarry, Spot)>,
    ) -> Vec<(f32, Bite)> {
        run_at((world, schedule), seconds, None, prey)
    }

    /// As `run`, with them all that high.
    fn run_at(
        (world, schedule): (&mut World, &mut Schedule),
        seconds: f32,
        y: Option<f32>,
        prey: impl Fn(f32) -> Vec<(Quarry, Spot)>,
    ) -> Vec<(f32, Bite)> {
        let high = |(who, at)| Prey { who, at, y };
        run_all((world, schedule), seconds, |t| {
            prey(t).into_iter().map(high).collect()
        })
    }

    fn run_all(
        (world, schedule): (&mut World, &mut Schedule),
        seconds: f32,
        prey: impl Fn(f32) -> Vec<Prey>,
    ) -> Vec<(f32, Bite)> {
        let mut had = Vec::new();
        for i in 0..(seconds * TICK_HZ as f32) as u32 {
            let t = i as f32 * DT;
            world.resource_mut::<Preys>().0 = prey(t);
            schedule.run(world);
            let bites = std::mem::take(&mut world.resource_mut::<Bites>().0);
            had.extend(bites.into_iter().map(|b| (t, b)));
        }
        had
    }

    #[test]
    fn a_den_is_where_the_game_has_it_and_has_room() {
        let woods = Woods::of(&Valley::baked());
        for (at, many) in DENS {
            for n in 0..many {
                let place = n as f32 / many as f32 * std::f32::consts::TAU;
                assert!(woods.room(along(at, place, 2.5)) > 0.35);
            }
        }
    }

    #[test]
    fn a_pack_strolls_about_its_den_and_leaves_alone_who_keeps_off() {
        let mut v = valley();
        let was = pack(&mut v.0);
        let bites = run(&mut v, 60.0, |_| vec![(ME, along(DEN, 1.0, 40.0))]);
        assert!(bites.is_empty());
        let now = pack(&mut v.0);
        for (_, s, does, _) in &now {
            assert!(apart(s.spot(), DEN) < WANDERS + 1.0, "{s:?}");
            assert!(matches!(does, Does::Idle | Does::Walk | Does::Rest));
        }
        assert!(now.iter().zip(&was).any(|(a, b)| a.1 != b.1));
    }

    #[test]
    fn a_pack_does_not_bite_who_is_a_floor_over_it() {
        let at = along(DEN, 0.6, 6.0);
        let ground = Valley::baked().height(at[0], at[1]);
        for (up, bitten) in [(0.0, true), (1.2, true), (3.4, false), (-3.4, false)] {
            let mut v = valley();
            let (world, schedule) = &mut v;
            let bites = run_at((world, schedule), 20.0, Some(ground + up), |_| {
                vec![(ME, at)]
            });
            assert_eq!(!bites.is_empty(), bitten, "{up} m up: {}", bites.len());
        }
    }

    #[test]
    fn a_pack_goes_for_who_is_beside_one_a_floor_over_it() {
        let (at, by) = (along(DEN, 0.6, 6.0), along(DEN, 0.6, 9.0));
        let friend = Quarry {
            player: ME.player + 1,
            ally: None,
        };
        let mut v = valley();
        let all = |up: f32| {
            let height = |[x, z]: Spot| Some(Valley::baked().height(x, z));
            vec![
                Prey {
                    who: ME,
                    at,
                    y: height(at).map(|y| y + up),
                },
                Prey {
                    who: friend,
                    at: by,
                    y: height(by),
                },
            ]
        };
        run_all((&mut v.0, &mut v.1), 4.0, |_| all(0.0));
        let bites = run_all((&mut v.0, &mut v.1), 20.0, |_| all(3.4));
        assert!(!bites.is_empty() && bites.iter().all(|(_, b)| b.who == friend));
    }

    #[test]
    fn a_pack_does_not_stay_under_who_is_a_floor_over_it() {
        let at = along(DEN, 0.6, 6.0);
        let ground = Valley::baked().height(at[0], at[1]);
        let mut v = valley();
        let mut hunts = |up: f32, seconds: f32| {
            run_at((&mut v.0, &mut v.1), seconds, Some(ground + up), |_| {
                vec![(ME, at)]
            });
            let mut minds = v.0.query::<(&Den, &Mind)>();
            minds.iter(&v.0).any(|(d, m)| d.pack == 0 && m.hunts())
        };
        assert!(!hunts(3.4, 10.0), "none begins to hunt them");
        assert!(hunts(0.0, 4.0));
        assert!(hunts(3.4, 2.0), "nor do they lose them at once");
        assert!(!hunts(3.4, 10.0));
        assert!(!hunts(3.4, 20.0), "nor begin anew");
        assert!(hunts(0.0, 20.0));
    }

    #[test]
    fn a_pack_bites_who_comes_near_and_waits_between() {
        let mut v = valley();
        let bites = run(&mut v, 20.0, |_| vec![(ME, along(DEN, 0.6, 6.0))]);
        assert!(bites.len() > 4, "{}", bites.len());
        let first: Vec<_> = bites.iter().filter(|b| b.1.by == bites[0].1.by).collect();
        assert!(first.windows(2).all(|w| w[1].0 - w[0].0 > 1.0));
        assert!(bites.iter().all(|(_, b)| b.harm > 0.0 && b.who == ME));
        assert!(pack(&mut v.0).iter().filter(|w| w.2 != Does::Idle).count() == 3);
    }

    /// What the smith has left once a pack has had them at `at` for a while.
    fn smith(at: Spot, solids: Option<Vec<Solid>>) -> f32 {
        let mut v = valley();
        if let Some(all) = solids {
            v.0.insert_resource(Woods::new(all));
        }
        let id = crate::folk::FIRST + 1;
        let bites = run(&mut v, 15.0, |_| vec![(Quarry::villager(id), at)]);
        assert!(bites.is_empty(), "no page is told");
        let folk = v.0.resource::<Folk>();
        folk.seen(0).next().map_or(1.0, |c| c.left)
    }

    #[test]
    fn a_pack_comes_to_the_village_at_dusk_and_goes_home_at_night() {
        let mut v = valley();
        let by = |far: f32| move |_| vec![(ME, along(HAUNT, 0.0, far))];
        let at = |v: &mut (World, Schedule), day: f64, hour: f64| {
            v.0.resource_mut::<Foes>().now = crate::folk::at(day * 24.0 + hour);
        };
        let off = |v: &mut (World, Schedule), from: Spot| {
            let all = pack(&mut v.0).into_iter();
            all.map(|w| apart(w.1.spot(), from)).fold(0.0, f32::max)
        };
        at(&mut v, 0.0, 19.0);
        run(&mut v, 100.0, by(40.0));
        assert!(off(&mut v, DEN) < STRAYS, "bandits come that night");
        at(&mut v, 1.0, PROWLS[0]);
        run(&mut v, 5.0, by(40.0));
        assert!(off(&mut v, HAUNT) > 90.0, "they walk there");
        run(&mut v, 115.0, by(40.0));
        assert!(off(&mut v, HAUNT) < STRAYS);
        assert!(!run(&mut v, 20.0, by(4.0)).is_empty());
        at(&mut v, 1.0, PROWLS[1]);
        run(&mut v, 130.0, by(40.0));
        assert!(off(&mut v, DEN) < STRAYS);
        at(&mut v, 3.0, PROWLS[0]);
        run(&mut v, ALONE + 0.5, by(300.0));
        assert!(off(&mut v, HAUNT) < STRAYS, "nobody sees them come");
    }

    #[test]
    fn a_wolf_hunts_on_when_something_hides_one_of_the_village() {
        let id = Quarry::villager(crate::folk::FIRST + 1);
        for k in 0..24 {
            let mut v = valley();
            v.0.resource_mut::<Foes>().now = crate::folk::at(24.0 + 19.0);
            run(&mut v, ALONE + 0.5, |_| {
                vec![(ME, along(HAUNT, 0.0, 300.0))]
            });
            let to = along(HAUNT, k as f32, 3.0 + k as f32 / 3.0);
            let begun = |v: &mut (World, Schedule)| -> u32 {
                let mut all = v.0.query::<&Mind>();
                all.iter(&v.0).map(|m| m.begun).max().unwrap()
            };
            let was = begun(&mut v);
            run(&mut v, 20.0, |_| vec![(id, to)]);
            let many = begun(&mut v) - was;
            assert!(many < 60, "{many} at {to:?}");
        }
    }

    #[test]
    fn a_wolf_on_its_way_to_the_village_goes_for_who_it_meets() {
        let mut v = valley();
        v.0.resource_mut::<Foes>().now = crate::folk::at(24.0 + PROWLS[0]);
        let far = |_| vec![(ME, along(HAUNT, 0.0, 40.0))];
        run(&mut v, 30.0, far);
        let at = pack(&mut v.0)[0].1.spot();
        assert!(apart(at, DEN) > 40.0 && apart(at, HAUNT) > 50.0);
        assert!(!run(&mut v, 12.0, |_| vec![(ME, along(at, 0.0, 6.0))]).is_empty());
        run(&mut v, 110.0, far);
        let all = pack(&mut v.0);
        assert!(all.iter().all(|w| apart(w.1.spot(), HAUNT) < STRAYS));
    }

    #[test]
    fn a_pack_left_in_a_hunt_is_at_its_den_by_day() {
        let mut v = valley();
        v.0.resource_mut::<Foes>().now = crate::folk::at(24.0 + 19.0);
        run(&mut v, ALONE + 0.5, |_| {
            vec![(ME, along(HAUNT, 0.0, 300.0))]
        });
        assert!(!run(&mut v, 15.0, |_| vec![(ME, along(HAUNT, 0.0, 4.0))]).is_empty());
        v.0.resource_mut::<Foes>().now = crate::folk::at(48.0 + 12.0);
        run(&mut v, ALONE + 0.5, |_| vec![]);
        let all = pack(&mut v.0);
        assert!(all.iter().all(|w| apart(w.1.spot(), DEN) < STRAYS));
        assert!(all.iter().all(|w| w.2 == Does::Idle && w.3 == HP));
    }

    #[test]
    fn blows_do_not_draw_a_wolf_ever_further_from_its_den() {
        let mut v = valley();
        let mut far: f32 = 0.0;
        for _ in 0..80 {
            let at = pack(&mut v.0)[0].1.spot();
            let by = along(at, toward(DEN, at), 6.0);
            run(&mut v, 3.0, |_| vec![(ME, by)]);
            let mut all = v.0.query::<(&Creature, &mut Health, &mut Mind)>();
            for (c, mut health, mut mind) in all.iter_mut(&mut v.0) {
                if c.0 == 1 {
                    strike((&mut health, &mut mind), Some(ME), 0.0, true);
                }
            }
            far = far.max(apart(at, DEN));
        }
        assert!((30.0..LEASH + 8.0).contains(&far), "{far}");
    }

    #[test]
    fn a_pack_does_not_go_in_after_one_who_got_home() {
        use crate::foe::{Named, Stood};
        let [x, y, z] = [32.28, 1.34, 61.55];
        let mut zone = crate::zone::Zone::peopled();
        zone.wait(24.0 + 19.0);
        zone.join(1, [HAUNT[0], 0.0, HAUNT[1] + 30.0]);
        let mut left = |foot: [f32; 3], seconds: u32| {
            for _ in 0..(seconds * TICK_HZ).max(1) {
                let name = Named {
                    id: "folk 1".into(),
                    kind: "villager".into(),
                };
                let at = Stood {
                    foot,
                    yaw: 0.0,
                    pitch: 0.0,
                    below: false,
                };
                zone.lead(1, vec![(name, at)]);
                zone.step();
            }
            let all = zone.creatures();
            let one = all.iter().find(|c| c.id == crate::folk::FIRST + 1);
            one.map_or(1.0, |c| c.left)
        };
        left([HAUNT[0], 0.0, HAUNT[1] + 30.0], 100);
        // Along the front of the smith's house, and in at the door.
        let way = [[18.0, 68.0], [19.8, 59.4], [x, z]];
        let mut at = way[0];
        let mut out = left([at[0], 0.0, at[1]], 5);
        for to in way {
            while apart(at, to) > 0.2 {
                at = along(at, toward(at, to), 3.9 * DT);
                let high = if at[0] > 30.4 { y } else { 0.0 };
                out = left([at[0], high, at[1]], 0);
            }
        }
        assert!(out < 1.0);
        assert!(left([x, y, z], 20) >= out - 0.11, "{out}");
    }

    #[test]
    fn a_pack_bites_one_of_the_village_but_not_through_a_wall() {
        let at = along(DEN, 0.6, 7.0);
        assert!(smith(at, None) < 0.9);
        let wall = |x: f32, z: f32, w, d| Solid {
            x: at[0] + x,
            z: at[1] + z,
            yaw: 0.0,
            w,
            d,
            r: 0.0,
            wall: None,
        };
        let house = vec![
            wall(1.5, 0.0, 0.3, 3.3),
            wall(-1.5, 0.0, 0.3, 3.3),
            wall(0.0, 1.5, 3.3, 0.3),
            wall(0.0, -1.5, 3.3, 0.3),
        ];
        assert_eq!(smith(at, Some(house)), 1.0);
    }

    #[test]
    fn a_pack_bites_a_player_in_at_a_doorway_and_over_a_floor_but_not_through_a_thin_wall() {
        let at = along(DEN, 0.6, 7.0);
        let bites = |of: &[[f32; 4]], wall| {
            let mut v = valley();
            let solids = of.iter().map(|&[x, z, w, d]| Solid {
                x: at[0] + x,
                z: at[1] + z,
                yaw: 0.0,
                w,
                d,
                r: 0.0,
                wall,
            });
            v.0.insert_resource(Woods::new(solids.collect()));
            run(&mut v, 20.0, |_| vec![(ME, at)]).len()
        };
        let stands = Some([-99.0, 99.0]);
        let sides = [
            [0.8, 0.0, 0.1, 1.7],
            [-0.8, 0.0, 0.1, 1.7],
            [0.0, 0.8, 1.7, 0.1],
        ];
        let shut = [&sides[..], &[[0.0, -0.8, 1.7, 0.1]]].concat();
        let door = [
            &sides[..],
            &[[0.65, -0.8, 0.3, 0.1], [-0.65, -0.8, 0.3, 0.1]],
        ]
        .concat();
        assert_eq!(bites(&shut, stands), 0);
        assert!(bites(&door, stands) > 0);
        assert!(bites(&[[0.0, 0.0, 1.7, 1.7]], None) > 0);
    }

    #[test]
    fn a_leap_bites_past_the_end_of_a_wall_from_where_it_has_come_to() {
        let bites = |x: f32| {
            let (mut world, mut schedule) = valley();
            world.insert_resource(Woods::new(vec![Solid {
                x: DEN[0] + x + 0.1,
                z: DEN[1] + 1.1,
                yaw: 0.0,
                w: 0.2,
                d: 0.1,
                r: 0.0,
                wall: Some([-99.0, 99.0]),
            }]));
            let mut all = world.query::<(&Creature, &mut Stance, &mut Mind)>();
            for (_, mut stance, mut mind) in all.iter_mut(&mut world).filter(|(id, ..)| id.0 == 1) {
                (stance.foot[0], stance.foot[2], stance.yaw) = (DEN[0], DEN[1], 0.0);
                mind.from = DEN;
                mind.begin(Does::Leap);
                mind.t = LEAP.0 * LEAP.1[0];
            }
            let them = |_| vec![(ME, [DEN[0] + 1.0, DEN[1] + 1.6])];
            run_at((&mut world, &mut schedule), DT * 1.5, None, them).len()
        };
        // Between them only after the leap, and only before it.
        assert_eq!((bites(0.45), bites(0.7)), (0, 1));
    }

    #[test]
    fn a_leap_up_a_slope_looks_for_a_wall_from_the_height_it_has_come_to() {
        let at = [48.0, 148.0];
        let land = Valley::baked();
        let far = LUNGE * DT / (LEAP.0 * LEAP.1[1]);
        let [low, high] = [at[1], at[1] + far].map(|z| {
            let foot = [at[0], 0.0, z];
            settled(&land, &Stance { foot, yaw: 0.0 })
        });
        assert!(high - low > 0.1, "{low} to {high}");
        let bites = |from: f32| {
            let (mut world, mut schedule) = valley();
            world.insert_resource(Woods::new(vec![Solid {
                x: at[0] + 0.6,
                z: at[1] + 0.8,
                yaw: 0.0,
                w: 0.4,
                d: 0.1,
                r: 0.0,
                wall: Some([low + (high - low) * from, 99.0]),
            }]));
            let mut all = world.query::<(&Creature, &mut Stance, &mut Mind)>();
            for (_, mut stance, mut mind) in all.iter_mut(&mut world).filter(|(id, ..)| id.0 == 1) {
                (stance.foot, stance.yaw) = ([at[0], low, at[1]], 0.0);
                mind.from = at;
                mind.begin(Does::Leap);
                mind.t = LEAP.0 * LEAP.1[0];
            }
            let them = |_| vec![(ME, [at[0] + 1.0, at[1] + 1.6])];
            run_at((&mut world, &mut schedule), DT * 1.5, Some(high), them).len()
        };
        // From `low` the line to them is not yet half way up to `high` at the wall.
        assert_eq!((bites(0.75), bites(1.25)), (0, 1));
    }

    #[test]
    fn a_pack_on_a_floor_or_a_step_beside_a_wall_goes_round_it_to_bite() {
        let stands = Some([-99.0, 99.0]);
        let (floor, step) = ([0.0, 0.0, 1.0, 0.5], [0.0, 0.3, 2.0, 0.4]);
        for (under, from) in [(floor, [-0.05, -0.1, -0.15]), (step, [0.25, 0.2, 0.15])] {
            let (mut world, mut schedule) = valley();
            let solids = [(under, None), ([0.0, 0.6, 10.0, 0.2], stands)];
            world.insert_resource(Woods::new(
                solids
                    .iter()
                    .map(|&([x, z, w, d], wall)| Solid {
                        x: DEN[0] + x,
                        z: DEN[1] + z,
                        yaw: 0.0,
                        w,
                        d,
                        r: 0.0,
                        wall,
                    })
                    .collect(),
            ));
            let mut all = world.query::<(&Creature, &Den, &mut Stance, &mut Mind)>();
            for (id, _, mut stance, mut mind) in all
                .iter_mut(&mut world)
                .filter(|(_, den, ..)| den.pack == 0)
            {
                let n = id.0 as usize - 1;
                (stance.foot[0], stance.foot[2]) =
                    (DEN[0] + n as f32 * 0.3 - 0.3, DEN[1] + from[n]);
                mind.from = DEN;
                mind.begin(Does::Hunt);
            }
            let (mut bitten, mut begun) = ([0; 3], HashSet::new());
            for _ in 0..TICK_HZ * 40 {
                let was: HashMap<u32, Spot> = all
                    .iter(&world)
                    .map(|(id, _, stance, _)| (id.0, stance.spot()))
                    .collect();
                let them = |_| vec![(ME, [DEN[0], DEN[1] + 6.0])];
                for (_, bite) in run_at((&mut world, &mut schedule), DT * 1.5, None, them) {
                    bitten[bite.by as usize - 1] += 1;
                }
                let woods = world.resource::<Woods>();
                for (id, _, _, mind) in all.iter(&world) {
                    if mind.way.is_empty() {
                        continue;
                    }
                    // The first way begins where it stood; of others the begin may be past.
                    let first = begun.insert(id.0);
                    let mut at = if first { was[&id.0] } else { mind.way[0] };
                    for &p in &mind.way {
                        let [a, b] = [at, p].map(|[x, z]| [x, 0.0, z]);
                        assert!(!woods.walls(a, b), "{id:?}: {at:?} to {p:?}");
                        at = p;
                    }
                }
            }
            assert!(
                begun.len() == 3 && bitten.iter().all(|&n| n > 0),
                "{begun:?} {bitten:?}"
            );
        }
    }

    #[test]
    fn a_pack_looks_for_no_more_than_two_ways_in_a_tick() {
        let (mut world, mut schedule) = valley();
        let wall = Solid {
            x: DEN[0],
            z: DEN[1] + 8.0,
            yaw: 0.0,
            w: 20.0,
            d: 1.0,
            r: 0.0,
            wall: None,
        };
        world.insert_resource(Woods::new(vec![wall]));
        let mut all = world.query::<(&Den, &mut Stance, &mut Mind)>();
        for (den, mut stance, mut mind) in all.iter_mut(&mut world) {
            if den.pack == 0 {
                (stance.foot[0], stance.foot[2]) = (DEN[0] + den.place, DEN[1]);
                mind.from = DEN;
                mind.begin(Does::Hunt);
            }
        }
        let mut known = || {
            let them = |_| vec![(ME, [DEN[0], DEN[1] + 12.0])];
            run_at((&mut world, &mut schedule), DT * 1.5, None, them);
            let mut all = world.query::<(&Den, &Mind)>();
            all.iter(&world)
                .filter(|(den, mind)| den.pack == 0 && !mind.way.is_empty())
                .count()
        };
        assert_eq!((known(), known()), (2, 3));
    }

    #[test]
    fn a_wolf_goes_for_the_nearer_of_two() {
        let mut v = valley();
        let bites = run(&mut v, 12.0, |_| {
            vec![(ME, along(DEN, 0.6, 30.0)), (ALLY, along(DEN, 0.6, 5.0))]
        });
        assert!(!bites.is_empty() && bites.iter().all(|(_, b)| b.who == ALLY));
    }

    #[test]
    fn a_pack_goes_home_past_its_leash_and_is_whole_again() {
        let mut v = valley();
        run(&mut v, 4.0, |_| vec![(ME, along(DEN, 0.6, 6.0))]);
        for (mut h, mut m) in v.0.query::<(&mut Health, &mut Mind)>().iter_mut(&mut v.0) {
            assert!(strike((&mut h, &mut m), Some(ME), 20.0, true));
        }
        run(&mut v, 60.0, |_| vec![(ME, along(DEN, 0.6, 70.0))]);
        for (_, s, _, health) in pack(&mut v.0) {
            assert!(apart(s.spot(), DEN) < WANDERS + 2.0, "{s:?}");
            assert_eq!(health, HP);
        }
    }

    #[test]
    fn the_dead_lie_still_until_nobody_is_by() {
        let mut v = valley();
        let near = |_| vec![(ME, along(DEN, 0.6, 6.0))];
        run(&mut v, 1.0, near);
        for (mut h, mut m) in v.0.query::<(&mut Health, &mut Mind)>().iter_mut(&mut v.0) {
            strike((&mut h, &mut m), Some(ME), 999.0, true);
            assert!(!strike((&mut h, &mut m), Some(ME), 1.0, true));
        }
        let was = pack(&mut v.0);
        assert!(run(&mut v, LIES + 5.0, near).is_empty());
        assert_eq!(pack(&mut v.0), was);
        run(&mut v, 1.0, |_| vec![]);
        assert!(pack(&mut v.0).iter().all(|w| w.3 == HP));
    }

    #[test]
    fn a_wolf_loses_its_tail_alive_and_the_rest_only_dead_until_another_comes() {
        let mut v = valley();
        let near = |_| vec![(ME, along(DEN, 0.6, 6.0))];
        run(&mut v, 1.0, near);
        let head = CUTS & !TAIL;
        assert!(!sever(&mut v.0, 1, DEN, 70.0, head));
        assert!(!sever(&mut v.0, 1, [500.0, 500.0], 70.0, TAIL));
        assert!(sever(&mut v.0, 1, DEN, 70.0, TAIL | head));
        assert_eq!(maimed(&v.0), [("wolf 1".into(), TAIL, false)]);
        for (mut h, mut m) in v.0.query::<(&mut Health, &mut Mind)>().iter_mut(&mut v.0) {
            strike((&mut h, &mut m), Some(ME), 999.0, true);
        }
        assert!(sever(&mut v.0, 1, DEN, 70.0, u32::MAX));
        assert_eq!(maimed(&v.0), [("wolf 1".into(), CUTS, true)]);
        run(&mut v, LIES + 5.0, |_| vec![]);
        assert!(maimed(&v.0).is_empty());
        assert_eq!(v.0.resource::<Foes>().changed, ["wolf 1"]);
    }

    #[test]
    fn a_wolf_is_skinned_once_and_only_dead_by_who_is_at_it() {
        let mut v = valley();
        let at = pack(&mut v.0)[0].1.spot();
        assert!(!skin(&mut v.0, 1, at));
        let slay = |v: &mut (World, Schedule)| {
            for (mut h, mut m) in v.0.query::<(&mut Health, &mut Mind)>().iter_mut(&mut v.0) {
                strike((&mut h, &mut m), Some(ME), 999.0, true);
            }
        };
        slay(&mut v);
        assert!(!skin(&mut v.0, 1, [500.0, 500.0]));
        assert!(!skin(&mut v.0, 999, at));
        assert!(skin(&mut v.0, 1, at));
        assert!(!skin(&mut v.0, 1, at));
        run(&mut v, LIES + 5.0, |_| vec![]);
        slay(&mut v);
        let at = pack(&mut v.0)[0].1.spot();
        assert!(skin(&mut v.0, 1, at));
    }

    #[test]
    fn no_wolf_goes_through_a_tree() {
        let mut v = valley();
        for i in 0..600 {
            let a = i as f32 * 0.01;
            run(&mut v, DT * 3.0, |_| vec![(ME, along(DEN, a, 12.0))]);
            let all = pack(&mut v.0);
            let woods = v.0.resource::<Woods>();
            for (id, s, ..) in all {
                assert!(woods.room(s.spot()) > 0.1, "{id} {s:?}");
            }
        }
    }
}
