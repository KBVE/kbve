//! What a body nobody steers does next, decided in one place.
//!
//! Every such body carries a [`Conduct`]: what it may do, as bits, and what it
//! is doing, as a [`Goal`]. One system, [`decide`], sets every goal each tick
//! off what [`crate::near`] answered and the body's own ranges -- a creature
//! struck or let go of in `beasts` has its goal written there, after -- and [`act`]
//! carries them out. A goal changing is a field written, never a
//! component put on or taken off, so a body that turns from its beat to a
//! fight and back moves no table and queues no command.
//!
//! A kind of body is a [`Conduct`] filled in at its spawn -- a scout, a
//! trooper, a companion in either stance -- and owes no system of its own for
//! choosing.

pub mod act;
pub mod muster;

use bevy::ecs::entity::EntityHashMap;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use mmorpg_net::Health;
use mmorpg_net::dim2::{Beast, Downed, Driven, Position, Soldier, Surfaced, open_to_blows};

use crate::band::InBand;
use crate::bear::{Bearing, BorneBy};
use crate::combat::{Landed, Levels};
use crate::labour::Spurned;
use crate::near::{NearSet, Seek, Sought};
use crate::session::Fallen;
use crate::spells::Gathering;
use rareicon_world::stance::{Call, Stance, party};

/// What a body may take up, a bit each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Can(u16);

impl Can {
    /// Go for a creature hostile to the realm.
    pub const FIGHT: Can = Can(1);
    /// Go to a band-mate on the ground, which gets it up.
    pub const TEND: Can = Can(1 << 1);
    /// Answer a fight as a companion does, by
    /// [`rareicon_world::stance::Stance::answers`]: its band's, the realm's
    /// beside it, or a creature's set on it, whatever its [`Style`] would
    /// take on by itself.
    pub const ASSIST: Can = Can(1 << 2);

    /// Nothing at all.
    pub const fn empty() -> Can {
        Can(0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn union(self, other: Can) -> Can {
        Can(self.0 | other.0)
    }

    pub const fn without(self, other: Can) -> Can {
        Can(self.0 & !other.0)
    }

    pub const fn contains(self, other: Can) -> bool {
        self.0 & other.0 == other.0
    }
}

/// What a body is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Goal {
    /// Nothing of [`Conduct`]'s: its own walk, work or beat has it.
    #[default]
    Idle,
    /// Fighting this creature.
    Fight(Entity),
    /// Going to this band-mate on the ground.
    Tend(Entity),
    /// Carrying this band-mate clear; `bear` walks it.
    Carry(Entity),
    /// Making for this spot, its band losing.
    FallBack(Vec2),
    /// Going to this door for what it has spent; see `upkeep`.
    Visit(Vec2),
    /// Ordered to this spot, its beat walking it, and taking up nothing on
    /// the way; see [`Conduct::march`].
    March(Vec2),
}

/// Whom a body is set against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    /// The realm's: a creature hostile to it is its foe.
    #[default]
    Realm,
    /// A wild creature's: whoever of the realm it notices is its prey, judged
    /// from where it stands by its row's own reach.
    Wild,
}

/// What a body of the realm needs to carry its goals out itself; a wild
/// creature has its own way of going about a fight and needs none of it.
#[derive(Component, Clone, Copy, Debug, Default)]
#[require(act::Swung, crate::route::Headway, Spurned)]
pub struct Acts;

/// How a body goes about a fight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// Closes on its quarry and strikes.
    #[default]
    Close,
    /// Keeps its place and strikes only what comes within arm's reach.
    Hold,
    /// Comes within a wand's reach of its quarry, no nearer, and looses its
    /// wand at it; closes and strikes as [`Style::Close`] once its mana runs
    /// out.
    Cast,
}

impl Style {
    /// Whether it goes after its quarry rather than keeping its place.
    pub fn closes(self) -> bool {
        matches!(self, Style::Close | Style::Cast)
    }
}

/// The ground a body keeps watch over: a creature in it already at somebody
/// of the realm is answered by it from anywhere within `responds`, not only
/// once it comes near.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ward {
    pub area: Rect,
    pub responds: f32,
}

/// The creatures at somebody of the realm this tick, and where they are:
/// what a [`Ward`] answers. Few at a time, so read whole by every warded body.
#[derive(Resource, Default)]
pub struct Menaces {
    /// Each, and where it stands.
    at: Vec<(Entity, Vec2)>,
    /// Each, by whom it is at and that body's band.
    on: EntityHashMap<(Entity, Option<Entity>)>,
    /// Each band's fights: the creature, the band-mate in it with it, and
    /// where that one stands. What [`Can::ASSIST`] answers.
    frays: EntityHashMap<Vec<(Entity, Entity, Vec2)>>,
    /// When a creature and a body of the realm last traded a blow, by the
    /// two of them: a player's swing is a moment, and its party would only
    /// ever see the fight between swings without it.
    traded: HashMap<(Entity, Entity), f32>,
    /// How many of the realm are at each creature.
    pressed: EntityHashMap<u8>,
    /// Each creature somebody of the realm is fighting, and where that one
    /// stands: what a body that casts comes to, so the watch's magi fire
    /// behind its scouts rather than waiting to be bitten.
    fought: Vec<(Entity, Vec2)>,
    /// Each creature a villager saw or a watch sighted, and where: what
    /// the watch's scouts come to before it is at anybody.
    sighted: Vec<(Entity, Vec2)>,
    /// Every fight of the realm, whoever's: the creature, the body of the
    /// realm in it, and where that one stands. What a companion comes to
    /// beside its party; a squad's fight was its own, and a party stood and
    /// watched one a few tiles off.
    brawls: Vec<(Entity, Entity, Vec2)>,
}

/// How many of the realm at one creature are enough: past it, one with a
/// choice goes for another, so a pack is not left on one villager while the
/// whole watch stands round the first slime.
pub const MOBBED: u8 = 4;

impl Menaces {
    /// Whether `creature` is at `who` or at somebody of `band`.
    fn presses(&self, creature: Entity, who: Entity, band: Option<Entity>) -> bool {
        self.on
            .get(&creature)
            .is_some_and(|(at, theirs)| *at == who || (band.is_some() && *theirs == band))
    }
}

/// A body's choices and its ranges, all in world pixels.
///
/// `post` is where it belongs -- a scout's place on its beat, a trooper's
/// landing, a companion's place in the line -- and is kept current by
/// whatever walks the body there.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(Seek, Sought, crate::navigate::Navigating)]
pub struct Conduct {
    pub can: Can,
    pub goal: Goal,
    pub side: Side,
    pub style: Style,
    /// How near a foe has to come to it to be taken on.
    pub notice: f32,
    /// Where it belongs.
    pub post: Vec2,
    /// How far from its post a foe may be and still be taken on.
    pub leash: f32,
    /// How far, instead, for a foe that is on one of its band.
    pub answers: f32,
    /// How much further than that a fight already taken up is kept.
    pub lets_go: f32,
    /// What it keeps watch over, if anything.
    pub ward: Option<Ward>,
    /// Whether its fight is a band-mate's that it left its place for.
    pub helping: bool,
    /// Seconds left of standing where a fight ended before its post moves
    /// on: the next foe is told apart for an answer a tick or two after a
    /// kill, and a scout's post walked on with its beat in that gap left the
    /// rest of a pack behind it.
    pub breather: f32,
    /// The pace of the march it keeps its place in, if it is in one.
    pub in_step: Option<f32>,
}

/// Seconds a body stands where its fight ended, for [`Conduct::breather`].
pub const BREATHER: f32 = 1.0;

impl Conduct {
    /// A body that fights in `style`, taking on foes within `notice` of
    /// itself and `leash` of its post.
    pub fn fighter(style: Style, notice: f32, post: Vec2, leash: f32) -> Self {
        Conduct {
            can: Can::FIGHT.union(Can::TEND),
            goal: Goal::Idle,
            side: Side::Realm,
            style,
            notice,
            post,
            leash,
            answers: leash,
            lets_go: 0.0,
            ward: None,
            helping: false,
            breather: 0.0,
            in_step: None,
        }
    }

    /// Whether it is about anything of its own rather than its walk or work.
    pub fn engaged(&self) -> bool {
        self.goal != Goal::Idle
    }

    /// Whether its goal walks it, so nothing else should: a chase, a
    /// band-mate gone to or carried; not a fight held in place.
    pub fn walks_itself(&self) -> bool {
        match self.goal {
            Goal::Idle | Goal::March(_) => false,
            Goal::Fight(_) => self.style.closes() || self.helping,
            Goal::Tend(_) | Goal::Carry(_) | Goal::FallBack(_) | Goal::Visit(_) => true,
        }
    }

