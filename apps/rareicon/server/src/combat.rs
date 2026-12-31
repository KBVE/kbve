//! Who hit whom, and for how much. A strike rides in the per-tick input, a
//! swing being held down the way walking is; [`BETWEEN_SWINGS`] is what makes
//! that safe.
//!
//! Checked here: both alive, on one [`Level`], within [`SWING_REACH`] by this
//! process's positions, in the arc from where the striker saw its target
//! (`trail`), and past the struck body's [`Guard`]. The cost and the cadence
//! are `mmorpg_net::dim2::swing`'s, and who may be struck `open_to_players`'
//! and [`sheltered`]'s.

use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lightyear::input::native::prelude::ActionState;
use mmorpg_net::dim2::{Afflicted, Condition, Downed, Gnashed};
use mmorpg_net::dim2::{
    Beast, Cadence, Companion, Planted, PlayerInput, Position, Storey, Surfaced, Velocity, Wearing,
    blow_worth, open_to_blows, open_to_players, sheltered, swing_damage_with, swing_lands,
};
use mmorpg_net::{Health, PlayerId, TargetId};
use rareicon_world::fight::Guard;
use rareicon_world::sheet;
use rareicon_world::structures::Level;

/// Strikes arriving in the tick input, and what they take off.
pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Landed>()
            .add_message::<crate::tools::Struck>()
            .add_plugins(crate::trail::TrailPlugin)
            .add_observer(stand)
            .add_observer(burst)
            .add_systems(FixedPreUpdate, (level, mmorpg_net::dim2::unplant))
            // In `FixedUpdate` with the walking, and after it: a swing is
            // judged against where this tick's keys put both bodies, not
            // against where last tick's left them.
            .add_systems(
                FixedUpdate,
                (
                    mmorpg_net::dim2::swing::<()>,
                    throw,
                    afflict,
                    recover,
                    whet,
                    land,
                )
                    .chain()
                    .after(
                        mmorpg_net::dim2::walk::<
                            With<mmorpg_net::dim2::Driven>,
                            crate::ground::Footing<'static, 'static>,
                        >,
                    ),
            );
    }
}

/// Every body's [`Level`] for this tick, before anything chooses whom to
/// fight by it. Worked out for a body that moved or changed storey, and a
/// thirty-second of the rest: for every body every tick it was the dearest
/// thing the server did.
fn level(
    mut commands: Commands,
    hours: Option<Res<crate::hours::Hours>>,
    mut turn: Local<u32>,
    mut first: Local<FirstLevels>,
    mut bodies: Query<Levelled, Fights>,
) {
    let now = hours.map_or_else(Default::default, |hours| hours.0);
    *turn = turn.wrapping_add(1);
    if let Some(working) = first.0.as_mut()
        && let Some(done) = bevy::tasks::block_on(bevy::tasks::poll_once(working))
    {
        first.0 = None;
        for (body, level) in done {
            commands.entity(body).try_insert_if_new(level);
        }
    }
    let mut never = Vec::new();
    for (body, at, storey, level) in &mut bodies {
        let moved = at.is_changed() || storey.as_ref().is_some_and(Ref::is_changed);
        let due = body.index_u32() % RELEVELLED_EVERY == *turn % RELEVELLED_EVERY;
        let Some(mut level) = level else {
            never.push((body, at.0, storey.map(|storey| *storey)));
            continue;
        };
        if !moved && !due {
            continue;
        }
        level.set_if_neq(Level::of(at.0, storey.map(|storey| *storey), now));
    }
    if first.0.is_none() && !never.is_empty() {
        first.0 = Some(bevy_tasker::spawn(async move {
            never
                .into_iter()
                .map(|(body, at, storey)| (body, Level::of(at, storey, now)))
                .collect()
        }));
    }
}

/// Bodies never levelled before, being levelled on a worker: a region nobody
/// has asked about yet is a quarter of a second. A fight with one works its
/// level out itself, as [`Levels`] does.
#[derive(Default)]
struct FirstLevels(Option<bevy_tasker::SpawnedTask<Vec<(Entity, Level)>>>);

/// What levelling reads of a body, and whether either moved since it last did.
type Levelled = (
    Entity,
    Ref<'static, mmorpg_net::dim2::Position>,
    Option<Ref<'static, mmorpg_net::dim2::Storey>>,
    Option<&'static mut Level>,
);

/// Only what can fight or be fought, and is awake: a bolt, a cart or a
/// sleeping villager across the realm was levelled every time it moved.
type Fights = (With<Health>, Without<crate::dormant::Dormant>);

/// Ticks over which every body standing still is levelled again once.
const RELEVELLED_EVERY: u32 = 32;

/// What choosing whom to fight reads: every body's [`Level`], and for one
/// spawned since they were worked out, the hour to work its out by.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Levels<'w, 's> {
    hours: Option<Res<'w, crate::hours::Hours>>,
    levels: Query<'w, 's, &'static Level>,
    storeys: Query<'w, 's, &'static mmorpg_net::dim2::Storey>,
}

impl Levels<'_, '_> {
    /// Whether `one` at `at` and `other` at `there` are on one level for a
    /// fight.
    pub fn fight(&self, one: Entity, at: Vec2, other: Entity, there: Vec2) -> bool {
        self.of(one, at).fights(&self.of(other, there))
    }

    /// How far `one` at `at` and `other` at `there` are apart, height and all,
    /// by the storeys their levels hold rather than ones guessed off the
    /// ground under them.
    pub fn apart(&self, one: Entity, at: Vec2, other: Entity, there: Vec2) -> f32 {
        let (mine, theirs) = (self.of(one, at), self.of(other, there));
        let now = self
            .hours
            .as_ref()
            .map_or_else(Default::default, |hours| hours.0);
        rareicon_world::structures::apart_on(at, mine.storey, there, theirs.storey, now)
    }

    fn of(&self, who: Entity, at: Vec2) -> Level {
        match self.levels.get(who) {
            Ok(level) => *level,
            Err(_) => {
                let now = self
                    .hours
                    .as_ref()
                    .map_or_else(Default::default, |hours| hours.0);
                Level::of(at, self.storeys.get(who).ok().copied(), now)
            }
        }
    }
}

/// A blow that got through every check, waiting to be taken off: two systems,
/// as the second wants `&mut Health` and the first reads both bodies'.
#[derive(Message, Clone, Copy, Debug)]
pub struct Landed {
    /// Who swung. Carried although nothing reads it yet: a blow with no
    /// author is a blow nothing can answer.
    pub from: Entity,
    pub on: Entity,
    pub hurt: u16,
    /// The level of venom the blow carries, if any; see `rareicon_world::status`.
    pub venom: Option<u8>,
    /// And the bleed it opens, added to any already running.
    pub bleed: Option<u8>,
}

/// What deciding a swing needs of the body throwing it: who it is, what it
/// asked for, where it stands, and whether `dim2::swing` let it throw.
type Attacker = (
    Entity,
    &'static ActionState<PlayerInput>,
    &'static Position,
    &'static Cadence,
    Option<&'static Wearing>,
    (
        Option<&'static PlayerId>,
        Option<&'static crate::band::InBand>,
        Option<&'static lightyear::prelude::ControlledBy>,
        Option<&'static Sharpened>,
        Option<&'static Storey>,
    ),
);

/// Ticks either side of how late a striker saw its target that a swing is
/// judged at, for a round trip that is an estimate.
const REWOUND_SLACK: usize = 2;

/// A body as a swing at it is judged: who, where, whether it is refused
/// outright, whether it is a creature, its band, where it has stood, and on
/// what storey.
type Standing = (
    Entity,
    Vec2,
    bool,
    bool,
    Option<Entity>,
    Option<crate::trail::Trail>,
    Option<Storey>,
);

/// What a body has to have to be swung at: a name the wire knows it by, where
/// it stands, and something to lose.
type Struck = (
    Entity,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    Option<&'static Beast>,
    &'static Position,
    &'static Health,
    Has<Surfaced>,
    (
        Option<&'static crate::band::InBand>,
        Option<&'static crate::trail::Trail>,
        Option<&'static Storey>,
    ),
);