    /// Ordered to `spot` this moment, out of whatever it is about. Its post
    /// goes with it, or what it may take on once there is measured from the
    /// ground it left.
    pub fn march(&mut self, spot: Vec2) {
        self.post = spot;
        self.goal = Goal::March(spot);
        self.breather = 0.0;
        self.in_step = None;
    }

    /// A wild creature fighting by `fighter`'s rule: noticing within its
    /// aggro, holding on out to its leash, both from where it stands, and
    /// kept to the ground round `home`; see [`STRAYS`]. Willing at once only
    /// if it strikes first.
    pub fn wild(fighter: &rareicon_world::fight::Fighter, home: Vec2) -> Self {
        Conduct {
            can: match fighter.first_strike {
                true => Can::FIGHT,
                false => Can::empty(),
            },
            goal: Goal::Idle,
            side: Side::Wild,
            style: match fighter.chase {
                Some(_) => Style::Close,
                None => Style::Hold,
            },
            notice: fighter.aggro,
            post: home,
            leash: fighter.leash,
            answers: fighter.aggro,
            lets_go: 0.0,
            ward: None,
            helping: false,
            breather: 0.0,
            in_step: None,
        }
    }

    /// How far to ask after a foe: as far as one could be and still pass, its
    /// notice taken down to `dusk` of itself after dark.
    fn looks(&self, at: Vec2, dusk: f32) -> f32 {
        match self.style {
            Style::Hold => rareicon_world::sheet::GUARD_REACH,
            Style::Close | Style::Cast => {
                (self.notice * dusk).min(self.leash.max(self.answers) + at.distance(self.post))
            }
        }
    }
}

/// How far a band-mate on the ground may be for a body to go to it, in world
/// pixels: ten tiles.
pub const TENDS_WITHIN: f32 = 160.0;

/// How many of its leashes from home a wild creature holds on to a fight
/// out to; a fresh one it takes up only within one. Past it it lets go and
/// its wander takes it home.
pub const STRAYS: f32 = 2.0;

/// World units within which a foe given up on is fought all the same: as
/// near as a blow reaches, and a step more.
const AT_GRIPS: f32 = rareicon_world::sheet::GUARD_REACH * 2.0;

pub struct ConductPlugin;

impl Plugin for ConductPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Menaces>()
            .add_message::<crate::tools::Struck>()
            .add_systems(
                FixedUpdate,
                (
                    muster::muster,
                    blows,
                    menaces,
                    decide,
                    act::act,
                    crate::lungs::draw_breath,
                )
                    .chain()
                    .after(NearSet)
                    .in_set(crate::navigate::NavSet::Decide),
            );
    }
}

/// What deciding reads of a body.
type Deciding = (
    Entity,
    &'static mut Conduct,
    &'static mut Seek,
    &'static Sought,
    &'static Position,
    Option<&'static InBand>,
    Option<&'static Spurned>,
    Out,
    Option<&'static Bearing>,
    (
        Option<&'static Gathering>,
        Option<&'static crate::session::Home>,
        Option<&'static crate::upkeep::Bound>,
        Option<&'static Soldier>,
        &'static crate::route::Headway,
    ),
);

/// Whether a body is out of everything: fallen, down, steered, asleep or
/// slain.
type Out = (
    Has<Fallen>,
    Has<Downed>,
    Has<Driven>,
    Has<mmorpg_net::dim2::Asleep>,
    Has<crate::beasts::Slain>,
);

/// A band-mate as going to it weighs it.
type Lying = (
    &'static Position,
    &'static Health,
    Option<&'static InBand>,
    Has<Downed>,
    Has<BorneBy>,
);

/// A creature as a fight weighs it.
type Quarry = (
    &'static Beast,
    &'static Position,
    &'static Health,
    Has<Surfaced>,
);

/// Every blow traded between a creature and somebody of the realm, kept for
/// as long as a companion stays on its guard after one.
pub fn blows(
    time: Res<Time<Fixed>>,
    mut landed: MessageReader<Landed>,
    mut menaces: ResMut<Menaces>,
    creatures: Query<(), With<Beast>>,
    prey: Query<(), crate::beasts::Quarry>,
) {
    let now = time.elapsed_secs();
    for blow in landed.read() {
        let (from, on) = (blow.from, blow.on);
        let traded = match (creatures.contains(from), creatures.contains(on)) {
            (false, true) if prey.contains(from) => (on, from),
            (true, false) if prey.contains(on) => (from, on),
            _ => continue,
        };
        menaces.traded.insert(traded, now);
    }
    menaces
        .traded
        .retain(|_, at| now - *at <= party().stands_down);
}

/// Every creature at somebody of the realm, from its own goal, and every
/// band's fights, from its bodies' goals and the blows they traded.
pub fn menaces(
    mut menaces: ResMut<Menaces>,
    creatures: Query<(Entity, &Conduct, &Position, Option<&InBand>)>,
    prey: Query<(&Position, Option<&InBand>), crate::beasts::Quarry>,
    minions: Query<(Entity, &crate::minions::Shoving, &Position)>,
    alarms: Option<Res<crate::villagers::Alarms>>,
) {
    let menaces = &mut *menaces;
    menaces.at.clear();
    menaces.fought.clear();
    menaces.sighted.clear();
    if let Some(alarms) = alarms {
        menaces.sighted.extend_from_slice(&alarms.0);
    }
    menaces.on.clear();
    menaces.pressed.clear();
    menaces.brawls.clear();
    for frays in menaces.frays.values_mut() {
        frays.clear();
    }
    let mut fray = |band: Option<&InBand>, creature: Entity, mate: Entity, there: Vec2| {
        if let Some(band) = band {
            menaces
                .frays
                .entry(band.0)
                .or_default()
                .push((creature, mate, there));
        }
    };
    for (who, conduct, at, band) in &creatures {
        match (conduct.side, conduct.goal) {
            (Side::Wild, Goal::Fight(them)) => {
                if let Ok((there, theirs)) = prey.get(them) {
                    menaces.at.push((who, at.0));
                    menaces.on.insert(who, (them, theirs.map(|band| band.0)));
                    menaces.brawls.push((who, them, there.0));
                    fray(theirs, who, them, there.0);
                }
            }
            (Side::Realm, Goal::Fight(them)) => {
                let on = menaces.pressed.entry(them).or_default();
                *on = on.saturating_add(1);
                menaces.fought.push((them, at.0));
                menaces.brawls.push((them, who, at.0));
                fray(band, them, who, at.0);
            }
            _ => {}
        }
    }
    // A player's minions are at a creature as much as the watch is: left out,
    // the whole watch still piled on to one a caster's minions were at.
    for (minion, shoving, at) in &minions {
        if let Some(them) = shoving.quarry() {
            let on = menaces.pressed.entry(them).or_default();
            *on = on.saturating_add(1);
            menaces.fought.push((them, at.0));
            menaces.brawls.push((them, minion, at.0));
        }
    }
    for (creature, them) in menaces.traded.keys() {
        if let Ok((there, band)) = prey.get(*them) {
            fray(band, *creature, *them, there.0);
        }
    }
    menaces.frays.retain(|_, frays| !frays.is_empty());
}

/// Every body's goal for this tick, and what it asks of [`crate::near`] for
/// the next.
#[allow(clippy::too_many_arguments)]
pub fn decide(
    time: Res<Time<Fixed>>,
    hours: Option<Res<crate::hours::Hours>>,
    mut bodies: Query<Deciding, Without<crate::dormant::Dormant>>,
    quarry: Query<Quarry>,
    soldiers: Query<(&Position, &Health, &Soldier)>,
    prey: Query<(&Position, &Health, Has<Downed>), crate::beasts::Quarry>,
    lying: Query<Lying>,
    musters: Query<&muster::Muster>,
    hearts: Query<&rareicon_world::heart::Heart>,
    packs: Query<&crate::beasts::InPack>,
    players: Query<(), With<mmorpg_net::PlayerId>>,
    menaces: Option<Res<Menaces>>,
    levels: Levels,
    sky: Option<Res<mmorpg_net::dim2::Sky>>,
    mut claimed: Local<EntityHashMap<u8>>,
) {
    let now = time.elapsed_secs();
    let step = time.delta_secs();
    let hour = hours.map_or_else(Default::default, |hours| hours.0);
    // How far anybody notices, after dark and in a fog: one share for the tick,
    // so every ask is cut alike.
    let weather = mmorpg_net::dim2::Sky::over(sky.as_deref(), hour);
    let dusk = rareicon_world::rule::sight_share(hour.clock())
        * rareicon_world::weather::sight_share_at(weather, hour);
    // How many are at each creature, kept up as each body chooses rather than
    // read from last tick's choices alone: a squad choosing on one tick all
    // saw the first slime as free and all took it.
    claimed.clear();
    if let Some(menaces) = menaces.as_ref() {
        claimed.extend(menaces.pressed.iter().map(|(them, on)| (*them, *on)));
    }
    for (
        who,
        mut conduct,
        mut seek,
        sought,
        at,
        band,
        spurned,
        (fallen, downed, driven, asleep, slain),
        bearing,
        (gathering, home, bound, soldier, headway),
    ) in &mut bodies
    {
        let steered = driven && soldier.is_none();
        let up = !(fallen || downed || steered || asleep || slain);
        if conduct.side == Side::Wild {
            // A broken creature's flight is `beasts::brawl`'s.
            let hearted = packs.get(who).map_or(who, |pack| pack.0);
            if hearts.get(hearted).is_ok_and(|heart| heart.broken()) {
                continue;
            }
            let hunts = up && conduct.can.contains(Can::FIGHT);
            // Measured as a bite reaches, height and all. Never one already on
            // the ground while somebody upright is about; and only so far from
            // home: led off by a walking player it was led anywhere, into a
            // town or out past where it is kept stocked.
            let from_home = at.0.distance(conduct.post);
            let fair = |them: Entity, keeping: bool| {
                prey.get(them).is_ok_and(|(there, health, down)| {
                    let away = levels.apart(who, at.0, them, there.0);
                    let (within, ranges) = match keeping {
                        true => (conduct.leash, conduct.leash * STRAYS),
                        false => (conduct.notice * dusk, conduct.leash),
                    };
                    !health.is_dead()
                        && !down
                        && away <= within
                        && from_home <= ranges
                        && levels.fight(who, at.0, them, there.0)
                })
            };
            let goal = match conduct.goal {
                Goal::Fight(them) if hunts && fair(them, true) => Goal::Fight(them),
                _ if hunts => sought
                    .prey
                    .map(|(them, _)| them)
                    .filter(|them| fair(*them, false))
                    .map_or(Goal::Idle, Goal::Fight),
                _ => Goal::Idle,
            };
            if conduct.goal != goal {
                conduct.goal = goal;
            }
            if hunts {
                seek.prey(conduct.notice * dusk);
            }
            continue;
        }
        // A heal is stood still for; a wand's shard leaves as it is asked.
        let healing = gathering.is_some_and(|gathering| !gathering.loosed());
        // An order holds until it is walked; one that can get no further
        // stands and fights where it is, or it would be cut down marching.
        let marching = match conduct.goal {
            Goal::March(spot)
                if at.0.distance(spot) > rareicon_world::sheet::GUARD_REACH
                    && headway.gave_up_on().is_none() =>
            {
                Some(spot)
            }
            _ => None,
        };
        let free = up && bearing.is_none() && !healing && marching.is_none();
        let fights = free && conduct.can.contains(Can::FIGHT);
        let tends = free && conduct.can.contains(Can::TEND) && band.is_some();
        // Where `them` is, if it is a foe it could fight at all: alive, up,
        // on its level and not given up on -- unless it has come to it: one
        // it could not get round to once stood biting it for half a minute
        // with no answer.
        let open = |them: Entity| {
            let (there, health, foe) = match soldier.zip(soldiers.get(them).ok()) {
                Some((mine, (there, health, theirs))) => (there, health, mine.side != theirs.side),
                None => {
                    let (beast, there, health, surfaced) = quarry.get(them).ok()?;
                    let foe = beast.npc.is_realms_enemy() && open_to_blows(beast.npc, surfaced);
                    (there, health, foe)
                }
            };
            let at_grips = there.0.distance(at.0) <= AT_GRIPS;
            let open = !health.is_dead()
                && foe
                && levels.fight(who, at.0, them, there.0)
                && (at_grips || !spurned.is_some_and(|spurned| spurned.shuns(them, now)));
            open.then_some(there.0)
        };
        // Whether a foe at `there` is in what it keeps watch over.
        let warded = |there: Vec2, keeping: bool| {
            conduct.ward.is_some_and(|ward| {
                let slack = if keeping { conduct.lets_go } else { 0.0 };
                ward.area.inflate(slack).contains(there)
                    && (keeping || there.distance(at.0) <= ward.responds)
            })
        };
        // Whether `them` is a foe it may take on, or keep, from where it is.
        let fair = |them: Entity, keeping: bool| {
            let Some(there) = open(them) else {
                return false;
            };
            if keeping && conduct.style.closes() && warded(there, true) {
                return true;
            }
            let there = Position(there);
            let off_post = there.0.distance(conduct.post);
            let slack = if keeping { conduct.lets_go } else { 0.0 };
            match conduct.style {
                Style::Hold => there.0.distance(at.0) <= rareicon_world::sheet::GUARD_REACH,
                Style::Close | Style::Cast => {
                    (keeping || there.0.distance(at.0) <= conduct.notice * dusk)
                        && (off_post <= conduct.leash + slack
                            || (off_post <= conduct.answers + slack
                                && menaces.as_ref().is_some_and(|menaces| {
                                    menaces.presses(them, who, band.map(|band| band.0))
                                })))
                }
            }
        };
        // Whether `mate` is one of its band on the ground, nobody carrying it,
        // near enough and on its level to go to.
        let down = |mate: Entity, keeping: bool| {
            let Ok((there, health, theirs, downed, borne)) = lying.get(mate) else {
                return false;
            };
            let within = if keeping {
                TENDS_WITHIN * 1.5
            } else {
                TENDS_WITHIN
            };
            downed
                && !borne
                && !health.is_dead()
                && theirs.map(|theirs| theirs.0) == band.map(|band| band.0)
                && there.0.distance(at.0) <= within
                && levels.fight(who, at.0, mate, there.0)
        };
        // A companion answers by its stance's rule rather than its ranges.
        let stance = (fights && conduct.can.contains(Can::ASSIST)).then_some(match conduct.style {
            Style::Hold => Stance::Defensive,
            Style::Close | Style::Cast => Stance::Aggressive,
        });
        // Every fight that might call it, by the creature, where the fight
        // stands and who has the creature. Never a fight that is only its
        // own, or two helping each other would hold one past both leashes;
        // a creature set on it is another thing, and is answered.
        let calls = || {
            let menaces = menaces.as_deref();
            let frays = band
                .zip(menaces)
                .and_then(|(band, menaces)| menaces.frays.get(&band.0))
                .into_iter()
                .flatten()
                .filter(|(_, mate, _)| *mate != who)
                .map(|(them, mate, there)| {
                    let call = match players.contains(*mate) {
                        true => Call::Leader(*there),
                        false => Call::Beside(*there),
                    };
                    (*them, *there, call)
                });
            let on_it = menaces
                .into_iter()
                .flat_map(|menaces| &menaces.on)
                .filter(|(_, (on, _))| *on == who)
                .map(|(them, _)| (*them, at.0, Call::OnIt));
            let beside = menaces
                .into_iter()
                .flat_map(|menaces| &menaces.brawls)
                .filter(|(_, body, there)| {
                    *body != who && there.distance(at.0) <= party().assists_within + conduct.lets_go
                })
                .map(|(them, _, there)| (*them, *there, Call::Beside(*there)));
            frays.chain(on_it).chain(beside)
        };
        // Whether a companion answers `them` for any of what calls it.
        let answered = |stance: Stance, them: Entity, keeping: bool| {
            open(them).is_some_and(|there| {
                let answers = |call| stance.answers(at.0, conduct.post, there, call, keeping);
                answers(Call::Passing) || calls().any(|(foe, _, call)| foe == them && answers(call))
            })
        };
        let fair = |them: Entity, keeping: bool| match stance {
            Some(stance) => answered(stance, them, keeping),
            None => fair(them, keeping),
        };
        let fighting = match conduct.goal {
            Goal::Fight(them) if fights && fair(them, true) => Some(them),
            _ => None,
        };
        let mobbed = |them: Entity| claimed.get(&them).is_some_and(|on| *on >= MOBBED);
        // The foe of the nearest fight that calls it, one not already mobbed
        // before one that is.
        let assisting = || {
            let stance = stance?;
            calls()
                .filter(|(them, _, call)| {
                    open(*them).is_some_and(|there| {
                        stance.answers(at.0, conduct.post, there, *call, false)
                    })
                })
                .min_by(|one, other| {
                    mobbed(one.0)
                        .cmp(&mobbed(other.0))
                        .then(
                            one.1
                                .distance_squared(at.0)
                                .total_cmp(&other.1.distance_squared(at.0)),
                        )
                        .then(one.0.to_bits().cmp(&other.0.to_bits()))
                })
                .map(|(them, ..)| them)
        };
        // A foe at arm's reach is fought before anybody is gone to.
        let at_grips = fighting.filter(|them| {
            open(*them)
                .is_some_and(|there| there.distance(at.0) <= rareicon_world::sheet::GUARD_REACH)
        });
        let tending = match conduct.goal {
            Goal::Tend(mate) if tends && down(mate, true) => Some(mate),
            _ => sought
                .downed_mate
                .map(|(mate, _)| mate)
                .filter(|mate| tends && down(*mate, false)),
        };
        // The nearest creature at somebody in what it keeps watch over, or,
        // for one that casts, that somebody of the realm is fighting there: asked
        // only of a body with nothing nearer to hand, and weighed by where it
        // is before what it is, since every warded body reads every menace.
        let answering = || {
            if !(fights && conduct.ward.is_some() && conduct.style.closes()) {
                return None;
            }
            let nearer = |one: &&(Entity, Vec2), other: &&(Entity, Vec2)| {
                mobbed(one.0)
                    .cmp(&mobbed(other.0))
                    .then(
                        one.1
                            .distance_squared(at.0)
                            .total_cmp(&other.1.distance_squared(at.0)),
                    )
                    .then(one.0.to_bits().cmp(&other.0.to_bits()))
            };
            let casts = conduct.style == Style::Cast;
            let all = || {
                menaces
                    .iter()
                    .flat_map(|menaces| {
                        let fought = menaces.fought.iter().filter(move |_| casts);
                        menaces.at.iter().chain(fought).chain(&menaces.sighted)
                    })
                    .filter(|(_, there)| warded(*there, false))
            };
            let nearest = all().min_by(nearer)?;
            match open(nearest.0) {
                Some(_) => Some(nearest.0),
                None => all()
                    .filter(|(them, _)| open(*them).is_some())
                    .min_by(nearer)
                    .map(|(them, _)| *them),
            }
        };
        // Its band losing, it makes for home rather than take anything up.
        let home = home.map_or(conduct.post, |home| home.0);
        let retreating = band
            .and_then(|band| musters.get(band.0).ok())
            .is_some_and(|muster| muster.falling_back)
            && at.0.distance(home) > rareicon_world::sheet::GUARD_REACH;
        let borne = bearing.and_then(|bearing| bearing.iter().next());
        let goal = match (up, borne, marching) {
            (false, ..) => Goal::Idle,
            (true, Some(borne), _) => Goal::Carry(borne),
            (true, None, Some(spot)) => Goal::March(spot),
            (true, None, None) if free && retreating => Goal::FallBack(home),
            (true, None, None) => at_grips
                .map(Goal::Fight)
                .or(tending.map(Goal::Tend))
                .or(fighting.map(Goal::Fight))
                .or_else(|| assisting().map(Goal::Fight))
                .or_else(|| answering().map(Goal::Fight))
                .or_else(|| {
                    fights
                        .then_some(sought.foe)
                        .flatten()
                        .map(|(them, _)| them)
                        .filter(|them| fair(*them, false))
                        .map(Goal::Fight)
                })
                .or(bound.map(|bound| Goal::Visit(bound.spot.at)))
                .unwrap_or(Goal::Idle),
        };
        // Once come to a fight out of the line it stays out for the rest of
        // it, or the line pulls it back between blows.
        let helping = match goal {
            Goal::Fight(them) => {
                conduct.style == Style::Hold
                    && ((conduct.helping && conduct.goal == goal)
                        || quarry.get(them).is_ok_and(|(_, there, ..)| {
                            Stance::Defensive.leaves_the_line(at.0, there.0)
                        }))
            }
            _ => false,
        };
        if matches!(conduct.goal, Goal::Fight(_)) && goal == Goal::Idle {
            conduct.breather = BREATHER;
        } else if conduct.breather > 0.0 {
            conduct.breather = (conduct.breather - step).max(0.0);
        }
        if conduct.goal != goal {
            if let Goal::Fight(was) = conduct.goal
                && let Some(on) = claimed.get_mut(&was)
            {
                *on = on.saturating_sub(1);
            }
            if let Goal::Fight(them) = goal {
                let on = claimed.entry(them).or_default();
                *on = on.saturating_add(1);
            }
        }
        if conduct.goal != goal || conduct.helping != helping {
            conduct.goal = goal;
            conduct.helping = helping;
        }
        if fights {
            seek.foe(conduct.looks(at.0, dusk));
        }
        if tends {
            seek.downed_mate(TENDS_WITHIN);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::band::BandPlugin;
    use mmorpg_net::dim2::{Storey, Velocity};
    use rareicon_world::downed::LIFT_REACH;

    /// Goals left as a test set them.
    #[derive(Resource)]
    struct SetByHand;

    fn field() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, BandPlugin, crate::near::NearPlugin))
            .init_resource::<crate::ground::Ground>()
            .init_resource::<crate::hours::Hours>()
            .init_resource::<crate::route::Routes>()
            .add_message::<crate::combat::Landed>()
            .add_message::<crate::tools::Struck>()
            .init_resource::<Menaces>()
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(
                FixedUpdate,
                (
                    blows,
                    menaces,
                    decide.run_if(not(resource_exists::<SetByHand>)),
                    act::act,
                )
                    .chain()
                    .after(NearSet)
                    .in_set(crate::navigate::NavSet::Decide),
            );
        app.world_mut().resource_mut::<crate::near::Near>().waits = true;
        app
    }

    /// Open level ground by the spawn, dry and clear of the roads, with room
    /// either side for a fight: looked for, as the ground is the drainage's.
    fn open_ground() -> Vec2 {
        use rareicon_world::height::{height, walkable};
        (0..64)
            .map(|k| Vec2::new(200.0 + (k % 8) as f32 * 96.0, 120.0 + (k / 8) as f32 * 96.0))
            .find(|at| {
                let start = rareicon_world::world_to_tile(*at);
                (-11..=11).all(|x| {
                    (-3..=3).all(|y| {
                        let tile = start + IVec2::new(x, y);
                        walkable(tile)
                            && height(tile) == height(start)
                            && !rareicon_world::terrain::is_water(tile)
                            && rareicon_world::settle::road_at(tile.as_vec2() + 0.5) <= 0.0
                    })
                })
            })
            .expect("no open ground by the spawn")
    }

    fn tick(app: &mut App, ticks: usize) {
        for _ in 0..ticks {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
            app.world_mut().run_schedule(FixedUpdate);
            app.world_mut().flush();
        }
    }

    fn body(app: &mut App, band: Entity, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                Conduct::fighter(Style::Close, 128.0, at, 240.0),
                Acts,
                InBand(band),
                Position(at),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
                Health::full(100),
            ))
            .id()
    }

    /// A band-mate on the ground within reach of going to is gone to, and
    /// the body stops once it could lift it.
    #[test]
    fn a_body_goes_to_a_band_mate_on_the_ground() {
        let mut app = field();
        let band = app.world_mut().spawn_empty().id();
        let here = open_ground();
        let tender = body(&mut app, band, here);
        let mate = body(&mut app, band, here + Vec2::new(80.0, 0.0));
        app.world_mut()
            .entity_mut(mate)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        tick(&mut app, 3);
        assert_eq!(
            app.world().get::<Conduct>(tender).unwrap().goal,
            Goal::Tend(mate)
        );
        tick(&mut app, 90);
        let at = app.world().get::<Position>(tender).unwrap().0;
        assert!(
            at.distance(here + Vec2::new(80.0, 0.0)) <= LIFT_REACH,
            "it stopped {} off",
            at.distance(here + Vec2::new(80.0, 0.0))
        );
    }

    /// A companion as `labour` arms one: holding its place in the line.
    fn ally(app: &mut App, owner: u64, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                mmorpg_net::dim2::Companion {
                    owner: mmorpg_net::PlayerId(owner),
                    slot: 1,
                },
                Conduct {
                    can: Can::FIGHT.union(Can::TEND).union(Can::ASSIST),
                    style: Style::Hold,
                    notice: f32::INFINITY,
                    answers: party().answers_to,
                    lets_go: party().lets_go,
                    ..Conduct::fighter(Style::Hold, 0.0, at, party().joins_in)
                },
                Acts,
                Position(at),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
                Health::full(100),
            ))
            .id()
    }

    fn goblin(app: &mut App, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                Beast {
                    npc: rareicon_world::sheet::NpcId::of("goblin"),
                    born: IVec2::ZERO,
                    brood: 0,
                },
                Position(at),
                Storey::GROUND,
                Health::full(100),
            ))
            .id()
    }

    /// A creature's conduct set on `victim`, holding on to it out to
    /// further than the test walks.
    fn set_on(app: &mut App, creature: Entity, victim: Entity) {
        let at = app.world().get::<Position>(creature).unwrap().0;
        app.world_mut().entity_mut(creature).insert(Conduct {
            goal: Goal::Fight(victim),
            side: Side::Wild,
            ..Conduct::fighter(Style::Close, 0.0, at, party().assists_within * 2.0)
        });
    }

    fn goal(app: &App, who: Entity) -> Goal {
        app.world().get::<Conduct>(who).unwrap().goal
    }

    /// A blow lands where the clip draws the blade through, not on the tick
    /// the swing begins; a foe stepped well off by then is missed.
    #[test]
    fn a_blow_is_seen_coming_and_can_be_stepped_out_of() {
        let swung = |app: &App, who: Entity| {
            app.world()
                .get::<mmorpg_net::dim2::Gnashed>(who)
                .is_some_and(|gnashed| gnashed.count > 0)
        };
        let blows = |app: &App, who: Entity| {
            let messages = app.world().resource::<Messages<crate::combat::Landed>>();
            messages
                .get_cursor()
                .read(messages)
                .filter(|blow| blow.from == who)
                .count()
        };
        let here = Vec2::new(200.0, 120.0);
        for steps_off in [false, true] {
            let mut app = field();
            let band = app.world_mut().spawn_empty().id();
            let guard = body(&mut app, band, here);
            let foe = goblin(&mut app, here + Vec2::new(16.0, 0.0));
            let mut ticks = 0;
            while !swung(&app, guard) {
                tick(&mut app, 1);
                ticks += 1;
                assert!(ticks < 30, "it never swung");
            }
            assert_eq!(blows(&app, guard), 0, "it landed as it began");
            if steps_off {
                app.world_mut().get_mut::<Position>(foe).unwrap().0 =
                    here + Vec2::new(rareicon_world::sheet::GUARD_REACH * 3.0, 0.0);
            }
            let mut landed = 0;
            for _ in 0..(rareicon_world::fight::SWING_LANDS * 30.0) as usize + 2 {
                tick(&mut app, 1);
                landed += blows(&app, guard);
            }
            match steps_off {
                false => assert!(landed > 0, "the blow never landed"),
                true => assert_eq!(landed, 0, "a blow stepped out of landed"),
            }
        }
    }

    /// Steel across a rim is stopped for a body's blow as for a player's
    /// swing, and the same blow on level ground lands. Begun beside its foe
    /// and the two set either side of the rim as it winds up, since across
    /// one a body walks round rather than swinging.
    #[test]
    fn a_blow_across_a_rim_is_stopped_and_on_level_ground_lands() {
        let gap = rareicon_world::sheet::GUARD_REACH;
        for across_a_rim in [false, true] {
            let (from, on) = crate::combat::a_blow_apart(gap, across_a_rim);
            let mut app = field();
            app.insert_resource(SetByHand);
            let band = app.world_mut().spawn_empty().id();
            let guard = body(&mut app, band, from);
            let foe = goblin(&mut app, from + Vec2::new(0.0, 1.0));
            app.world_mut().get_mut::<Conduct>(guard).unwrap().goal = Goal::Fight(foe);
            let mut ticks = 0;
            while app
                .world()
                .get::<mmorpg_net::dim2::Gnashed>(guard)
                .is_none_or(|gnashed| gnashed.count == 0)
            {
                tick(&mut app, 1);
                ticks += 1;
                assert!(ticks < 30, "it never swung");
            }
            app.world_mut().get_mut::<Position>(guard).unwrap().0 = from;
            app.world_mut().get_mut::<Position>(foe).unwrap().0 = on;
            tick(
                &mut app,
                (rareicon_world::fight::SWING_LANDS * 30.0) as usize + 2,
            );
            let messages = app.world().resource::<Messages<crate::combat::Landed>>();
            let landed = messages
                .get_cursor()
                .read(messages)
                .filter(|blow| blow.from == guard)
                .count();
            match across_a_rim {
                false => assert!(landed > 0, "a blow on level ground never landed"),
                true => assert_eq!(landed, 0, "a blow landed across a rim"),
            }
        }
    }

    /// A foe in reach across a rim is gone round to, not swung at from the
    /// lip: from just over a tile off, nearer than a body stops short of one.
    #[test]
    fn a_guard_goes_round_a_rim_to_a_foe_across_it() {
        let (from, on) = crate::combat::a_rim_with_a_way_round(
            rareicon_world::TILE_SIZE as f32 + 1.0,
            |from, on| rareicon_world::route::budget(from, on, &rareicon_world::route::Unknown),
            rareicon_world::route::Walker::Folk,
        );
        let mut app = field();
        app.add_plugins(crate::route::RoutePlugin);
        let band = app.world_mut().spawn_empty().id();
        let guard = body(&mut app, band, from);
        let foe = goblin(&mut app, on);
        crate::route::routed_for(&mut app, 90);
        assert_eq!(goal(&app, guard), Goal::Fight(foe), "it let go of its foe");
        let at = app.world().get::<Position>(guard).unwrap().0;
        assert!(
            at.distance(from) > 16.0,
            "it stood at the rim, {} from where it began",
            at.distance(from)
        );
    }

    /// A scout pays for a blow as a player does: five in the pool is five
    /// swung and no sixth, and a body out of wind walks to its next fight.
    #[test]
    fn a_scout_swings_what_it_has_wind_for_and_then_walks() {
        use crate::lungs::Lungs;
        use mmorpg_net::dim2::{Gnashed, Planted, SWING_COST, WALK_SPEED};
        let mut app = field();
        let band = app.world_mut().spawn_empty().id();
        let here = Vec2::new(200.0, 120.0);
        let scout = body(&mut app, band, here);
        app.world_mut()
            .entity_mut(scout)
            .insert(Lungs(mmorpg_net::Energy {
                current: SWING_COST * 5,
                max: 1200,
            }));
        let foe = goblin(&mut app, here + Vec2::new(16.0, 0.0));
        let every = (rareicon_world::sheet::GUARD_EVERY * 30.0) as usize + 2;
        for _ in 0..every * 8 {
            tick(&mut app, 1);
            app.world_mut().entity_mut(scout).remove::<Planted>();
        }
        let swung = app
            .world()
            .get::<Gnashed>(scout)
            .map_or(0, |gnashed| gnashed.count);
        assert_eq!(swung, 5, "swung past its wind");
        assert_eq!(app.world().get::<Lungs>(scout).unwrap().current, 0);

        let far = here + Vec2::new(70.0, 0.0);
        app.world_mut().get_mut::<Position>(foe).unwrap().0 = far;
        tick(&mut app, 8);
        let pace = app.world().get::<Velocity>(scout).unwrap().0.length();
        assert_eq!(pace, WALK_SPEED, "it ran on an empty pool");
    }

    /// A body nobody steers wears the sword it lands its blows with as a
    /// player does, and the last it has in it breaks it out of the hand.
    #[test]
    fn a_guards_sword_wears_by_the_blows_it_lands_and_breaks() {
        use crate::tools::tests::{nearly_through, uses_left};
        use rareicon_world::items::{Garb, Slot, WOODEN, WOODEN_SWORD, Wardrobe};
        let mut app = field();
        app.init_resource::<crate::stow::Beds>()
            .add_plugins(crate::tools::ToolPlugin);
        let band = app.world_mut().spawn_empty().id();
        let here = Vec2::new(200.0, 120.0);
        let guard = body(&mut app, band, here);
        let sword = nearly_through(Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN), 2);
        app.world_mut()
            .entity_mut(guard)
            .insert(mmorpg_net::dim2::Wearing(Wardrobe::of(vec![sword])));
        goblin(&mut app, here + Vec2::new(16.0, 0.0));
        let held = |app: &App| {
            app.world()
                .get::<mmorpg_net::dim2::Wearing>(guard)
                .unwrap()
                .0
                .get(Slot::Sword)
                .map(uses_left)
        };
        let mut seen = vec![held(&app)];
        for _ in 0..300 {
            tick(&mut app, 1);
            app.world_mut()
                .entity_mut(guard)
                .remove::<mmorpg_net::dim2::Planted>();
            app.world_mut().run_schedule(Update);
            let now = held(&app);
            if seen.last() != Some(&now) {
                seen.push(now);
            }
            if now.is_none() {
                break;
            }
        }
        assert_eq!(seen, vec![Some(2), Some(1), None]);
    }

    fn soldier(app: &mut App, side: u8, at: Vec2) -> Entity {
        let band = app.world_mut().spawn_empty().id();
        let who = body(app, band, at);
        app.world_mut()
            .entity_mut(who)
            .insert(Soldier { side, squad: 0 });
        who
    }

    #[test]
    fn soldiers_of_two_sides_fight() {
        let mut app = field();
        app.add_systems(FixedUpdate, crate::combat::land.after(act::act));
        let here = Vec2::new(200.0, 120.0);
        let ours = soldier(&mut app, 0, here);
        let theirs = soldier(&mut app, 1, here + Vec2::new(16.0, 0.0));
        tick(&mut app, 3);
        assert_eq!(goal(&app, ours), Goal::Fight(theirs));
        assert_eq!(goal(&app, theirs), Goal::Fight(ours));
        tick(&mut app, 60);
        let health = |who| app.world().get::<Health>(who).unwrap();
        assert!(health(ours).current < health(ours).max, "ours took no blow");
        assert!(
            health(theirs).current < health(theirs).max,
            "theirs took no blow"
        );
    }

    #[test]
    fn soldiers_of_one_side_leave_each_other_alone() {
        let mut app = field();
        let here = Vec2::new(200.0, 120.0);
        let one = soldier(&mut app, 0, here);
        let other = soldier(&mut app, 0, here + Vec2::new(16.0, 0.0));
        tick(&mut app, 5);
        assert_eq!(goal(&app, one), Goal::Idle);
        assert_eq!(goal(&app, other), Goal::Idle);
    }

    #[test]
    fn the_watch_takes_no_soldier_for_a_foe() {
        let mut app = field();
        let here = Vec2::new(200.0, 120.0);
        let band = app.world_mut().spawn_empty().id();
        let guard = body(&mut app, band, here);
        soldier(&mut app, 1, here + Vec2::new(16.0, 0.0));
        tick(&mut app, 5);
        assert_eq!(goal(&app, guard), Goal::Idle);
    }

    #[test]
    fn a_soldier_still_fights_a_creature() {
        let mut app = field();
        let here = Vec2::new(200.0, 120.0);
        let one = soldier(&mut app, 0, here);
        let foe = goblin(&mut app, here + Vec2::new(16.0, 0.0));
        tick(&mut app, 3);
        assert_eq!(goal(&app, one), Goal::Fight(foe));
    }

    /// A body whose foe falls takes a breather where it fought.
    #[test]
    fn a_kill_is_followed_by_a_breather() {
        let mut app = field();
        let band = app.world_mut().spawn_empty().id();
        let here = Vec2::new(200.0, 120.0);
        let guard = body(&mut app, band, here);
        let foe = goblin(&mut app, here + Vec2::new(16.0, 0.0));
        tick(&mut app, 3);
        assert_eq!(goal(&app, guard), Goal::Fight(foe));
        app.world_mut().get_mut::<Health>(foe).unwrap().current = 0;
        tick(&mut app, 3);
        let conduct = app.world().get::<Conduct>(guard).unwrap();
        assert_eq!(conduct.goal, Goal::Idle);
        assert!(conduct.breather > 0.0, "no breather after the kill");
    }

    /// A goblin given up on that comes up to bite is fought all the same.
    #[test]
    fn a_foe_given_up_on_is_answered_at_arms_reach() {
        let mut app = field();
        let band = app.world_mut().spawn_empty().id();
        let here = Vec2::new(200.0, 120.0);
        let guard = body(&mut app, band, here);
        let foe = goblin(&mut app, here + Vec2::new(16.0, 0.0));
        let mut spurned = crate::labour::Spurned::default();
        spurned.spurn(foe, 0.0);
        app.world_mut().entity_mut(guard).insert(spurned);
        tick(&mut app, 3);
        assert_eq!(goal(&app, guard), Goal::Fight(foe), "bitten with no answer");
    }

    /// A goblin its owner struck is one a companion standing in the line
    /// goes for, though it is at nobody.
    #[test]
    fn a_companion_joins_the_fight_its_owner_starts() {
        let mut app = field();
        let here = open_ground();
        let player = app
            .world_mut()
            .spawn((
                mmorpg_net::PlayerId(1),
                Position(here),
                Storey::GROUND,
                Health::full(100),
            ))
            .id();
        let ally = ally(&mut app, 1, here + Vec2::new(-40.0, 0.0));
        let foe = goblin(&mut app, here + Vec2::new(20.0, 0.0));
        tick(&mut app, 3);
        assert_eq!(
            goal(&app, ally),
            Goal::Idle,
            "it went for a goblin at nobody"
        );
        app.world_mut().write_message(crate::combat::Landed {
            from: player,
            on: foe,
            hurt: 1,
            venom: None,
            bleed: None,
        });
        tick(&mut app, 3);
        assert_eq!(
            goal(&app, ally),
            Goal::Fight(foe),
            "it left its owner to it"
        );
    }

    /// A goblin at one companion brings the other to it, out of its place
    /// in the line.
    #[test]
    fn a_companion_comes_to_another_set_upon() {
        let mut app = field();
        let here = open_ground();
        app.world_mut().spawn((
            mmorpg_net::PlayerId(1),
            Position(here),
            Storey::GROUND,
            Health::full(100),
        ));
        let set_upon = ally(&mut app, 1, here + Vec2::new(60.0, 0.0));
        let helper = ally(&mut app, 1, here + Vec2::new(-20.0, 0.0));
        let foe = goblin(&mut app, here + Vec2::new(70.0, 0.0));
        set_on(&mut app, foe, set_upon);
        tick(&mut app, 3);
        assert_eq!(
            goal(&app, helper),
            Goal::Fight(foe),
            "it left the other to it"
        );
        let before = app
            .world()
            .get::<Position>(helper)
            .unwrap()
            .0
            .distance(here + Vec2::new(70.0, 0.0));
        tick(&mut app, 30);
        let after = app
            .world()
            .get::<Position>(helper)
            .unwrap()
            .0
            .distance(here + Vec2::new(70.0, 0.0));
        assert!(after < before, "it held its place {after} off");
    }

    /// One of the party in a fight further off than a companion comes to
    /// is left to it.
    #[test]
    fn a_fight_far_off_is_left_be() {
        let mut app = field();
        let here = open_ground();
        app.world_mut().spawn((
            mmorpg_net::PlayerId(1),
            Position(here),
            Storey::GROUND,
            Health::full(100),
        ));
        let far = here + Vec2::new(party().assists_within + 40.0, 0.0);
        let set_upon = ally(&mut app, 1, far);
        let helper = ally(&mut app, 1, here);
        let foe = goblin(&mut app, far + Vec2::new(10.0, 0.0));
        set_on(&mut app, foe, set_upon);
        tick(&mut app, 3);
        assert_eq!(goal(&app, helper), Goal::Idle);
    }

    /// The player the companions of [`ally`] follow, standing at `here`.
    fn owner(app: &mut App, here: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                mmorpg_net::PlayerId(1),
                Position(here),
                Storey::GROUND,
                Health::full(100),
            ))
            .id()
    }

    /// A goblin at a town's scout a few tiles off brings a companion to it,
    /// though nobody of its party is in the fight.
    #[test]
    fn a_companion_comes_to_a_scout_set_upon_beside_it() {
        let mut app = field();
        let here = open_ground();
        owner(&mut app, here);
        let helper = ally(&mut app, 1, here);
        let town = app.world_mut().spawn_empty().id();
        let scout = body(&mut app, town, here + Vec2::new(80.0, 0.0));
        let foe = goblin(&mut app, here + Vec2::new(96.0, 0.0));
        tick(&mut app, 3);
        assert_eq!(goal(&app, scout), Goal::Fight(foe));
        tick(&mut app, 1);
        assert_eq!(goal(&app, helper), Goal::Fight(foe), "it watched");
    }

    /// The same foe at the same distance is taken up on a clear day and not in
    /// a fog.
    #[test]
    fn a_foe_is_noticed_from_less_far_in_a_fog() {
        use rareicon_world::weather::{Sky, Weather};
        let notices = |sky: Sky| {
            let mut app = field();
            app.insert_resource(mmorpg_net::dim2::Sky(sky));
            let here = open_ground();
            let town = app.world_mut().spawn_empty().id();
            let scout = body(&mut app, town, here);
            let foe = goblin(&mut app, here + Vec2::new(100.0, 0.0));
            tick(&mut app, 3);
            goal(&app, scout) == Goal::Fight(foe)
        };
        assert!(
            notices(Sky::Held(Weather::Clear)),
            "not even on a clear day"
        );
        assert!(!notices(Sky::Held(Weather::Fog)), "seen through the fog");
    }

    /// The same foe at the same distance is taken up at noon and not at
    /// midnight.
    #[test]
    fn a_foe_is_noticed_from_less_far_after_dark() {
        use rareicon_world::weather::{Sky, Weather};
        let notices = |days: f64| {
            let mut app = field();
            app.insert_resource(mmorpg_net::dim2::Sky(Sky::Held(Weather::Clear)))
                .insert_resource(crate::hours::Hours(rareicon_world::WorldTime::from_days(
                    days,
                )));
            let here = open_ground();
            let town = app.world_mut().spawn_empty().id();
            let scout = body(&mut app, town, here);
            let foe = goblin(&mut app, here + Vec2::new(100.0, 0.0));
            tick(&mut app, 3);
            goal(&app, scout) == Goal::Fight(foe)
        };
        assert!(notices(3.5), "not even at noon");
        assert!(!notices(3.0), "seen in the dark of midnight");
    }

    /// A creature notices prey as a scout notices a foe: the same slime and
    /// body at the same distance is taken up at a clear noon, and neither at
    /// midnight nor in a fog.
    #[test]
    fn a_creature_notices_prey_from_less_far_after_dark_and_in_a_fog() {
        use rareicon_world::rule::Rule;
        use rareicon_world::weather::{Sky, Weather};
        let npc = rareicon_world::sheet::NpcId::of("demonic-slime");
        let fighter = npc.fighter().unwrap();
        let apart = 100.0;
        assert!(apart < fighter.aggro);
        assert!(apart > fighter.aggro * Rule::Night.share().less);
        assert!(apart > fighter.aggro * Rule::Fog.share().less);
        let takes_up = |days: f64, weather: Weather| {
            let mut app = field();
            app.insert_resource(mmorpg_net::dim2::Sky(Sky::Held(weather)))
                .insert_resource(crate::hours::Hours(rareicon_world::WorldTime::from_days(
                    days,
                )));
            let here = open_ground();
            let slime = app
                .world_mut()
                .spawn((
                    Beast {
                        npc,
                        born: IVec2::ZERO,
                        brood: 0,
                    },
                    Conduct::wild(&fighter, here),
                    Acts,
                    Position(here),
                    Velocity(Vec2::ZERO),
                    Storey::GROUND,
                    Health::full(100),
                ))
                .id();
            let prey = app
                .world_mut()
                .spawn((
                    mmorpg_net::PlayerId(1),
                    Position(here + Vec2::new(apart, 0.0)),
                    Storey::GROUND,
                    Health::full(100),
                ))
                .id();
            tick(&mut app, 4);
            let asked = app.world().get::<Seek>(slime).unwrap().prey;
            (goal(&app, slime) == Goal::Fight(prey), asked)
        };
        // Both the ask and the taking up are cut, so each is checked alone.
        let close = |asked: f32, share: f32| (asked - fighter.aggro * share).abs() < 1e-3;
        let (noon, asked) = takes_up(3.5, Weather::Clear);
        assert!(noon && close(asked, 1.0), "not even at a clear noon");
        let (midnight, asked) = takes_up(3.0, Weather::Clear);
        assert!(!midnight, "taken up at midnight");
        assert!(
            close(asked, Rule::Night.share().less),
            "asked {asked} at midnight"
        );
        let (fog, asked) = takes_up(3.5, Weather::Fog);
        assert!(!fog, "taken up through the fog");
        assert!(
            close(asked, Rule::Fog.share().less),
            "asked {asked} in a fog"
        );
    }

    /// A scout's fight further off than a companion comes to is left to it.
    #[test]
    fn a_fight_past_assists_within_of_the_party_is_left_be() {
        let mut app = field();
        let here = open_ground();
        owner(&mut app, here);
        let helper = ally(&mut app, 1, here);
        let town = app.world_mut().spawn_empty().id();
        let far = here + Vec2::new(party().assists_within + 40.0, 0.0);
        let scout = body(&mut app, town, far);
        let foe = goblin(&mut app, far + Vec2::new(10.0, 0.0));
        tick(&mut app, 3);
        assert_eq!(goal(&app, scout), Goal::Fight(foe));
        tick(&mut app, 1);
        assert_eq!(goal(&app, helper), Goal::Idle);
    }

    /// A goblin its owner shot from further than a companion answers of its
    /// own place is closed on all the same, while it is riled at the owner.
    #[test]
    fn a_companion_closes_on_what_its_owner_shoots_from_afar() {
        let mut app = field();
        let here = open_ground();
        let player = owner(&mut app, here);
        let ally = ally(&mut app, 1, here + Vec2::new(-20.0, 0.0));
        let afar = here + Vec2::new(party().answers_to + 30.0, 0.0);
        let foe = goblin(&mut app, afar);
        app.world_mut().write_message(crate::combat::Landed {
            from: player,
            on: foe,
            hurt: 1,
            venom: None,
            bleed: None,
        });
        set_on(&mut app, foe, player);
        tick(&mut app, 3);
        assert_eq!(
            goal(&app, ally),
            Goal::Fight(foe),
            "it left its owner to it"
        );
        let off = |app: &App| {
            let foe = app.world().get::<Position>(foe).unwrap().0;
            app.world().get::<Position>(ally).unwrap().0.distance(foe)
        };
        let before = off(&app);
        tick(&mut app, 30);
        assert!(off(&app) < before, "it held its place {} off", off(&app));
    }

    /// A creature that bites from further than a companion's arm reaches, as
    /// a worm does, is answered by a defender it is set on rather than
    /// stood under.
    #[test]
    fn a_defender_answers_a_worm_biting_it_from_beyond_guard_reach() {
        let mut app = field();
        let here = open_ground();
        owner(&mut app, here);
        let ally = ally(&mut app, 1, here + Vec2::new(-20.0, 0.0));
        let worm_bites = rareicon_world::sheet::GUARD_REACH + 4.0;
        let foe = goblin(&mut app, here + Vec2::new(-20.0 + worm_bites, 0.0));
        set_on(&mut app, foe, ally);
        tick(&mut app, 3);
        assert_eq!(
            goal(&app, ally),
            Goal::Fight(foe),
            "it stood and was bitten"
        );
        assert!(
            app.world().get::<Conduct>(ally).unwrap().helping,
            "it means to strike from where it stands"
        );
    }

    /// A companion come to another's fight keeps it when the goblin turns
    /// from the other to it, rather than drop back to the line and be bitten.
    #[test]
    fn a_helper_keeps_the_fight_when_the_beast_turns_on_it() {
        let mut app = field();
        let here = open_ground();
        owner(&mut app, here);
        let set_upon = ally(&mut app, 1, here + Vec2::new(60.0, 0.0));
        let helper = ally(&mut app, 1, here + Vec2::new(-20.0, 0.0));
        let foe = goblin(&mut app, here + Vec2::new(70.0, 0.0));
        set_on(&mut app, foe, set_upon);
        tick(&mut app, 3);
        assert_eq!(goal(&app, helper), Goal::Fight(foe));
        app.world_mut().get_mut::<Position>(set_upon).unwrap().0 = here + Vec2::splat(4000.0);
        let near = app.world().get::<Position>(helper).unwrap().0 + Vec2::new(60.0, 0.0);
        app.world_mut().get_mut::<Position>(foe).unwrap().0 = near;
        app.world_mut().get_mut::<Conduct>(foe).unwrap().goal = Goal::Fight(helper);
        tick(&mut app, 3);
        assert_eq!(goal(&app, set_upon), Goal::Idle, "the other is still in it");
        assert_eq!(
            goal(&app, helper),
            Goal::Fight(foe),
            "it went back to the line"
        );
    }

    /// Four sent at one goblin from one side ring it rather than stand in a
    /// heap on that side, each in reach, and a blow from every side.
    #[test]
    fn a_squad_rings_its_quarry() {
        let mut app = field();
        app.add_systems(
            FixedUpdate,
            mmorpg_net::dim2::unplant.after(crate::navigate::NavSet::Decide),
        );
        let band = app.world_mut().spawn_empty().id();
        let here = open_ground();
        let foe = goblin(&mut app, here);
        app.world_mut().entity_mut(foe).insert(Health::full(60_000));
        let squad: Vec<Entity> = (0..4)
            .map(|n| body(&mut app, band, here + Vec2::new(70.0, n as f32 * 6.0 - 9.0)))
            .collect();
        tick(&mut app, 150);
        let stood: Vec<Vec2> = squad
            .iter()
            .map(|scout| app.world().get::<Position>(*scout).unwrap().0)
            .collect();
        for (scout, at) in squad.iter().zip(&stood) {
            assert_eq!(goal(&app, *scout), Goal::Fight(foe));
            assert!(
                at.distance(here) <= rareicon_world::sheet::GUARD_REACH,
                "one stood {} off",
                at.distance(here)
            );
        }
        let behind = stood.iter().filter(|at| at.x < here.x).count();
        assert!(behind >= 2, "nobody went round: {stood:?}");
        for (n, one) in stood.iter().enumerate() {
            for other in &stood[n + 1..] {
                assert!(
                    one.distance(*other) > crate::crowd::APART,
                    "in a heap: {stood:?}"
                );
            }
        }
    }

    /// One of the watch with a wand, at a goblin from afar.
    fn magus(app: &mut App, band: Entity, at: Vec2, mana: u16) -> Entity {
        use rareicon_world::items::{Garb, Slot, WAND, WOODEN, Wardrobe};
        let who = body(app, band, at);
        app.world_mut().entity_mut(who).insert((
            Conduct::fighter(Style::Cast, 160.0, at, 240.0),
            mmorpg_net::dim2::Wearing(Wardrobe::of(vec![Garb::new(Slot::Sword, WAND, WOODEN)])),
            mmorpg_net::Mana {
                current: mana,
                max: 1000,
            },
        ));
        who
    }

    fn a_casting_field() -> App {
        let mut app = field();
        app.add_systems(
            FixedUpdate,
            mmorpg_net::dim2::unplant.after(crate::navigate::NavSet::Decide),
        );
        app
    }

    /// A mage comes no nearer a goblin than a shard needs, and looses at it
    /// for its mana; one the goblin comes up on steps back from it.
    #[test]
    fn a_mage_casts_from_afar() {
        let mut app = a_casting_field();
        let band = app.world_mut().spawn_empty().id();
        let here = open_ground();
        let foe = goblin(&mut app, here);
        app.world_mut().entity_mut(foe).insert(Health::full(60_000));
        let far = magus(&mut app, band, here + Vec2::new(-150.0, 0.0), 1000);
        let near = magus(&mut app, band, here + Vec2::new(0.0, 20.0), 1000);
        tick(&mut app, 120);
        for mage in [far, near] {
            assert_eq!(goal(&app, mage), Goal::Fight(foe));
            let off = app.world().get::<Position>(mage).unwrap().0.distance(here);
            assert!(
                (act::KEEPS_OFF..=act::CASTS_FROM).contains(&off),
                "it stood {off} off"
            );
            assert!(
                app.world().get::<mmorpg_net::Mana>(mage).unwrap().current < 1000,
                "it never cast"
            );
        }
    }

    /// A goblin come within arm's reach of a mage meets a frost nova, for
    /// three shards' mana; one kept at a wand's reach meets a single shard.
    #[test]
    fn a_mage_novas_what_comes_too_near() {
        let mut app = a_casting_field();
        let band = app.world_mut().spawn_empty().id();
        let here = Vec2::new(200.0, 120.0);
        let foe = goblin(&mut app, here);
        app.world_mut().entity_mut(foe).insert(Health::full(60_000));
        let near = magus(&mut app, band, here + Vec2::new(0.0, 20.0), 1000);
        let far = magus(&mut app, band, here + Vec2::new(-110.0, 0.0), 1000);
        let mut burst = None;
        for _ in 0..30 {
            tick(&mut app, 1);
            if burst.is_none() {
                burst = app.world().get::<crate::spells::Burst>(near).copied();
            }
        }
        let burst = burst.expect("the mage never loosed a nova");
        assert_eq!(burst.count, act::NOVA_SHARDS);
        let shard = rareicon_world::spells::Spell::IceShard.draws() as u16;
        assert_eq!(
            app.world().get::<mmorpg_net::Mana>(near).unwrap().current,
            1000 - 3 * shard
        );
        assert!(app.world().get::<crate::spells::Burst>(far).is_none());
        assert_eq!(
            app.world().get::<mmorpg_net::Mana>(far).unwrap().current,
            1000 - shard
        );
    }

    /// Out of mana, a mage closes and strikes like anybody.
    #[test]
    fn a_mage_out_of_mana_closes_in() {
        let mut app = a_casting_field();
        let band = app.world_mut().spawn_empty().id();
        let here = open_ground();
        let foe = goblin(&mut app, here);
        let mage = magus(&mut app, band, here + Vec2::new(100.0, 0.0), 0);
        tick(&mut app, 90);
        let off = app.world().get::<Position>(mage).unwrap().0.distance(here);
        assert_eq!(goal(&app, mage), Goal::Fight(foe));
        assert!(
            off <= rareicon_world::sheet::GUARD_REACH,
            "it stood {off} off"
        );
    }

    /// A mage below a height, a goblin up on it within a shard's reach: the
    /// lip is in the way of every shard, so none is loosed.
    #[test]
    fn a_mage_below_a_lip_with_no_line_closes_rather_than_casts() {
        use rareicon_world::height::{height, walkable};
        use rareicon_world::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * TILE_SIZE as f32;
        let span = CHUNK_TILES as i32;
        let (low, high) = (0..64)
            .find_map(|n| {
                let chunk = ChunkCoord(IVec2::new(n % 8, n / 8) * 3);
                rareicon_world::work_out_levels(chunk);
                (0..span * span).find_map(|k| {
                    let tile = chunk.origin_tile() + IVec2::new(k % span, k / span);
                    [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y]
                        .into_iter()
                        .map(|way| tile + way * 6)
                        .find(|up| {
                            walkable(tile)
                                && walkable(*up)
                                && height(*up) > height(tile)
                                && !rareicon_world::terrain::is_water(tile)
                        })
                        .map(|up| (centre(tile), centre(up)))
                })
            })
            .expect("no height near the origin with ground below it");
        assert!(rareicon_world::spells::breaks(low, low, high));
        let mut app = a_casting_field();
        let band = app.world_mut().spawn_empty().id();
        let foe = goblin(&mut app, high);
        app.world_mut().entity_mut(foe).insert(Health::full(60_000));
        let mage = magus(&mut app, band, low, 1000);
        tick(&mut app, 60);
        assert_eq!(goal(&app, mage), Goal::Fight(foe));
        assert_eq!(
            app.world().get::<mmorpg_net::Mana>(mage).unwrap().current,
            1000,
            "it spent mana into the face of the height"
        );
    }

    /// Nobody of another band is gone to.
    #[test]
    fn a_stranger_on_the_ground_is_left_be() {
        let mut app = field();
        let ours = app.world_mut().spawn_empty().id();
        let theirs = app.world_mut().spawn_empty().id();
        let here = Vec2::new(200.0, 200.0);
        let tender = body(&mut app, ours, here);
        let stranger = body(&mut app, theirs, here + Vec2::new(40.0, 0.0));
        app.world_mut()
            .entity_mut(stranger)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        tick(&mut app, 5);
        assert_eq!(app.world().get::<Conduct>(tender).unwrap().goal, Goal::Idle);
    }

    #[test]
    fn the_player_feeds_a_band_s_heart_and_is_never_steered_by_its_break() {
        use rareicon_world::heart::Heart;
        let mut app = field();
        app.add_systems(FixedUpdate, muster::muster.before(decide));
        let home = open_ground();
        let away = home + Vec2::new(120.0, 0.0);
        let player = app
            .world_mut()
            .spawn((
                mmorpg_net::PlayerId(1),
                mmorpg_net::dim2::Driven,
                Conduct::fighter(Style::Close, 128.0, home, 240.0),
                Acts,
                Position(away),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
                Health::full(100),
            ))
            .id();
        let mate = ally(&mut app, 1, home);
        app.world_mut().get_mut::<Position>(mate).unwrap().0 = away + Vec2::new(0.0, 30.0);
        tick(&mut app, 3);
        let band = app.world().get::<InBand>(player).unwrap().0;
        assert_eq!(app.world().get::<InBand>(mate).unwrap().0, band);
        let left = |app: &App| app.world().get::<Heart>(band).unwrap().left();
        assert_eq!(left(&app), 1.0);

        let now = rareicon_world::WorldTime::default();
        app.world_mut().entity_mut(player).insert(Downed::at(now));
        tick(&mut app, 1);
        assert!(left(&app) < 1.0, "the player went down and cost no heart");
        app.world_mut().entity_mut(player).remove::<Downed>();

        for _ in 0..200 {
            if app.world().get::<Heart>(band).unwrap().broken() {
                break;
            }
            app.world_mut()
                .get_mut::<Heart>(band)
                .unwrap()
                .struck_behind();
        }
        tick(&mut app, 1);
        assert!(
            app.world()
                .get::<muster::Muster>(band)
                .unwrap()
                .falling_back
        );
        assert_eq!(goal(&app, mate), Goal::FallBack(home), "the band held");
        assert!(
            !matches!(goal(&app, player), Goal::FallBack(_)),
            "the break took the player's keys"
        );
    }
}