/// Reads the strike out of each body's input and decides whether it lands.
#[allow(clippy::too_many_arguments)]
fn throw(
    mut commands: Commands,
    mut landed: MessageWriter<Landed>,
    mut worn: MessageWriter<crate::tools::Struck>,
    now: Option<Res<mmorpg_net::dim2::Now>>,
    attackers: Query<Attacker>,
    targets: Query<Struck>,
    mut counted: Query<&mut Gnashed>,
    links: Query<&lightyear::prelude::PingManager>,
    mut fights: crate::payout::Fights,
) {
    if !attackers
        .iter()
        .any(|(_, _, _, cadence, ..)| cadence.thrown())
    {
        return;
    }
    let now = now.map_or_else(rareicon_world::WorldTime::default, |now| now.0);
    // Keyed by the name the wire uses for a body, so a strike is looked up
    // rather than searched for.
    let standing: HashMap<TargetId, Standing> = targets
        .iter()
        .filter_map(
            |(who, id, companion, beast, at, health, surfaced, (band, trail, storey))| {
                let named = open_to_players(id, companion, beast)?;
                let closed = beast.is_some_and(|beast| !open_to_blows(beast.npc, surfaced));
                Some((
                    named,
                    (
                        who,
                        at.0,
                        health.is_dead() || closed,
                        beast.is_some(),
                        band.map(|band| band.0),
                        trail.copied(),
                        storey.copied(),
                    ),
                ))
            },
        )
        .collect();

    for (who, input, at, cadence, held, (id, band, link, sharpened, storey)) in attackers.iter() {
        if !cadence.thrown() {
            continue;
        }
        let PlayerInput::Move(intent) = input.0 else {
            continue;
        };
        let Some(mut strike) = intent.strike else {
            continue;
        };
        // What a body holds is the server's, never the client's word.
        strike.armed &= crate::pack::hands(held).sword;

        let aimed = strike
            .target
            .and_then(|aimed| standing.get(&aimed).copied());
        // Counted whether or not it lands, at what it was aimed at or the way
        // its keys go: every other screen draws a player's swing off this,
        // and drew none at all while only creatures and the realm's counted.
        let toward = match aimed {
            Some((_, there, ..)) => there - at.0,
            None => intent.to_world_dir(),
        };
        match counted.get_mut(who) {
            Ok(mut gnashed) => gnashed.swing(toward),
            Err(_) => {
                let mut gnashed = Gnashed::default();
                gnashed.swing(toward);
                commands.entity(who).insert(gnashed);
            }
        }

        let Some(aimed) = strike.target else {
            // A swing at nothing. Still a swing: `dim2::swing` has billed it.
            continue;
        };
        let Some((them, there, refused, creature, their_band, trail, their_storey)) =
            standing.get(&aimed).copied()
        else {
            debug!("a strike at {aimed:?}, who is not here");
            continue;
        };
        if them == who || refused {
            continue;
        }
        // Never one's own: a companion heels inside a swing's reach, and a
        // band stands together.
        let own = matches!(aimed, TargetId::Companion { owner, .. } if Some(owner) == id.map(|id| id.0))
            || band.is_some_and(|band| Some(band.0) == their_band);
        if own {
            continue;
        }
        // Either end of the blow being on safe ground is enough. Refusing only
        // the target's side would let a player stand in a town and swing out
        // of it, which is the whole thing a town is for.
        if sheltered(at.0, there, creature) {
            continue;
        }
        // Where it stands, or anywhere it stood the striker could still have
        // been seeing it at -- see `trail` -- in reach and in the arc the swing
        // was thrown in, by the rule the client aimed by.
        let way = strike.way();
        let from = Level::of(at.0, storey.copied(), now);
        let struck = |was: Vec2| {
            let gap = rareicon_world::structures::apart(at.0, was, now);
            swing_lands(&from, &Level::of(was, their_storey, now), now)
                && rareicon_world::fight::in_arc(was - at.0, gap, way)
        };
        // As late as this striker sees anybody, a tick or two either way:
        // half its round trip, its client's interpolation and its jitter. One
        // with no link measured is given the whole trail.
        let late = link
            .and_then(|link| links.get(link.owner).ok())
            .map(|ping| {
                let behind = ping.rtt() / 2 + mmorpg_net::dim2::DRAWN_LATE + ping.jitter();
                (behind.as_secs_f32() * f32::from(mmorpg_net::TICK_HZ)).round() as usize
            });
        let caught = struck(there)
            || trail.is_some_and(|trail| match late {
                Some(late) => trail.around(late, REWOUND_SLACK).any(struck),
                None => trail.points().any(struck),
            });
        if !caught {
            // Not an accusation -- `SWING_REACH` already carries the slack
            // for a predicted body -- but past it, worth seeing.
            debug!(
                "refused a strike at {aimed:?}: {} away",
                at.0.distance(there)
            );
            continue;
        }

        let hurt = swing_damage_with(strike, blow_worth(held, Sharpened::points(sharpened)));
        landed.write(Landed {
            from: who,
            on: them,
            hurt,
            venom: None,
            bleed: None,
        });
        let practised = held
            .and_then(|wearing| wearing.0.get(rareicon_world::items::Slot::Sword))
            .and_then(|weapon| weapon.practises());
        if let (true, Some(skill)) = (strike.armed, practised) {
            crate::payout::fought(&mut fights, who, skill, hurt);
        }
        if strike.armed {
            worn.write(crate::tools::Struck {
                body: who,
                hand: rareicon_world::items::Slot::Sword,
            });
        }
    }
}

/// A draught's edge on every armed blow: `points` more, for `lasts` seconds.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sharpened {
    pub points: u32,
    pub lasts: f32,
}

impl Sharpened {
    /// What a body's edge adds to a blow, if it has one on.
    pub(crate) fn points(edge: Option<&Sharpened>) -> u32 {
        edge.map_or(0, |edge| edge.points)
    }
}

fn whet(
    time: Res<Time<Fixed>>,
    mut commands: Commands,
    mut sharpened: Query<(Entity, &mut Sharpened)>,
) {
    for (who, mut edge) in &mut sharpened {
        edge.lasts -= time.delta_secs();
        if edge.lasts <= 0.0 {
            commands.entity(who).remove::<Sharpened>();
        }
    }
}

/// Who a flask thrown from `from` burns: the nearest of `open` in reach, and
/// everyone within [`SPLASH`](rareicon_world::items::SPLASH) of it.
fn caught_by_flask(from: Vec2, open: &[(Entity, Vec2)]) -> Vec<Entity> {
    use rareicon_world::items::{SPLASH, THROWN_REACH};
    let Some(&(_, broke)) = open
        .iter()
        .filter(|(_, at)| at.distance(from) <= THROWN_REACH)
        .min_by(|(_, a), (_, b)| a.distance(from).total_cmp(&b.distance(from)))
    else {
        return Vec::new();
    };
    open.iter()
        .filter(|(_, at)| at.distance(broke) <= SPLASH)
        .map(|(who, _)| *who)
        .collect()
}

/// A creature as a flask weighs it.
pub(crate) type Burnable = (
    Entity,
    &'static Position,
    &'static Beast,
    &'static Health,
    Has<Surfaced>,
);

/// Who a flask let go at `from` burns. Creatures only: a burnt townsman or
/// bandmate is a fight nobody chose. Asked before one is given up as well as
/// when it breaks, so one with nobody to break on is kept.
pub(crate) fn burnt_by_flask(from: Vec2, creatures: &Query<Burnable>) -> Vec<Entity> {
    let open: Vec<(Entity, Vec2)> = creatures
        .iter()
        .filter(|(_, at, beast, health, surfaced)| {
            !health.is_dead() && open_to_blows(beast.npc, *surfaced) && !sheltered(from, at.0, true)
        })
        .map(|(who, at, ..)| (who, at.0))
        .collect();
    caught_by_flask(from, &open)
}

/// A flask is swallowed by way of being thrown.
fn burst(
    thrown: On<crate::pack::Swallowed>,
    mut landed: MessageWriter<Landed>,
    throwers: Query<&Position>,
    creatures: Query<Burnable>,
) {
    let Some(burns) = rareicon_world::items::burns(thrown.which) else {
        return;
    };
    let Ok(from) = throwers.get(thrown.body) else {
        return;
    };
    let hurt = (burns * sheet::SCALE).min(u32::from(u16::MAX)) as u16;
    for on in burnt_by_flask(from.0, &creatures) {
        landed.write(Landed {
            from: thrown.body,
            on,
            hurt,
            venom: None,
            bleed: None,
        });
    }
}

/// The way `who` faces, as far as the server knows: the way it walks while it
/// moves, else the way it last swung. A client's word on facing is not asked.
fn front_of(fronts: &Query<(Option<&Velocity>, Option<&Gnashed>)>, who: Entity) -> Vec2 {
    let Ok((velocity, gnashed)) = fronts.get(who) else {
        return Vec2::ZERO;
    };
    match velocity.map(|velocity| velocity.0) {
        Some(way) if way.length_squared() > 1.0 => way,
        _ => gnashed.map_or(Vec2::ZERO, |gnashed| gnashed.toward),
    }
}

/// What a blow needs of the body it lands on.
type Landing = (
    &'static mut Health,
    Option<&'static mut Guard>,
    Option<&'static Beast>,
    Option<&'static mut crate::beasts::Brawl>,
    Option<&'static crate::spells::Shielded>,
    Option<&'static crate::spells::Ward>,
    Option<&'static rareicon_world::fight::Tuck>,
    Option<&'static Wearing>,
    Has<crate::band::InBand>,
    Has<Downed>,
);

/// Counts a blow `who` has begun at whatever lies `toward`, which is what
/// every client plays the swing off and turns it by: the blow itself is a
/// [`Landed`], which no client sees. Planted for as long as the blow plays.
pub(crate) fn swing(
    commands: &mut Commands,
    who: Entity,
    gnashed: Option<Mut<Gnashed>>,
    toward: Vec2,
    planted: Planted,
) {
    commands.entity(who).insert(planted);
    match gnashed {
        Some(mut gnashed) => gnashed.swing(toward),
        None => {
            let mut gnashed = Gnashed::default();
            gnashed.swing(toward);
            commands.entity(who).insert(gnashed);
        }
    }
}

/// A body planted stands, on every screen, from the tick it is planted.
fn stand(planted: On<Insert<Planted>>, mut bodies: Query<&mut Velocity>) {
    if let Ok(mut velocity) = bodies.get_mut(planted.entity) {
        velocity.set_if_neq(Velocity(Vec2::ZERO));
    }
}

/// Runs every guard's windows on, and takes off the ones with nothing left.
pub fn recover(
    time: Res<Time<Fixed>>,
    mut commands: Commands,
    mut guarded: Query<(Entity, &mut Guard)>,
) {
    for (who, mut guard) in guarded.iter_mut() {
        guard.tick(time.delta_secs());
        if guard.spent() {
            commands.entity(who).remove::<Guard>();
        }
    }
}

/// A trooper in its warship's hold or coming down out of it, which nothing
/// reaches.
type InTheAir = Or<(
    With<rareicon_world::airdrop::Embarked>,
    With<rareicon_world::airdrop::Descent>,
)>;

/// Who last dosed a body with a condition: whose kill it is if the condition
/// finishes it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct AfflictedBy(pub(crate) Entity);

/// What tells a kill for the player whose it is.
#[derive(SystemParam)]
pub struct Kills<'w, 's> {
    links: Query<'w, 's, &'static lightyear::prelude::ControlledBy>,
    raised: Query<'w, 's, &'static crate::minions::Summoner>,
    dosed: Query<'w, 's, &'static AfflictedBy>,
    downers: Query<'w, 's, &'static crate::downed::DownedBy>,
    floorers: Query<'w, 's, &'static crate::downed::FlooredBy>,
    beasts: Query<'w, 's, &'static Beast>,
    rows: Query<'w, 's, &'static mmorpg_net::NpcId>,
    did: crate::quests::Tell<'w>,
}

impl Kills<'_, '_> {
    /// Whose blow it is: a condition's is whoever dosed it, a minion's its
    /// summoner's.
    fn author(&self, blow: &Landed) -> Entity {
        let from = match blow.from == blow.on {
            true => self.dosed.get(blow.on).map_or(blow.from, |by| by.0),
            false => blow.from,
        };
        self.raised.get(from).map_or(from, |raised| raised.0)
    }

    /// A body put on the ground is its downer's kill however it then dies:
    /// the first one's, where two blows put it down in one tick.
    fn downed(&self, commands: &mut Commands, blow: &Landed) {
        let by = self.author(blow);
        commands
            .entity(blow.on)
            .entry::<crate::downed::FlooredBy>()
            .or_insert(crate::downed::FlooredBy(by));
        if self.links.contains(by) {
            commands
                .entity(blow.on)
                .entry::<crate::downed::DownedBy>()
                .or_insert(crate::downed::DownedBy(by));
        }
    }

    fn tell(&mut self, commands: &mut Commands, blow: &Landed) {
        let by = match self.downers.get(blow.on) {
            Ok(by) => by.0,
            Err(_) => self.author(blow),
        };
        commands
            .entity(blow.on)
            .try_insert(crate::session::SlainBy(by));
        self.credit(by, blow.on);
    }

    /// The kill of a body that died on the ground with no blow to it.
    pub(crate) fn went_over(&mut self, commands: &mut Commands, who: Entity) {
        let downer = self.downers.get(who).map(|by| by.0).ok();
        let by = downer.or_else(|| self.floorers.get(who).map(|by| by.0).ok());
        if let Some(by) = by {
            commands.entity(who).try_insert(crate::session::SlainBy(by));
        }
        if let Some(by) = downer {
            self.credit(by, who);
        }
    }

    fn credit(&mut self, by: Entity, killed: Entity) {
        let row = match self.beasts.get(killed) {
            Ok(beast) => Some(beast.npc),
            Err(_) => self.rows.get(killed).ok().map(|row| sheet::NpcId(row.0)),
        };
        if let (Ok(by), Some(slug)) = (self.links.get(by), row.and_then(|row| row.slug_if_known()))
        {
            let killed = rareicon_world::quests::Deed::Killed(slug.to_string());
            crate::quests::tell(&mut self.did, by.owner, killed);
        }
    }
}

/// Takes the damage off, which is the only place health goes down, less what
/// the body's sheet turns aside the way `vitals::strike` does offline.
#[allow(clippy::too_many_arguments)]
pub fn land(
    mut commands: Commands,
    // Bodies struck this tick: a fresh guard goes on through `Commands`, after
    // the system, so without this a swarm lands whole in one tick.
    mut already: Local<bevy::platform::collections::HashSet<Entity>>,
    hours: Option<Res<crate::hours::Hours>>,
    mut blows: MessageReader<Landed>,
    mut hurt: Query<Landing>,
    mut tempers: Query<crate::vitals::Tempered>,
    storeys: Query<&mmorpg_net::dim2::Storey>,
    aloft: Query<(), InTheAir>,
    places: Query<&Position>,
    fronts: Query<(Option<&Velocity>, Option<&Gnashed>)>,
    bands: Query<&crate::band::InBand>,
    packs: Query<&crate::beasts::InPack>,
    mut hearts: Query<&mut rareicon_world::heart::Heart>,
    mut kills: Kills,
) {
    already.clear();
    let now = now_of(hours.as_deref());
    let on = |who| storeys.get(who).copied().unwrap_or_default();
    let level = |who| {
        let at = places.get(who).ok()?.0;
        Some(Level::of(at, storeys.get(who).ok().copied(), now))
    };
    for blow in blows.read() {
        let apart = level(blow.from)
            .zip(level(blow.on))
            .is_some_and(|(from, on)| !from.fights(&on));
        if apart || aloft.contains(blow.on) {
            continue;
        }
        let Ok((mut health, mut guard, beast, brawl, shielded, ward, shell, wearing, banded, down)) =
            hurt.get_mut(blow.on)
        else {
            continue;
        };
        if health.is_dead() {
            continue;
        }
        // A body's own venom is already inside it; nothing guards against it.
        let guarded = blow.from != blow.on;
        let attacker = Some(blow.from.to_bits());
        if guarded
            && (already.contains(&blow.on)
                || guard
                    .as_ref()
                    .is_some_and(|guard| guard.turns_away(attacker)))
        {
            continue;
        }
        // A shield's armour, a shut shell's and what is worn stand with the
        // body's own, as offline.
        let lent = shielded.map_or(0, |shield| u32::from(shield.armor))
            + shell.map_or(0, |shell| shell.armor())
            + wearing.map_or(0, |worn| {
                rareicon_world::items::armor_worn(&worn.0.kit, now)
            });
        let ground = |who| on(who) == mmorpg_net::dim2::Storey::GROUND;
        let (from, at) = (places.get(blow.from), places.get(blow.on));
        let share = match (from, at) {
            (Ok(from), Ok(at)) if guarded && ground(blow.from) && ground(blow.on) => {
                rareicon_world::fight::height_share(from.0, at.0)
            }
            _ => 1.0,
        };
        let behind = guarded
            && match (from, at) {
                (Ok(from), Ok(at)) => {
                    rareicon_world::fight::from_behind(from.0, at.0, front_of(&fronts, blow.on))
                }
                _ => false,
            };
        let above = share > 1.0;
        let share = match behind {
            true => share * rareicon_world::fight::rear_share(),
            false => share,
        };
        let hearted = bands
            .get(blow.on)
            .map(|band| band.0)
            .or_else(|_| packs.get(blow.on).map(|pack| pack.0))
            .unwrap_or(blow.on);
        if (behind || above)
            && let Ok(mut heart) = hearts.get_mut(hearted)
        {
            if behind {
                heart.struck_behind();
            }
            if above {
                heart.struck_from_above();
            }
        }
        let struck = (f32::from(blow.hurt) * share)
            .round()
            .min(f32::from(u16::MAX)) as u16;
        let damage = taken_through(struck, beast, lent);
        let left = health.current.saturating_sub(damage);
        if health.current != left {
            health.current = left;
        }
        if guarded && damage > 0 {
            already.insert(blow.on);
            match guard.as_mut() {
                Some(guard) => guard.landed(attacker),
                None => {
                    let mut fresh = Guard::default();
                    fresh.landed(attacker);
                    commands.entity(blow.on).insert(fresh);
                }
            }
        }
        // A body with a band goes down instead of dying, and one already down
        // dies; `session::fall` takes it from nought, and `downed` from the
        // ground.
        if health.is_dead() {
            match rareicon_world::downed::goes_down(banded, down) {
                true => {
                    health.current = (rareicon_world::downed::DOWN_AT as u16).min(health.max);
                    commands
                        .entity(blow.on)
                        .insert(Downed::at(now))
                        .remove::<crate::labour::Labouring>();
                    kills.downed(&mut commands, blow);
                }
                false => {
                    commands.entity(blow.on).remove::<Downed>();
                    kills.tell(&mut commands, blow);
                }
            }
        }
        // A body's own venom works up only the body.
        rouse(&mut tempers, blow.on, u32::from(damage) * sheet::RAGE_TAKEN);
        if blow.from != blow.on {
            rouse(
                &mut tempers,
                blow.from,
                u32::from(damage) * sheet::RAGE_DEALT,
            );
        }
        // A creature that only answers blows answers this one.
        if let (Some(mut brawl), Some(fighter)) =
            (brawl, beast.and_then(|beast| beast.npc.fighter()))
            && blow.from != blow.on
        {
            brawl.struck(fighter, blow.from);
        }
        if health.is_dead() {
            continue;
        }
        if let Some(level) = blow.venom.filter(|level| *level > 0) {
            let ward = ward.copied();
            crate::spells::dose(&mut commands, blow.from, blow.on, level, ward, now);
        }
        // What has no blood is cut and does not bleed.
        let bleeds = beast.is_none_or(|beast| beast.npc.blood().is_some());
        if let Some(level) = blow.bleed.filter(|level| *level > 0 && bleeds) {
            afflict_with(
                &mut commands,
                blow.from,
                blow.on,
                Condition::Bleed,
                level,
                now,
            );
        }
    }
}

/// A dose of `condition` on `who`, after whatever else this tick dosed it
/// with: two bites in one tick are one bleed twice as deep, not the second
/// put on over the first.
pub(crate) fn afflict_with(
    commands: &mut Commands,
    from: Entity,
    who: Entity,
    condition: Condition,
    level: u8,
    now: rareicon_world::WorldTime,
) {
    commands
        .entity(who)
        .try_insert(AfflictedBy(from))
        .entry::<Afflicted>()
        .or_default()
        .and_modify(move |mut afflicted| afflicted.dose(condition, level, now));
}

fn rouse(tempers: &mut Query<crate::vitals::Tempered>, who: Entity, by: u32) {
    if let Ok((rage, fury, mut temper)) = tempers.get_mut(who) {
        crate::vitals::fill(rage, fury, by.min(u32::from(u16::MAX)) as u16);
        temper.since = 0.0;
    }
}

/// The world's clock, as everything here reads it; the epoch where nothing
/// keeps one, as in a test with no hours.
pub(crate) fn now_of(hours: Option<&crate::hours::Hours>) -> rareicon_world::WorldTime {
    hours.map_or_else(Default::default, |hours| hours.0)
}

/// Each tick of a condition is a blow from the body to itself, so whatever
/// answers a blow answers it; every condition's ticks land as one. Read, not
/// written, between doses.
pub fn afflict(
    hours: Option<Res<crate::hours::Hours>>,
    mut was: Local<Option<rareicon_world::WorldTime>>,
    mut commands: Commands,
    mut landed: MessageWriter<Landed>,
    mut afflicted: Query<(Entity, &mut Afflicted, &Health, Has<Downed>)>,
) {
    let now = now_of(hours.as_deref());
    let was = was.replace(now).unwrap_or(now);
    if !Condition::any_due(was, now) {
        return;
    }
    for (who, mut conditions, health, down) in &mut afflicted {
        let hurt = conditions.taken(was, now);
        if hurt > 0 && !health.is_dead() && !down {
            landed.write(Landed {
                from: who,
                on: who,
                hurt: hurt.min(u32::from(u16::MAX)) as u16,
                venom: None,
                bleed: None,
            });
        }
        let mut left = *conditions;
        if health.is_dead() || left.shed(now) {
            commands.entity(who).remove::<Afflicted>();
        } else if left != *conditions {
            *conditions = left;
        }
    }
}

/// A beast wears its own sheet; a player and a companion wear the adventurer's.
#[cfg(test)]
pub(crate) fn taken(hurt: u16, beast: Option<&Beast>) -> u16 {
    taken_through(hurt, beast, 0)
}

/// [`taken`], with `lent` armour worn on top of the sheet's.
fn taken_through(hurt: u16, beast: Option<&Beast>, lent: u32) -> u16 {
    let guard = beast
        .map_or(*sheet::PLAYER, crate::beasts::sheet_of)
        .guard();
    sheet::through(u32::from(hurt), guard + lent) as u16
}

#[cfg(test)]
mod flask_tests {
    use super::*;

    #[test]
    fn a_flask_breaks_on_the_nearest_and_burns_what_stands_round_it() {
        let mut world = World::new();
        let (near, beside, far) = (
            world.spawn_empty().id(),
            world.spawn_empty().id(),
            world.spawn_empty().id(),
        );
        let tile = rareicon_world::TILE_SIZE as f32;
        let open = [
            (far, Vec2::new(tile * 5.0, tile * 5.0)),
            (near, Vec2::new(tile * 3.0, 0.0)),
            (beside, Vec2::new(tile * 4.0, 0.0)),
        ];
        let caught = caught_by_flask(Vec2::ZERO, &open);
        assert_eq!(caught.len(), 2);
        assert!(caught.contains(&near) && caught.contains(&beside));
        assert!(caught_by_flask(Vec2::new(-tile * 20.0, 0.0), &open).is_empty());
    }
}

/// Two places on the ground `gap` apart with a rim between them, or none and
/// level ground, a tile either side of the one between.
#[cfg(test)]
pub(crate) fn a_blow_apart(gap: f32, across_a_rim: bool) -> (Vec2, Vec2) {
    blows_apart(gap, across_a_rim)
        .next()
        .expect("no such ground near the origin")
}

/// Cheaper than this, the way from one side to the other is a corner cut on
/// its diagonal, walked over rather than round.
#[cfg(test)]
const ROUND_A_RIM: u32 = 300;

/// [`a_blow_apart`] across a rim where a `walker` can get from one side to the
/// other, the long way round, within what `budget` says the router spends
/// between them.
#[cfg(test)]
pub(crate) fn a_rim_with_a_way_round(
    gap: f32,
    budget: impl Fn(Vec2, Vec2) -> u32,
    walker: rareicon_world::route::Walker,
) -> (Vec2, Vec2) {
    use rareicon_world::route::{Field, Unknown};
    blows_apart(gap, true)
        .find(|(here, there)| {
            let to = rareicon_world::chunk::world_to_tile(*there);
            Field::spread_for(to, budget(*here, *there), &Unknown, walker)
                .reach(*here)
                .is_some_and(|cost| cost > ROUND_A_RIM)
        })
        .expect("no rim near the origin with a way round it")
}

/// Every [`a_blow_apart`] near the origin, nearest chunks first.
#[cfg(test)]
pub(crate) fn blows_apart(gap: f32, across_a_rim: bool) -> impl Iterator<Item = (Vec2, Vec2)> {
    use rareicon_world::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
    use rareicon_world::height::{height, walkable};
    use rareicon_world::structures::{Storey, storey_at};
    let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * TILE_SIZE as f32;
    let span = CHUNK_TILES as i32;
    let pull = (2.0 * TILE_SIZE as f32 - gap) / 2.0;
    (0..64).flat_map(move |n| {
        let chunk = ChunkCoord(IVec2::new(n % 8, n / 8) * 3);
        rareicon_world::work_out_levels(chunk);
        (0..span * span).filter_map(move |k| {
            let tile = chunk.origin_tile() + IVec2::new(k % span, k / span);
            [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y]
                .into_iter()
                .map(|way| {
                    let far = tile + way * 2;
                    let pull = way.as_vec2() * pull;
                    (tile, far, centre(tile) + pull, centre(far) - pull)
                })
                .find(|(tile, far, here, there)| {
                    walkable(*tile)
                        && walkable(*far)
                        && (height(*far) != height(*tile)) == across_a_rim
                        && !rareicon_world::terrain::is_water(*tile)
                        && !rareicon_world::terrain::is_water(*far)
                        && !mmorpg_net::dim2::in_sanctuary(*here)
                        && !mmorpg_net::dim2::in_sanctuary(*there)
                        && storey_at(*here) == Storey::GROUND
                        && storey_at(*there) == Storey::GROUND
                        && rareicon_world::route::steel_stopped(*here, *there) == across_a_rim
                })
                .map(|(.., here, there)| (here, there))
        })
    })
}

#[cfg(test)]
mod tests {
    use mmorpg_net::dim2::{
        MoveIntent, SANCTUARIES, SWING_COST, SWING_DAMAGE, SWING_REACH, swing_damage,
    };
    use mmorpg_net::{Energy, Strike};

    use super::*;

    /// Every body is levelled, first on a worker, and its level follows it: up
    /// the gangway onto a ship it is aboard, and no longer on the ground's level.
    #[test]
    fn every_body_is_levelled_and_kept_level() {
        use mmorpg_net::dim2::{Position, Storey};
        let mut app = App::new();
        app.add_systems(Update, level);
        let body = app
            .world_mut()
            .spawn((
                Position(Vec2::new(40.0, 40.0)),
                Storey::GROUND,
                Health::full(10),
            ))
            .id();
        let ground = crate::waits::answered("the body's level", || {
            app.update();
            app.world().get::<Level>(body).copied()
        });
        assert_eq!(ground.storey, Storey::GROUND);
        app.world_mut().entity_mut(body).insert(Storey::ABOARD);
        app.update();
        let aboard = *app.world().get::<Level>(body).unwrap();
        assert_eq!(aboard.storey, Storey::ABOARD);
        assert!(!ground.fights(&aboard));
    }

    #[test]
    fn a_blow_works_up_rage_on_both_sides_and_quiet_drains_it() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Landed>()
            .add_message::<crate::tools::Struck>()
            .add_plugins(crate::vitals::VitalsPlugin)
            .add_systems(Update, land);
        let rage = || {
            (
                mmorpg_net::Rage::empty(1000),
                crate::vitals::Temper::default(),
            )
        };
        let swinger = app.world_mut().spawn(rage()).id();
        let target = app.world_mut().spawn((Health::full(1000), rage())).id();
        app.world_mut().write_message(Landed {
            from: swinger,
            on: target,
            hurt: 30,
            venom: None,
            bleed: None,
        });
        app.update();

        let rage_of = |app: &App, who| app.world().get::<mmorpg_net::Rage>(who).unwrap().current;
        let damage = u32::from(taken(30, None));
        assert_eq!(u32::from(rage_of(&app, target)), damage * sheet::RAGE_TAKEN);
        assert_eq!(
            u32::from(rage_of(&app, swinger)),
            damage * sheet::RAGE_DEALT
        );

        let worked_up = rage_of(&app, target);
        for _ in 0..((sheet::RAGE_CALM + 1.0) * 30.0) as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
            app.world_mut().run_schedule(FixedUpdate);
        }
        assert!(rage_of(&app, target) < worked_up, "it never cooled");
    }

    fn a_low_and_a_high_tile() -> (IVec2, IVec2) {
        use rareicon_world::chunk::{CHUNK_TILES, ChunkCoord};
        let span = CHUNK_TILES as i32;
        (0..64)
            .find_map(|n| {
                let chunk = ChunkCoord(IVec2::new(n % 8, n / 8) * 3);
                rareicon_world::work_out_levels(chunk);
                let mut seen = std::collections::BTreeMap::new();
                for y in 0..span {
                    for x in 0..span {
                        let tile = chunk.origin_tile() + IVec2::new(x, y);
                        seen.entry(rareicon_world::height::height(tile))
                            .or_insert(tile);
                    }
                }
                let (_, &low) = seen.first_key_value()?;
                let (_, &high) = seen.last_key_value()?;
                (seen.len() > 1).then_some((low, high))
            })
            .expect("no chunk near the origin has two levels")
    }

    #[test]
    fn a_blow_down_from_higher_ground_lands_harder_and_shakes_the_band_and_one_up_softer() {
        use rareicon_world::chunk::TILE_SIZE;
        use rareicon_world::heart::Heart;
        let (low, high) = a_low_and_a_high_tile();
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * TILE_SIZE as f32;
        let taken_from = |from: IVec2, on: IVec2| {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .add_message::<Landed>()
                .add_message::<crate::tools::Struck>()
                .add_systems(Update, land);
            let band = app.world_mut().spawn(Heart::default()).id();
            let swinger = app.world_mut().spawn(Position(centre(from))).id();
            let target = app
                .world_mut()
                .spawn((
                    Position(centre(on)),
                    Health::full(1000),
                    crate::band::InBand(band),
                ))
                .id();
            app.world_mut().write_message(Landed {
                from: swinger,
                on: target,
                hurt: 100,
                venom: None,
                bleed: None,
            });
            app.update();
            let taken = 1000 - app.world().get::<Health>(target).unwrap().current;
            (taken, app.world().get::<Heart>(band).unwrap().left())
        };
        let (level, steady) = taken_from(low, low);
        let (down, shaken) = taken_from(high, low);
        let (up, held) = taken_from(low, high);
        assert!(down > level, "a blow down took {down}, across {level}");
        assert!(up < level, "a blow up took {up}, across {level}");
        assert!(shaken < 1.0, "a blow from above cost no heart");
        assert_eq!((steady, held), (1.0, 1.0));
    }

    /// An upper floor stands on whatever ground the house was built over, so
    /// the ground's height under it says nothing of who stands above whom.
    #[test]
    fn a_blow_from_off_the_ground_storey_takes_no_share_of_the_height() {
        use mmorpg_net::dim2::Storey;
        use rareicon_world::chunk::TILE_SIZE;
        let (low, high) = a_low_and_a_high_tile();
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * TILE_SIZE as f32;
        let taken_from = |from: (IVec2, Storey), on: (IVec2, Storey)| {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .add_message::<Landed>()
                .add_message::<crate::tools::Struck>()
                .add_systems(Update, land);
            let swinger = app
                .world_mut()
                .spawn((Position(centre(from.0)), from.1))
                .id();
            let target = app
                .world_mut()
                .spawn((Position(centre(on.0)), on.1, Health::full(1000)))
                .id();
            app.world_mut().write_message(Landed {
                from: swinger,
                on: target,
                hurt: 100,
                venom: None,
                bleed: None,
            });
            app.update();
            1000 - app.world().get::<Health>(target).unwrap().current
        };
        let (ground, upstairs) = (Storey::GROUND, Storey(1));
        let level = taken_from((low, ground), (low, ground));
        assert_eq!(taken_from((high, upstairs), (low, ground)), level);
        assert_eq!(taken_from((low, ground), (high, upstairs)), level);
        assert_eq!(taken_from((low, upstairs), (high, ground)), level);
    }

    #[test]
    fn a_blow_from_behind_lands_harder_and_shakes_the_band() {
        use rareicon_world::heart::Heart;
        let struck = |from: Vec2| {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .add_message::<Landed>()
                .add_message::<crate::tools::Struck>()
                .add_systems(Update, land);
            let band = app.world_mut().spawn(Heart::default()).id();
            let out = open_ground();
            let swinger = app.world_mut().spawn(Position(out + from)).id();
            let target = app
                .world_mut()
                .spawn((
                    Position(out),
                    Velocity(Vec2::X * 40.0),
                    Health::full(1000),
                    crate::band::InBand(band),
                ))
                .id();
            app.world_mut().write_message(Landed {
                from: swinger,
                on: target,
                hurt: 100,
                venom: None,
                bleed: None,
            });
            app.update();
            let taken = 1000 - app.world().get::<Health>(target).unwrap().current;
            (taken, app.world().get::<Heart>(band).unwrap().left())
        };
        let (ahead, kept) = struck(Vec2::new(20.0, 0.0));
        let (behind, shaken) = struck(Vec2::new(-20.0, 0.0));
        assert!(
            behind > ahead,
            "from behind took {behind}, from ahead {ahead}"
        );
        assert_eq!(kept, 1.0);
        assert!(shaken < 1.0, "a blow from behind cost no heart");
    }

    #[test]
    fn a_body_standing_still_faces_the_way_it_last_swung() {
        use rareicon_world::heart::Heart;
        let struck = |from: Vec2| {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .add_message::<Landed>()
                .add_message::<crate::tools::Struck>()
                .add_systems(Update, land);
            let band = app.world_mut().spawn(Heart::default()).id();
            let out = open_ground();
            let swinger = app.world_mut().spawn(Position(out + from)).id();
            let mut swung = Gnashed::default();
            swung.swing(Vec2::X);
            let target = app
                .world_mut()
                .spawn((
                    Position(out),
                    Velocity(Vec2::ZERO),
                    swung,
                    Health::full(1000),
                    crate::band::InBand(band),
                ))
                .id();
            app.world_mut().write_message(Landed {
                from: swinger,
                on: target,
                hurt: 100,
                venom: None,
                bleed: None,
            });
            app.update();
            app.world().get::<Heart>(band).unwrap().left()
        };
        assert_eq!(struck(Vec2::new(20.0, 0.0)), 1.0, "struck from ahead");
        assert!(
            struck(Vec2::new(-20.0, 0.0)) < 1.0,
            "a still body had no back to be struck in"
        );
    }

    #[test]
    fn a_scout_s_rage_is_its_own_and_kept_off_the_wire() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Landed>()
            .add_message::<crate::tools::Struck>()
            .add_plugins(crate::vitals::VitalsPlugin)
            .add_systems(Update, land);
        let scout = rareicon_world::sheet::NpcId::of("goblin-scout");
        let fury = crate::vitals::rage_of(scout).expect("a scout has rage to fill");
        let swinger = app.world_mut().spawn(fury).id();
        let target = app.world_mut().spawn(Health::full(1000)).id();
        app.world_mut().write_message(Landed {
            from: swinger,
            on: target,
            hurt: 30,
            venom: None,
            bleed: None,
        });
        app.update();
        assert!(
            app.world().get::<mmorpg_net::Rage>(swinger).is_none(),
            "a Rage to send"
        );
        let filled = app
            .world()
            .get::<crate::vitals::Fury>(swinger)
            .unwrap()
            .0
            .current;
        assert_eq!(
            u32::from(filled),
            u32::from(taken(30, None)) * sheet::RAGE_DEALT
        );
    }

    #[test]
    fn a_venomous_blow_poisons_and_the_poison_runs_its_course() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Landed>()
            .add_message::<crate::tools::Struck>()
            .init_resource::<crate::hours::Hours>()
            .add_systems(FixedUpdate, (afflict, land).chain());
        let who = app.world_mut().spawn(Health::full(1000)).id();
        app.world_mut().write_message(Landed {
            from: who,
            on: who,
            hurt: 0,
            venom: Some(2),
            bleed: None,
        });
        let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
        let tick = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut()
                .resource_mut::<crate::hours::Hours>()
                .0
                .elapsed += f64::from(step);
            app.world_mut().run_schedule(FixedUpdate);
            app.world_mut().flush();
        };
        tick(&mut app);
        assert!(
            app.world()
                .get::<Afflicted>(who)
                .and_then(|on| on.course(Condition::Venom))
                .is_some(),
            "the bite carried nothing"
        );

        let ticks = Condition::Venom.ticks();
        let course = Condition::Venom.every() * (ticks as f32 + 1.0);
        for _ in 0..(course / step) as usize {
            tick(&mut app);
        }
        let each = taken(2 * rareicon_world::sheet::SCALE as u16, None);
        assert_eq!(
            app.world().get::<Health>(who).unwrap().current,
            1000 - each * ticks as u16
        );
        assert!(
            app.world().get::<Afflicted>(who).is_none(),
            "still poisoned"
        );
    }

    fn cut_twice() -> (App, Entity, impl Fn(&mut App)) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Landed>()
            .add_message::<crate::tools::Struck>()
            .init_resource::<crate::hours::Hours>()
            .add_systems(FixedUpdate, (afflict, land).chain());
        let who = app.world_mut().spawn(Health::full(1000)).id();
        for _ in 0..2 {
            app.world_mut().write_message(Landed {
                from: who,
                on: who,
                hurt: 0,
                venom: None,
                bleed: Some(1),
            });
        }
        let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
        let tick = move |app: &mut App| {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut()
                .resource_mut::<crate::hours::Hours>()
                .0
                .elapsed += f64::from(step);
            app.world_mut().run_schedule(FixedUpdate);
            app.world_mut().flush();
        };
        tick(&mut app);
        (app, who, tick)
    }

    #[test]
    fn cuts_add_up_and_the_bleed_runs_its_course() {
        let (mut app, who, tick) = cut_twice();
        assert_eq!(
            app.world()
                .get::<Afflicted>(who)
                .and_then(|on| on.course(Condition::Bleed))
                .map(|bleed| bleed.level),
            Some(2),
            "two cuts are one bleed twice as deep"
        );
        let ticks = Condition::Bleed.ticks();
        let course = Condition::Bleed.every() * (ticks as f32 + 1.0);
        for _ in 0..(course * f32::from(mmorpg_net::TICK_HZ)) as usize {
            tick(&mut app);
        }
        let each = taken(rareicon_world::sheet::SCALE as u16, None);
        assert_eq!(
            app.world().get::<Health>(who).unwrap().current,
            1000 - each * ticks as u16
        );
        assert!(
            app.world().get::<Afflicted>(who).is_none(),
            "still bleeding"
        );
    }

    #[test]
    fn a_downed_body_does_not_bleed() {
        let (mut app, who, tick) = cut_twice();
        app.world_mut()
            .entity_mut(who)
            .insert(Downed::at(Default::default()));
        let course = Condition::Bleed.every() * (Condition::Bleed.ticks() as f32 + 1.0);
        for _ in 0..(course * f32::from(mmorpg_net::TICK_HZ)) as usize {
            tick(&mut app);
        }
        assert_eq!(app.world().get::<Health>(who).unwrap().current, 1000);
        assert!(app.world().get::<Downed>(who).is_some());
    }

    #[test]
    fn the_dead_stop_bleeding() {
        let (mut app, who, tick) = cut_twice();
        app.world_mut().get_mut::<Health>(who).unwrap().current = 0;
        // Shed on the next mark, when anything is looked at again.
        let mark = Condition::Bleed.every() * f32::from(mmorpg_net::TICK_HZ);
        for _ in 0..=mark as usize {
            tick(&mut app);
        }
        assert!(app.world().get::<Afflicted>(who).is_none());
    }

    /// The adventurer's defence of one turns a third of an armed swing aside.
    #[test]
    fn a_player_turns_aside_what_their_sheet_says() {
        assert_eq!(taken(*SWING_DAMAGE, None), 33);
    }

    #[test]
    fn a_bare_hand_hits_for_less_and_a_rage_blow_for_more() {
        use mmorpg_net::dim2::{RAGE_SLOT, SLASH_SLOT};

        let strike = |slot, armed| Strike {
            slot,
            target: None,
            armed,
            toward: [0, 0],
        };
        let armed = swing_damage(strike(SLASH_SLOT, true));
        assert_eq!(armed, *SWING_DAMAGE);
        assert!(swing_damage(strike(SLASH_SLOT, false)) < armed);
        assert!(swing_damage(strike(RAGE_SLOT, true)) > armed);
    }

    /// Somewhere no sanctuary covers: on the origin a blow would be refused
    /// for the wrong reason.
    fn open_ground() -> Vec2 {
        let (middle, reach) = SANCTUARIES[0];
        middle + Vec2::new(reach * 4.0, 0.0)
    }

    /// A world with the combat systems and two bodies in it.
    fn arena(apart: f32) -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Landed>()
            .add_message::<crate::tools::Struck>()
            .add_systems(
                FixedUpdate,
                (mmorpg_net::dim2::swing::<()>, throw, land).chain(),
            );
        let out = open_ground();
        let them = app
            .world_mut()
            .spawn((
                PlayerId(2),
                Position(out + Vec2::new(apart, 0.0)),
                Health::full(200),
                ActionState::<PlayerInput>::default(),
                Cadence::default(),
            ))
            .id();
        let who = app
            .world_mut()
            .spawn((
                PlayerId(1),
                Position(out),
                Health::full(200),
                ActionState::<PlayerInput>::default(),
                Cadence::default(),
            ))
            .id();
        (app, who, them)
    }

    /// Puts a strike in a body's input, the way a client holding the key does.
    fn swings_at(app: &mut App, who: Entity, target: Option<TargetId>) {
        let mut state = app
            .world_mut()
            .get_mut::<ActionState<PlayerInput>>(who)
            .unwrap();
        state.0 = PlayerInput::Move(MoveIntent {
            strike: Some(Strike {
                slot: 0,
                target,
                armed: true,
                toward: [0, 0],
            }),
            ..default()
        });
    }

    fn health(app: &App, who: Entity) -> u16 {
        app.world().get::<Health>(who).unwrap().current
    }

    /// One tick of the fixed schedule, run directly rather than waited for.
    fn tick(app: &mut App) {
        app.world_mut().run_schedule(FixedUpdate);
        app.world_mut().flush();
    }

    /// A landed blow wears the sword it was struck with, and the last it has
    /// in it breaks it out of the hand: the blow after is bare-handed.
    #[test]
    fn a_players_sword_wears_by_the_blows_it_lands_and_breaks() {
        use rareicon_world::items::{Garb, Slot, WOODEN, WOODEN_SWORD, Wardrobe};
        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        app.init_resource::<crate::stow::Beds>()
            .add_plugins(crate::tools::ToolPlugin)
            .add_systems(FixedUpdate, recover.before(land));
        let sword = Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN);
        let nearly = crate::tools::tests::nearly_through(sword, 2);
        app.world_mut()
            .entity_mut(who)
            .insert(Wearing(Wardrobe::of(vec![nearly])));
        let land = |app: &mut App| {
            let was = health(app, them);
            swings_at(app, who, Some(TargetId::Player(2)));
            after(app, rareicon_world::fight::RECOVERY);
            app.world_mut().run_schedule(Update);
            was - health(app, them)
        };
        let held = |app: &App| app.world().get::<Wearing>(who).unwrap().0.get(Slot::Sword);
        let armed = land(&mut app);
        assert!(armed > 0, "the blow never landed");
        assert_eq!(held(&app).map(crate::tools::tests::uses_left), Some(1));
        land(&mut app);
        assert_eq!(held(&app), None, "a broken sword still in hand");
        let bare = Strike {
            slot: 0,
            target: None,
            armed: false,
            toward: [0, 0],
        };
        assert_eq!(land(&mut app), taken(swing_damage(bare), None));
    }

    /// The garments of `refs`, by their rows.
    fn kit_of(refs: &[&str]) -> Vec<rareicon_world::items::Garb> {
        use rareicon_world::items::{garb_of, keys};
        let of = |name: &&str| {
            keys()
                .find(|key| rareicon_world::items::get(*key).r#ref == *name)
                .and_then(garb_of)
                .unwrap_or_else(|| panic!("{name} is not worn"))
        };
        refs.iter().map(of).collect()
    }

    /// What one swing by a body holding `kit`, with `edge` on it, takes off
    /// one wearing `theirs`.
    fn a_blow_in(
        kit: Vec<rareicon_world::items::Garb>,
        edge: Option<Sharpened>,
        theirs: Vec<rareicon_world::items::Garb>,
    ) -> u16 {
        use rareicon_world::items::Wardrobe;
        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        app.world_mut()
            .entity_mut(who)
            .insert(Wearing(Wardrobe::of(kit)));
        app.world_mut()
            .entity_mut(them)
            .insert(Wearing(Wardrobe::of(theirs)));
        if let Some(edge) = edge {
            app.world_mut().entity_mut(who).insert(edge);
        }
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        tick(&mut app);
        200 - health(&app, them)
    }

    /// What one swing by a body holding `kit` takes off one wearing `theirs`.
    fn a_blow_between(kit: &[&str], theirs: &[&str]) -> u16 {
        a_blow_in(kit_of(kit), None, kit_of(theirs))
    }

    /// A jacket bound with the Ward turns aside what its row says, measured
    /// on a blow that came through the whole of `throw` and `land`.
    #[test]
    fn the_ward_turns_a_blow_aside_by_its_row() {
        use rareicon_world::items::{Garb, binds_to, item};
        let jacket = kit_of(&["chain-mail"]);
        assert_eq!(Some(jacket[0].slot), binds_to(item::SIGIL_OF_THE_WARD));
        let warded = vec![Garb {
            mark: item::SIGIL_OF_THE_WARD.0,
            ..jacket[0]
        }];
        let sword = kit_of(&["iron-sword"]);
        let plain = a_blow_in(sword.clone(), None, jacket.clone());
        let through = a_blow_in(sword.clone(), None, warded.clone());
        assert!(
            through < plain,
            "{through} through the Ward, {plain} without"
        );
        assert_eq!(warded[0].armor(), jacket[0].armor() + 2);
        let thrown = swing_damage_with(
            Strike {
                slot: 0,
                target: None,
                armed: true,
                toward: [0, 0],
            },
            sword[0].attack(),
        );
        let lent = warded[0].armor() * sheet::SCALE;
        assert_eq!(through, taken_through(thrown, None, lent));
    }

    /// The row's own draught on the blow it sharpens: more on an armed swing
    /// by the row's points, and nothing on a fist.
    #[test]
    fn a_draughts_edge_lands_harder_and_a_fist_has_none() {
        use rareicon_world::items::{item, sharpens};
        let sword = kit_of(&["iron-sword"]);
        let plain = a_blow_in(sword.clone(), None, vec![]);
        let fist = a_blow_in(vec![], None, vec![]);
        let (points, lasts) = sharpens(item::RAGE_DRAUGHT).expect("it sharpens");
        assert!(points > 0 && lasts > 0.0);
        let edge = Some(Sharpened { points, lasts });
        let sharp = a_blow_in(sword.clone(), edge, vec![]);
        assert!(sharp > plain, "{sharp} sharpened, {plain} without");
        let thrown = swing_damage_with(
            Strike {
                slot: 0,
                target: None,
                armed: true,
                toward: [0, 0],
            },
            sword[0].attack() + points,
        );
        assert_eq!(sharp, taken(thrown, None));
        assert_eq!(a_blow_in(vec![], edge, vec![]), fist);
    }

    /// An edge is gone when its time is up, and the blow with it.
    #[test]
    fn an_edge_wears_off() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(FixedUpdate, whet);
        let who = app
            .world_mut()
            .spawn(Sharpened {
                points: 2,
                lasts: 1.0,
            })
            .id();
        after(&mut app, 0.5);
        assert!(app.world().get::<Sharpened>(who).is_some(), "gone early");
        after(&mut app, 0.6);
        assert!(
            app.world().get::<Sharpened>(who).is_none(),
            "it lasts for ever"
        );
    }

    #[test]
    fn a_better_blade_lands_harder() {
        let training = a_blow_between(&["training-sword"], &[]);
        let bronze = a_blow_between(&["bronze-sword"], &[]);
        let iron = a_blow_between(&["iron-sword"], &[]);
        let crystal = a_blow_between(&["crystal-sword"], &[]);
        assert_eq!(training, taken(*SWING_DAMAGE, None));
        assert!(training < bronze && bronze < iron && iron < crystal);
    }

    #[test]
    fn plate_turns_more_of_a_blow_than_a_bare_back() {
        let sword = ["iron-sword"];
        let bare = a_blow_between(&sword, &[]);
        let gloved = a_blow_between(&sword, &["iron-gauntlets"]);
        let mailed = a_blow_between(&sword, &["iron-gauntlets", "chain-mail"]);
        let crystal = a_blow_between(&sword, &["iron-gauntlets", "crystal-armor"]);
        assert!(bare > gloved && gloved > mailed && mailed > crystal);
        assert!(crystal > 0, "a blow floored to nothing");
    }

    #[test]
    fn a_swing_in_reach_takes_health_off() {
        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        tick(&mut app);
        assert_eq!(health(&app, them), 200 - taken(*SWING_DAMAGE, None));
        assert_eq!(health(&app, who), 200, "the swinger hurt themselves");
    }

    /// Every swing a player throws is counted for other screens to draw,
    /// aimed at what it was thrown at; held, only once per blow.
    #[test]
    fn a_players_swing_is_counted_for_others_to_see() {
        let (mut app, who, _) = arena(SWING_REACH / 2.0);
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        for _ in 0..8 {
            tick(&mut app);
        }
        let gnashed = *app.world().get::<Gnashed>(who).expect("never counted");
        assert_eq!(gnashed.count, 1, "one held key counted more than one blow");
        assert!(gnashed.toward.x > 0.9, "aimed away from what it struck");
    }

    /// A swing at one's own companion, or at anybody of one's band, lands
    /// nothing however near they stand.
    #[test]
    fn ones_own_are_not_struck() {
        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        app.world_mut()
            .entity_mut(them)
            .remove::<PlayerId>()
            .insert(mmorpg_net::dim2::Companion {
                owner: PlayerId(1),
                slot: 0,
            });
        swings_at(
            &mut app,
            who,
            Some(TargetId::Companion { owner: 1, slot: 0 }),
        );
        tick(&mut app);
        assert_eq!(health(&app, them), 200, "struck its own companion");

        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        let band = app.world_mut().spawn_empty().id();
        for body in [who, them] {
            app.world_mut()
                .entity_mut(body)
                .insert(crate::band::InBand(band));
        }
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        tick(&mut app);
        assert_eq!(health(&app, them), 200, "struck a band-mate");
    }

    /// A body on the ground throws nothing, as it walks and casts nothing.
    #[test]
    fn a_downed_body_cannot_swing() {
        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        app.world_mut()
            .entity_mut(who)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        tick(&mut app);
        assert_eq!(health(&app, them), 200, "struck from the ground");
    }

    /// A body that ran out of reach a moment ago is caught where the striker
    /// still saw it; one long gone is not.
    #[test]
    fn a_swing_is_judged_where_the_striker_saw_its_target() {
        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        app.add_plugins(crate::trail::TrailPlugin);
        app.world_mut()
            .entity_mut(them)
            .insert(crate::trail::Trail::default());
        app.world_mut().run_schedule(FixedPostUpdate);
        let ran_to =
            app.world().get::<Position>(who).unwrap().0 + Vec2::new(SWING_REACH * 1.6, 0.0);
        app.world_mut().get_mut::<Position>(them).unwrap().0 = ran_to;
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        tick(&mut app);
        assert!(
            health(&app, them) < 200,
            "a target just stepped off was missed"
        );

        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        app.add_plugins(crate::trail::TrailPlugin);
        app.world_mut()
            .entity_mut(them)
            .insert(crate::trail::Trail::default());
        app.world_mut().run_schedule(FixedPostUpdate);
        app.world_mut().get_mut::<Position>(them).unwrap().0 =
            app.world().get::<Position>(who).unwrap().0 + Vec2::new(SWING_REACH * 1.6, 0.0);
        for _ in 0..=crate::trail::KEPT {
            app.world_mut().run_schedule(FixedPostUpdate);
        }
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        tick(&mut app);
        assert_eq!(health(&app, them), 200, "a target long gone was struck");
    }

    /// A key held swings as often as a client times it: every thirteen
    /// ticks, not every fourteen the server's whole ticks would round 0.45 s
    /// up to.
    #[test]
    fn a_held_key_swings_at_the_clients_cadence() {
        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        app.add_systems(FixedUpdate, recover.before(land));
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        for _ in 0..27 {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
            tick(&mut app);
        }
        assert_eq!(
            health(&app, them),
            200 - 3 * taken(*SWING_DAMAGE, None),
            "a swing the client let go was turned away"
        );
    }

    /// A striker whose link is measured is judged where it saw its target,
    /// that late and a tick or two either way: not where the target stood
    /// further back than that.
    #[test]
    fn a_swing_is_rewound_by_how_late_its_striker_sees() {
        let late = |ago: usize| {
            let (mut app, who, them) = arena(SWING_REACH / 2.0);
            let link = app
                .world_mut()
                .spawn(lightyear::prelude::PingManager::default())
                .id();
            app.world_mut()
                .entity_mut(who)
                .insert(lightyear::prelude::ControlledBy {
                    owner: link,
                    lifetime: default(),
                });
            app.add_plugins(crate::trail::TrailPlugin);
            app.world_mut()
                .entity_mut(them)
                .insert(crate::trail::Trail::default());
            let far =
                app.world().get::<Position>(who).unwrap().0 + Vec2::new(SWING_REACH * 1.6, 0.0);
            // In reach `ago` ticks back, and out of it ever since.
            app.world_mut().run_schedule(FixedPostUpdate);
            app.world_mut().get_mut::<Position>(them).unwrap().0 = far;
            for _ in 0..ago {
                app.world_mut().run_schedule(FixedPostUpdate);
            }
            swings_at(&mut app, who, Some(TargetId::Player(2)));
            tick(&mut app);
            health(&app, them) < 200
        };
        assert!(late(3), "missed where its striker saw it");
        assert!(!late(12), "struck where it stood long before");
    }

    /// A swing is held to the arc it was thrown in: thrown away from a body
    /// in reach it misses, thrown at it it lands.
    #[test]
    fn a_swing_lands_only_inside_its_arc() {
        let thrown = |way: Vec2| {
            let (mut app, who, them) = arena(SWING_REACH / 2.0);
            swings_at(&mut app, who, Some(TargetId::Player(2)));
            let mut state = app
                .world_mut()
                .get_mut::<ActionState<PlayerInput>>(who)
                .unwrap();
            if let PlayerInput::Move(MoveIntent {
                strike: Some(strike),
                ..
            }) = &mut state.0
            {
                strike.toward = Strike::aim(way);
            }
            tick(&mut app);
            health(&app, them)
        };
        assert_eq!(thrown(Vec2::NEG_X), 200, "a swing behind it landed");
        assert!(thrown(Vec2::X) < 200, "a swing at it missed");
    }

    #[test]
    fn a_swing_from_across_the_map_is_refused() {
        let (mut app, who, them) = arena(SWING_REACH * 4.0);
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        tick(&mut app);
        assert_eq!(
            health(&app, them),
            200,
            "a strike landed from across the map"
        );
    }

    #[test]
    fn holding_the_key_swings_at_the_clip_and_not_at_the_tick() {
        // A client asking thirty times a second lands at the rate a swing
        // plays.
        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        for _ in 0..8 {
            tick(&mut app);
        }
        assert_eq!(
            health(&app, them),
            200 - taken(*SWING_DAMAGE, None),
            "eight ticks of one held key landed more than one blow"
        );
    }

    #[test]
    fn a_swing_is_paid_for_and_an_empty_body_cannot_throw_one() {
        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        app.world_mut()
            .entity_mut(who)
            .insert(Energy::full(SWING_COST * 2));
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        tick(&mut app);
        assert_eq!(
            app.world().get::<Energy>(who).unwrap().current,
            SWING_COST,
            "the swing was thrown for nothing"
        );

        // Down to nothing, and then refused rather than half-paid for.
        app.world_mut().get_mut::<Energy>(who).unwrap().current = SWING_COST - 1;
        let left = health(&app, them);
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        for _ in 0..40 {
            tick(&mut app);
        }
        assert_eq!(health(&app, them), left, "an empty body landed a blow");
        assert_eq!(
            app.world().get::<Energy>(who).unwrap().current,
            SWING_COST - 1,
            "a refused swing was billed for"
        );
    }

    #[test]
    fn somebody_elses_companion_can_be_struck() {
        // A companion is a real body now, which is what makes a party worth
        // defending and possible to lose. Named by whose it is and where it
        // walks, because it has no id of its own.
        use mmorpg_net::dim2::Companion;

        let (mut app, who, _) = arena(SWING_REACH / 2.0);
        let out = open_ground();
        let ally = app
            .world_mut()
            .spawn((
                Companion {
                    owner: PlayerId(2),
                    slot: 1,
                },
                Position(out + Vec2::new(SWING_REACH / 2.0, 0.0)),
                Health::full(200),
            ))
            .id();

        swings_at(
            &mut app,
            who,
            Some(TargetId::Companion { owner: 2, slot: 1 }),
        );
        tick(&mut app);
        assert_eq!(
            app.world().get::<Health>(ally).unwrap().current,
            200 - taken(*SWING_DAMAGE, None),
            "a companion took no hurt"
        );
    }

    #[test]
    fn a_companion_of_another_slot_is_not_the_one_struck() {
        // The pair names the body. Getting either half wrong has to miss
        // rather than land on whoever is nearest.
        use mmorpg_net::dim2::Companion;

        let (mut app, who, _) = arena(SWING_REACH / 2.0);
        let out = open_ground();
        let ally = app
            .world_mut()
            .spawn((
                Companion {
                    owner: PlayerId(2),
                    slot: 1,
                },
                Position(out + Vec2::new(SWING_REACH / 2.0, 0.0)),
                Health::full(200),
            ))
            .id();

        swings_at(
            &mut app,
            who,
            Some(TargetId::Companion { owner: 2, slot: 2 }),
        );
        tick(&mut app);
        assert_eq!(app.world().get::<Health>(ally).unwrap().current, 200);
    }

    /// A worm is named by the tile it was born on, and is only there to be
    /// hit while it is up out of the ground.
    #[test]
    fn a_worm_is_struck_only_while_it_is_up() {
        use mmorpg_net::dim2::{Creature, Surfaced};

        for up in [false, true] {
            let (mut app, who, _) = arena(SWING_REACH / 2.0);
            let born = IVec2::new(900, -40);
            let worm = app
                .world_mut()
                .spawn((
                    Beast::grown(Creature::Worm, 0, born, 0),
                    Position(open_ground() + Vec2::new(SWING_REACH / 2.0, 0.0)),
                    Health::full(200),
                ))
                .id();
            if up {
                app.world_mut().entity_mut(worm).insert(Surfaced);
            }
            swings_at(&mut app, who, Some(TargetId::Beast(born.x, born.y, 0)));
            tick(&mut app);
            let quarry = app.world().get::<Beast>(worm).copied();
            let expected = match up {
                true => 200 - taken(*SWING_DAMAGE, quarry.as_ref()),
                false => 200,
            };
            assert_eq!(health(&app, worm), expected, "up: {up}");
        }
    }

    #[test]
    fn nobody_is_struck_on_safe_ground() {
        // Both sides of it: a player in a town cannot be hit, and cannot hit
        // out of one either.
        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        let (middle, _) = SANCTUARIES[0];
        app.world_mut().get_mut::<Position>(them).unwrap().0 = middle;
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        tick(&mut app);
        assert_eq!(health(&app, them), 200, "a blow landed in a town");

        app.world_mut().get_mut::<Position>(who).unwrap().0 = middle;
        app.world_mut().get_mut::<Position>(them).unwrap().0 =
            middle + Vec2::new(SWING_REACH / 2.0, 0.0);
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        for _ in 0..40 {
            tick(&mut app);
        }
        assert_eq!(health(&app, them), 200, "somebody swung out of a town");
    }

    /// A slime fights in a town as it does alone, so it is struck in one too.
    #[test]
    fn a_creature_is_struck_on_safe_ground() {
        use mmorpg_net::dim2::Creature;

        let (mut app, who, _) = arena(SWING_REACH / 2.0);
        let (middle, _) = SANCTUARIES[0];
        app.world_mut().get_mut::<Position>(who).unwrap().0 = middle;
        let born = IVec2::new(3, 4);
        let slime = app
            .world_mut()
            .spawn((
                Beast::grown(Creature::Slime, 0, born, 0),
                Position(middle + Vec2::new(SWING_REACH / 2.0, 0.0)),
                Health::full(200),
            ))
            .id();
        swings_at(&mut app, who, Some(TargetId::Beast(born.x, born.y, 0)));
        tick(&mut app);
        assert!(health(&app, slime) < 200, "a slime in a town was let be");
    }

    #[test]
    fn a_swing_at_nobody_hurts_nobody() {
        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        swings_at(&mut app, who, None);
        tick(&mut app);
        assert_eq!(health(&app, them), 200);
        swings_at(&mut app, who, Some(TargetId::Player(99)));
        tick(&mut app);
        assert_eq!(health(&app, them), 200, "a strike at a stranger landed");
    }

    #[test]
    fn a_corpse_neither_swings_nor_is_swung_at() {
        let (mut app, who, them) = arena(SWING_REACH / 2.0);
        app.world_mut().get_mut::<Health>(them).unwrap().current = 0;
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        tick(&mut app);
        assert_eq!(health(&app, them), 0, "a corpse was hit again");

        app.world_mut().get_mut::<Health>(who).unwrap().current = 0;
        app.world_mut().get_mut::<Health>(them).unwrap().current = 200;
        swings_at(&mut app, who, Some(TargetId::Player(2)));
        tick(&mut app);
        assert_eq!(health(&app, them), 200, "a corpse swung");
    }

    /// Blows written straight into `land`, with the guards' clock ahead of it.
    fn guarded_arena() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Landed>()
            .add_message::<crate::tools::Struck>()
            .add_systems(FixedUpdate, (recover, land).chain());
        app
    }

    fn after(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        tick(app);
    }

    fn blow(app: &mut App, from: Entity, on: Entity) {
        app.world_mut().write_message(Landed {
            from,
            on,
            hurt: 50,
            venom: None,
            bleed: None,
        });
    }

    /// A body that took every blow would take about twice what it does alone.
    #[test]
    fn one_attacker_lands_once_inside_its_recovery() {
        use rareicon_world::fight::{CROWD, RECOVERY};

        let mut app = guarded_arena();
        let them = app.world_mut().spawn(Health::full(1000)).id();
        let one = app.world_mut().spawn_empty().id();
        let two = app.world_mut().spawn_empty().id();
        let each = 1000 - taken(50, None);

        blow(&mut app, one, them);
        after(&mut app, 0.0);
        assert_eq!(health(&app, them), each, "the first blow did not land");

        blow(&mut app, one, them);
        after(&mut app, CROWD + 0.01);
        assert_eq!(health(&app, them), each, "one attacker landed twice");

        blow(&mut app, two, them);
        after(&mut app, 0.0);
        assert!(
            health(&app, them) < each,
            "a second attacker waited on the first one's recovery"
        );

        let before = health(&app, them);
        after(&mut app, RECOVERY);
        blow(&mut app, one, them);
        after(&mut app, 0.0);
        assert!(health(&app, them) < before, "the recovery never ran out");
    }

    /// A player swinging as fast as it may at one body lands every swing.
    #[test]
    fn every_swing_at_the_quickest_cadence_lands() {
        let mut app = guarded_arena();
        let them = app.world_mut().spawn(Health::full(1000)).id();
        let one = app.world_mut().spawn_empty().id();
        let mut was = health(&app, them);
        for swing in 0..4 {
            blow(&mut app, one, them);
            after(&mut app, mmorpg_net::dim2::BETWEEN_SWINGS);
            let now = health(&app, them);
            assert!(now < was, "swing {swing} was turned away");
            was = now;
        }
    }

    #[test]
    fn a_swarm_lands_one_blow_a_tick() {
        let mut app = guarded_arena();
        let them = app.world_mut().spawn(Health::full(1000)).id();
        for _ in 0..20 {
            let from = app.world_mut().spawn_empty().id();
            blow(&mut app, from, them);
        }
        after(&mut app, 0.0);
        assert_eq!(health(&app, them), 1000 - taken(50, None));
    }

    #[test]
    fn venom_is_not_turned_away_by_a_guard() {
        let mut app = guarded_arena();
        let them = app.world_mut().spawn(Health::full(1000)).id();
        let one = app.world_mut().spawn_empty().id();
        blow(&mut app, one, them);
        after(&mut app, 0.0);
        let struck = health(&app, them);
        blow(&mut app, them, them);
        after(&mut app, 0.0);
        assert!(health(&app, them) < struck, "a tick of venom was guarded");
    }

    /// A link, and a body it controls.
    fn controlled(app: &mut App) -> (Entity, Entity) {
        let link = app.world_mut().spawn_empty().id();
        let body = app
            .world_mut()
            .spawn(lightyear::prelude::ControlledBy {
                owner: link,
                lifetime: default(),
            })
            .id();
        (link, body)
    }

    fn slime() -> (Beast, Health) {
        let beast = Beast {
            npc: sheet::NpcId::of("poison-slime"),
            born: IVec2::ZERO,
            brood: 0,
        };
        (beast, Health::full(1))
    }

    fn kills(app: &mut App) -> Vec<(Entity, rareicon_world::quests::Deed)> {
        app.world_mut()
            .resource_mut::<Messages<crate::quests::Did>>()
            .drain()
            .map(|did| (did.link, did.deed))
            .collect()
    }

    fn slain(link: Entity, row: &str) -> Vec<(Entity, rareicon_world::quests::Deed)> {
        vec![(link, rareicon_world::quests::Deed::Killed(row.into()))]
    }

    fn told_arena() -> App {
        let mut app = guarded_arena();
        app.add_message::<crate::quests::Did>();
        app
    }

    #[test]
    fn a_kill_is_told_once_for_whoever_landed_it() {
        let mut app = told_arena();
        let (link, me) = controlled(&mut app);
        let (_, late) = controlled(&mut app);
        let foe = app.world_mut().spawn(slime()).id();
        blow(&mut app, me, foe);
        blow(&mut app, late, foe);
        after(&mut app, 0.0);
        assert_eq!(kills(&mut app), slain(link, "poison-slime"));

        after(&mut app, rareicon_world::fight::RECOVERY + 0.01);
        blow(&mut app, me, foe);
        after(&mut app, 0.0);
        assert!(kills(&mut app).is_empty(), "a corpse was killed again");
    }

    /// Who a death is told as having come from: the blow that killed, and
    /// a creature's as well as a player's.
    #[test]
    fn the_killing_blow_marks_its_author() {
        let mut app = told_arena();
        let (_, me) = controlled(&mut app);
        let wolf = app.world_mut().spawn_empty().id();
        let foe = app.world_mut().spawn(slime()).id();
        let prey = app.world_mut().spawn(slime()).id();
        let (beast, _) = slime();
        let standing = app.world_mut().spawn((beast, Health::full(1000))).id();
        blow(&mut app, me, foe);
        blow(&mut app, wolf, prey);
        blow(&mut app, me, standing);
        after(&mut app, 0.0);
        let by = |who| app.world().get::<crate::session::SlainBy>(who).copied();
        assert_eq!(by(foe), Some(crate::session::SlainBy(me)));
        assert_eq!(by(prey), Some(crate::session::SlainBy(wolf)));
        assert_eq!(by(standing), None, "a blow it lived through");
    }

    #[test]
    fn a_blow_that_leaves_its_mark_standing_is_no_kill() {
        let mut app = told_arena();
        let (_, me) = controlled(&mut app);
        let (beast, _) = slime();
        let foe = app.world_mut().spawn((beast, Health::full(1000))).id();
        blow(&mut app, me, foe);
        after(&mut app, 0.0);
        assert!(health(&app, foe) < 1000, "the blow did not land");
        assert!(kills(&mut app).is_empty());
    }

    #[test]
    fn a_companions_kill_is_its_owners() {
        let mut app = told_arena();
        let (link, friend) = controlled(&mut app);
        app.world_mut().entity_mut(friend).insert(Companion {
            owner: PlayerId(1),
            slot: 1,
        });
        let foe = app.world_mut().spawn(slime()).id();
        blow(&mut app, friend, foe);
        after(&mut app, 0.0);
        assert_eq!(kills(&mut app), slain(link, "poison-slime"));
    }

    #[test]
    fn a_minions_kill_is_its_summoners() {
        let mut app = told_arena();
        let (link, me) = controlled(&mut app);
        let minion = app.world_mut().spawn(crate::minions::Summoner(me)).id();
        let foe = app.world_mut().spawn(slime()).id();
        blow(&mut app, minion, foe);
        after(&mut app, 0.0);
        assert_eq!(kills(&mut app), slain(link, "poison-slime"));
    }

    /// A player's dose, then the tick of it that kills: theirs, unless
    /// something else has dosed the body since.
    #[test]
    fn a_kill_by_a_condition_is_whoever_last_dosed_it() {
        for bitten in [false, true] {
            let mut app = told_arena();
            let (link, me) = controlled(&mut app);
            let wolf = app.world_mut().spawn_empty().id();
            let foe = app.world_mut().spawn(slime()).id();
            let mut commands = app.world_mut().commands();
            let dose = |commands: &mut Commands, from| {
                afflict_with(commands, from, foe, Condition::Venom, 1, default());
            };
            dose(&mut commands, me);
            if bitten {
                dose(&mut commands, wolf);
            }
            app.world_mut().flush();
            blow(&mut app, foe, foe);
            after(&mut app, 0.0);
            let told = match bitten {
                true => Vec::new(),
                false => slain(link, "poison-slime"),
            };
            assert_eq!(kills(&mut app), told);
        }
    }

    #[test]
    fn a_kill_by_a_body_no_player_has_is_nobodys() {
        let mut app = told_arena();
        let townsman = app.world_mut().spawn_empty().id();
        let foe = app.world_mut().spawn(slime()).id();
        blow(&mut app, townsman, foe);
        after(&mut app, 0.0);
        assert!(app.world().get::<Health>(foe).unwrap().is_dead());
        assert!(kills(&mut app).is_empty());
    }

    /// The body is given a row, so that only its going down keeps it untold.
    #[test]
    fn downing_a_player_is_no_kill_until_they_die() {
        let mut app = told_arena();
        let (link, one) = controlled(&mut app);
        let (_, two) = controlled(&mut app);
        let band = app.world_mut().spawn_empty().id();
        let foe = app
            .world_mut()
            .spawn((
                PlayerId(2),
                mmorpg_net::NpcId(sheet::NpcId::of("goblin-scout").0),
                Health::full(1),
                crate::band::InBand(band),
            ))
            .id();
        blow(&mut app, one, foe);
        after(&mut app, 0.0);
        assert!(app.world().get::<Downed>(foe).is_some(), "not gone down");
        assert!(kills(&mut app).is_empty(), "downing was a kill");

        after(&mut app, rareicon_world::fight::RECOVERY + 0.01);
        blow(&mut app, two, foe);
        after(&mut app, 0.0);
        assert_eq!(kills(&mut app), slain(link, "goblin-scout"));
    }

    fn banded_scout(app: &mut App) -> Entity {
        let band = app.world_mut().spawn_empty().id();
        app.world_mut()
            .spawn((
                mmorpg_net::NpcId(sheet::NpcId::of("goblin-scout").0),
                Health::full(1),
                crate::band::InBand(band),
            ))
            .id()
    }

    #[test]
    fn a_body_no_player_put_down_is_its_finishers_kill() {
        let mut app = told_arena();
        let townsman = app.world_mut().spawn_empty().id();
        let (link, me) = controlled(&mut app);
        let foe = banded_scout(&mut app);
        blow(&mut app, townsman, foe);
        after(&mut app, 0.0);
        assert!(app.world().get::<Downed>(foe).is_some(), "not gone down");
        after(&mut app, rareicon_world::fight::RECOVERY + 0.01);
        blow(&mut app, me, foe);
        after(&mut app, 0.0);
        assert_eq!(kills(&mut app), slain(link, "goblin-scout"));
    }

    #[test]
    fn a_body_two_blows_put_down_in_one_tick_is_the_firsts_kill() {
        let mut app = told_arena();
        let (link, one) = controlled(&mut app);
        let (_, two) = controlled(&mut app);
        let foe = banded_scout(&mut app);
        app.world_mut().entity_mut(foe).insert(AfflictedBy(two));
        blow(&mut app, one, foe);
        blow(&mut app, foe, foe);
        after(&mut app, 0.0);
        assert!(app.world().get::<Downed>(foe).is_some(), "not gone down");
        assert!(kills(&mut app).is_empty(), "downing was a kill");
        blow(&mut app, foe, foe);
        after(&mut app, 0.0);
        assert_eq!(kills(&mut app), slain(link, "goblin-scout"));
    }
}
