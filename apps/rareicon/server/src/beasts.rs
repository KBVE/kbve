//! The world's creatures, stocked around whoever can see them: where each
//! starts is generation's, and where it has wandered to is replicated.
//!
//! A chunk is stocked within [`STOCKS`] of a player and emptied past
//! [`KEEPS`]. Emptying is not death: only what the overlay says was carried
//! off stays gone.

use std::sync::Arc;

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::tasks::{block_on, poll_once};
use bevy_tasker::SpawnedTask;
use lightyear::prelude::*;
use mmorpg_net::dim2::{
    Asleep, Beast, Creature, Deed, Gnashed, Planted, Position, REACH_SLACK, Surfaced, Tucked,
    Velocity, tick_of,
};
use mmorpg_net::{Health, PlayerId};
use rareicon_world::chunk::{CHUNK_TILES, ChunkCoord, world_to_tile};
use rareicon_world::fauna::{
    CREATURE_FEET, Patrol, SLIME_COMES_APART, SLIME_SPLIT_APART, SLIME_SPLIT_INTO, bird_at,
    brood_of, den_at, dragon_at, generation_of, lairs, pack_of, slime_at, slime_size, slime_splits,
    turtle_at, worm_at,
};
use rareicon_world::fight::{Fighter, Tuck};
use rareicon_world::heart::Heart;
use rareicon_world::marks::{Burrows, Shell, Splits};
use rareicon_world::sheet::{self, Stats, Trait};
use rareicon_world::watch::Answering;

use crate::combat::Landed;
use crate::conduct::{Can, Conduct, Goal};
use crate::ground::{Ground, Worked};
use crate::hours::Hours;
use crate::sight::{Parish, Standing, cell_of};

/// Chebyshev radius in chunks that a player keeps stocked: smaller, and a
/// creature pops in while being walked toward.
const STOCKS: i32 = 1;

/// And the radius past which a chunk is emptied again: wider than [`STOCKS`],
/// so a player on a border does not churn a wood.
const KEEPS: i32 = 2;

use rareicon_world::fauna::{Gait, roams};

/// The sheet the client draws this creature from. A bird's species and a
/// slime's kind are in its roll, and a slime's pair shrink by generation.
pub(crate) fn sheet_of(beast: &Beast) -> Stats {
    let sheet = beast.npc.sheet();
    match beast.npc.has(Trait::Splits) {
        true => sheet.shrunk(slime_size(generation_of(beast.brood))),
        false => sheet,
    }
}

/// What a creature has to lose, in the tenths [`Health`] counts in.
fn health_of(beast: &Beast) -> u16 {
    (sheet_of(beast).max_hp.max(1) as u32 * sheet::SCALE) as u16
}

/// Seconds between one decision and the next.
const SETTLES: f32 = 2.0;
const RESTLESS: f32 = 7.0;

/// How long a body lies where it fell, in days of the world's clock. Shorter
/// than the overlay keeps the tile; see
/// [`the_body_is_gone_before_its_tile_grows_back`].
const CARCASS_DAYS: f64 = 1.0;

/// A slime coming apart. Its pair are put out when this runs down, which is
/// when the client has drawn the death through -- out any sooner and they
/// stand beside a body still dying.
#[derive(Component)]
pub(crate) struct Splitting(Timer);

/// A creature that has been killed and not yet carried off, kept so there is
/// something to work over. It does nothing the living do, and the client
/// reads the death off [`Health`].
#[derive(Component)]
pub(crate) struct Slain {
    /// When, in days of the world's clock.
    on: f64,
}

/// The pack a creature runs with, by the entity that holds the pack's heart.
#[derive(Component, Debug, PartialEq, Eq)]
#[relationship(relationship_target = Pack)]
pub(crate) struct InPack(pub Entity);

/// A pack's creatures.
#[derive(Component, Debug, Default, PartialEq, Eq)]
#[relationship_target(relationship = InPack)]
pub(crate) struct Pack(Vec<Entity>);

/// A pack's own entity, kept until the last of it is gone: its [`Heart`] is
/// the whole pack's, drained by the health the pack has lost between them.
#[derive(Component, Debug, Default)]
pub(crate) struct Den {
    /// The pack's health between them at the last look.
    felt: Option<u32>,
}

/// A creature as generation puts it: its tile, its kind and its roll.
type Born = (IVec2, Creature, u32);

/// Which chunks have had their creatures put out, and what generation puts in
/// each. By chunk, as one may legitimately hold none.
#[derive(Resource, Default)]
struct Stocked(HashMap<ChunkCoord, Arc<[Born]>>);

/// The creatures of a chunk, or the province gone without in asking.
type Asked = Result<Arc<[Born]>, IVec2>;

/// Chunks whose creatures a worker is working out: asking a chunk's tiles
/// lays its region out first, which is seconds the tick cannot wait.
#[derive(Resource, Default)]
struct Stocking {
    asked: HashMap<ChunkCoord, SpawnedTask<Asked>>,
    /// Each the province it went without, asked again once that is laid.
    held_up: HashMap<ChunkCoord, IVec2>,
}

/// Where a creature is going, and where it came from.
#[derive(Component)]
#[require(crate::navigate::Navigating)]
struct Wandering {
    /// Where generation put it. It strays [`ROAMS`] from here and no further,
    /// so a wood's creatures stay in their wood.
    home: Vec2,
    goal: Option<Vec2>,
    /// How it is covering the leg to `goal`, and where it set out from.
    gait: Gait,
    from: Vec2,
    /// The patrol it is flying, if this leg is one.
    patrol: Option<Patrol>,
    /// Whether it was answering its town's watch last tick.
    answering: bool,
    next: Timer,
    /// Its own stream of numbers, so a chunk full of creatures does not move
    /// as one. Seeded from the tile, which is what names it.
    rolls: u32,
}

impl Wandering {
    fn new(home: Vec2, born: IVec2, brood: u16) -> Self {
        Self {
            home,
            goal: None,
            gait: Gait::Walk,
            from: home,
            patrol: None,
            answering: false,
            next: Timer::from_seconds(SETTLES, TimerMode::Once),
            // A pair out of one slime share a tile, and seeded by the tile
            // alone they would walk off in step for the rest of their lives.
            rolls: rareicon_world::noise::hash(born + IVec2::new(brood as i32 * 104_729, 0)),
        }
    }

    /// The next number in this creature's own stream, in `0.0..1.0`.
    fn roll(&mut self) -> f32 {
        self.rolls = rareicon_world::noise::hash(IVec2::new(self.rolls as i32, 7919));
        rareicon_world::noise::unit(self.rolls)
    }
}

pub struct BeastPlugin;

impl Plugin for BeastPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Stocked>()
            .init_resource::<Stocking>()
            .add_observer(arm)
            // Emptying before stocking, so a chunk that left and came back in
            // one tick is not stocked twice.
            // `bed_down` before `wander`, so a creature that fell asleep this
            // tick does not take one more step first.
            .add_systems(
                FixedUpdate,
                (
                    reap,
                    rot,
                    cull,
                    stock,
                    bed_down,
                    tuck.after(crate::near::NearSet),
                    shaken,
                    disband,
                    brawl.after(crate::conduct::decide),
                    mend,
                    wander,
                )
                    .chain()
                    // A bite written this tick is taken off this tick rather
                    // than sitting in the queue until the next one.
                    .before(crate::combat::land)
                    .in_set(crate::navigate::NavSet::Decide),
            )
            // In `Update` with the overlay, which is where a finished deed is
            // heard and where the days are turned; a message read from the
            // fixed schedule is lost on a frame that runs no tick.
            .add_systems(
                Update,
                (clear, refill)
                    .chain()
                    .after(crate::ground::hear_took)
                    .after(crate::ground::grow_back),
            );
    }
}

/// The chunks within `radius` of any player.
fn around(middles: &[ChunkCoord], radius: i32) -> HashSet<ChunkCoord> {
    let mut near = HashSet::default();
    for middle in middles {
        for y in -radius..=radius {
            for x in -radius..=radius {
                near.insert(ChunkCoord(middle.0 + IVec2::new(x, y)));
            }
        }
    }
    near
}

/// Whether a player has crossed into another chunk since `last` was taken,
/// which is the only time the chunks near them change.
fn crossed(players: &Query<&Position, With<PlayerId>>, last: &mut Vec<ChunkCoord>) -> bool {
    let mut now: Vec<ChunkCoord> = players
        .iter()
        .map(|at| ChunkCoord::from_world(at.0))
        .collect();
    now.sort_unstable_by_key(|coord| (coord.0.x, coord.0.y));
    now.dedup();
    if *last == now {
        return false;
    }
    *last = now;
    true
}

/// Puts the creatures of a chunk out, once, when somebody comes near it and
/// a worker has worked out what they are.
#[allow(clippy::too_many_arguments)]
fn stock(
    mut commands: Commands,
    mut stocked: ResMut<Stocked>,
    mut stocking: ResMut<Stocking>,
    ground: Res<Ground>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
    players: Query<&Position, With<PlayerId>>,
    mut middles: Local<Vec<ChunkCoord>>,
) {
    if crossed(&players, &mut middles) {
        for coord in around(&middles, STOCKS) {
            if stocked.0.contains_key(&coord)
                || stocking.asked.contains_key(&coord)
                || stocking.held_up.contains_key(&coord)
            {
                continue;
            }
            stocking.asked.insert(coord, ask_after(coord));
        }
    }
    let Stocking { asked, held_up } = &mut *stocking;
    held_up.retain(|coord, province| {
        let laid = rareicon_world::settle::network::is_built(*province);
        if laid {
            asked.insert(*coord, ask_after(*coord));
        }
        !laid
    });
    let mut done = Vec::new();
    for (coord, task) in asked.iter_mut() {
        if let Some(born) = block_on(poll_once(task)) {
            done.push((*coord, born));
        }
    }
    for (coord, born) in done {
        asked.remove(&coord);
        let born = match born {
            Ok(born) => born,
            Err(province) => {
                held_up.insert(coord, province);
                continue;
            }
        };
        // Carried off for good; generation would put it back.
        for (tile, kind, roll) in born.iter().filter(|(tile, ..)| !ground.removed(*tile)) {
            put_out(
                &mut commands,
                &mut parish,
                &mut allocator,
                *tile,
                *kind,
                *roll,
            );
        }
        stocked.0.insert(coord, born);
    }
}

/// [`creatures_in`] on a worker, with the places standing there laid out: asked
/// before they are, creatures were put out in a town's rooms and stayed.
/// Or the province another worker was laying out, which it went without.
fn ask_after(coord: ChunkCoord) -> SpawnedTask<Asked> {
    bevy_tasker::spawn(async move { all_in(coord) })
}

fn all_in(coord: ChunkCoord) -> Asked {
    rareicon_world::settle::network::building_whole(|| creatures_in(coord))
}

/// The country round a player at `at` as already stocked, with no creature.
#[cfg(test)]
pub(crate) fn stocked_with_nothing(world: &mut World, at: Vec2) {
    let round = around(&[ChunkCoord::from_world(at)], STOCKS);
    let mut stocked = world.resource_mut::<Stocked>();
    stocked
        .0
        .extend(round.into_iter().map(|coord| (coord, Arc::default())));
}

/// Every creature generation puts in a chunk.
fn creatures_in(coord: ChunkCoord) -> Arc<[Born]> {
    let origin = coord.origin_tile();
    (0..CHUNK_TILES as i32)
        .flat_map(|row| (0..CHUNK_TILES as i32).map(move |column| IVec2::new(column, row)))
        .filter_map(|off| {
            let tile = origin + off;
            generated(tile).map(|(kind, roll)| (tile, kind, roll))
        })
        .collect()
}

/// Puts back what has grown back in a chunk somebody never left, [`stock`]
/// only filling one as it comes into range. Once a day, after the overlay has
/// let its tiles go.
#[allow(clippy::too_many_arguments)]
fn refill(
    mut commands: Commands,
    stocked: Res<Stocked>,
    ground: Res<Ground>,
    hours: Res<Hours>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
    beasts: Query<&Beast>,
    mut last: Local<Option<u32>>,
) {
    let day = hours.0.day();
    if last.replace(day) == Some(day) {
        return;
    }
    let standing: HashSet<IVec2> = beasts.iter().map(|beast| beast.born).collect();
    for (tile, kind, roll) in stocked.0.values().flat_map(|born| born.iter()) {
        if standing.contains(tile) || ground.removed(*tile) {
            continue;
        }
        put_out(
            &mut commands,
            &mut parish,
            &mut allocator,
            *tile,
            *kind,
            *roll,
        );
    }
}

/// One creature, where generation put it, or a pack round its den: the
/// first of the pack is the one returned.
pub(crate) fn put_out(
    commands: &mut Commands,
    parish: &mut Parish,
    allocator: &mut RoomAllocator,
    tile: IVec2,
    kind: Creature,
    roll: u32,
) -> Entity {
    let at = (tile.as_vec2() + Vec2::splat(0.5)) * rareicon_world::TILE_SIZE as f32;
    let beast = Beast::grown(kind, roll, tile, 0);
    if !beast.npc.has(Trait::Packs) {
        return put_down(commands, parish, allocator, beast, at, at);
    }
    let will = beast.npc.will().map(|will| will as f32);
    let den = commands.spawn((Den::default(), Heart::of_will(will))).id();
    let many = pack_of(roll);
    let mut first = None;
    for nth in 0..many {
        let off = Vec2::from_angle(std::f32::consts::TAU * nth as f32 / many as f32) * PACK_SPREAD;
        let one = Beast {
            brood: nth as u16,
            ..beast
        };
        // Half the spread is still on the den's own tile.
        let spot = [at + off, at + off / 2.0]
            .into_iter()
            .find(|spot| lairs(*spot))
            .unwrap_or(at);
        let wolf = put_down(commands, parish, allocator, one, spot, at);
        commands.entity(wolf).insert(InPack(den));
        first.get_or_insert(wolf);
    }
    first.expect("a pack is never empty")
}

/// World pixels from its den each of a pack is put down.
const PACK_SPREAD: f32 = 14.0;

/// One creature at `at`, straying from `home`, at the health its generation
/// has.
pub(crate) fn put_down(
    commands: &mut Commands,
    parish: &mut Parish,
    allocator: &mut RoomAllocator,
    beast: Beast,
    at: Vec2,
    home: Vec2,
) -> Entity {
    let cell = cell_of(at);
    let room = parish.room(cell, allocator);
    commands
        .spawn((
            Wandering::new(home, beast.born, beast.brood),
            Health::full(health_of(&beast)),
            beast,
            Position(at),
            Velocity(Vec2::ZERO),
            crate::walk::Paced::default(),
            Replicate::to_clients(NetworkTarget::All),
            Standing(cell),
            Rooms::single(room),
            InterpolationTarget::to_clients(NetworkTarget::All),
        ))
        .id()
}

/// What the world grows on a tile, if anything, asked in the order
/// `actor::fauna` draws them.
pub(crate) fn generated(tile: IVec2) -> Option<(Creature, u32)> {
    if let Some(roll) = bird_at(tile) {
        return Some((Creature::Bird, roll));
    }
    if let Some(roll) = slime_at(tile) {
        return Some((Creature::Slime, roll));
    }
    if turtle_at(tile) {
        return Some((Creature::Turtle, 0));
    }
    if let Some(roll) = den_at(tile) {
        return Some((Creature::Wolf, roll));
    }
    if dragon_at(tile) {
        return Some((Creature::Dragon, 0));
    }
    worm_at(tile).then_some((Creature::Worm, 0))
}

/// What killing a creature needs of it, and whether it comes apart.
type Falling = (
    Entity,
    &'static Beast,
    &'static Health,
    &'static mut Velocity,
    Has<Splits>,
    Option<&'static InPack>,
);

/// Lays down a creature somebody killed, and records in the overlay that it
/// is gone, or `stock` would put it back. Only one generation grew, a pack
/// only once the last of it falls, and once a day: each record resends its
/// chunk. Laid down rather than despawned; see [`Slain`].
fn reap(
    mut commands: Commands,
    mut ground: ResMut<Ground>,
    hours: Res<Hours>,
    mut slain: Query<Falling, Without<Slain>>,
    packs: Query<&Pack>,
    alive: Query<&Health>,
) {
    let day = hours.0.day();
    for (entity, beast, health, mut velocity, splits, pack) in slain.iter_mut() {
        if health.current > 0 {
            continue;
        }
        let grown = generated(beast.born)
            .is_some_and(|(kind, _)| rareicon_world::fauna::kind_of(beast.npc) == Some(kind));
        let last = pack
            .and_then(|pack| packs.get(pack.0).ok())
            .is_none_or(|pack| {
                pack.iter()
                    .all(|one| alive.get(one).is_ok_and(|health| health.current == 0))
            });
        if grown && last && ground.removed_on(beast.born) != Some(day) {
            ground.remove(beast.born, day);
        }
        crate::walk::head(&mut velocity, Vec2::ZERO);
        let mut body = commands.entity(entity);
        body.insert(Slain { on: hours.0.days() })
            .remove::<(Surfaced, Brawl)>();
        // A slime leaves nothing to carry off: it comes apart, or it goes.
        if splits {
            body.insert(Splitting(Timer::from_seconds(
                SLIME_COMES_APART,
                TimerMode::Once,
            )));
        }
    }
}

/// Takes a body away once it has lain its [`CARCASS_DAYS`], and a slime once
/// it has come apart, putting out its pair if its generation still splits.
#[allow(clippy::type_complexity)]
fn rot(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    hours: Res<Hours>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
    mut bodies: Query<(
        Entity,
        &Slain,
        &Beast,
        &Position,
        &Wandering,
        Option<&mut Splitting>,
        Option<&crate::raid::Raider>,
    )>,
) {
    let now = hours.0.days();
    for (entity, slain, beast, at, roaming, splitting, raider) in bodies.iter_mut() {
        let Some(mut splitting) = splitting else {
            if now - slain.on >= CARCASS_DAYS {
                commands.entity(entity).despawn();
            }
            continue;
        };
        if !splitting.0.tick(time.delta()).is_finished() {
            continue;
        }
        commands.entity(entity).despawn();
        if !slime_splits(generation_of(beast.brood)) {
            continue;
        }
        for nth in 0..SLIME_SPLIT_INTO {
            let side = match nth % 2 {
                0 => -SLIME_SPLIT_APART,
                _ => SLIME_SPLIT_APART,
            };
            let child = Beast {
                brood: brood_of(beast.brood, nth),
                ..*beast
            };
            let put = put_down(
                &mut commands,
                &mut parish,
                &mut allocator,
                child,
                at.0 + Vec2::new(side, 0.0),
                roaming.home,
            );
            if let Some(raider) = raider {
                commands.entity(put).insert(*raider);
            }
        }
    }
}

/// Takes a body away once somebody has worked it over: a worm's hole by where
/// it lies, anything picked up by the tile it was born on. See
/// `ground::hear_took` for what was already checked.
fn clear(
    mut commands: Commands,
    mut worked: MessageReader<Worked>,
    bodies: Query<(Entity, &Beast, &Position), With<Slain>>,
) {
    for took in worked.read() {
        let found = match took.deed {
            Deed::Till => bodies
                .iter()
                .filter(|(_, beast, _)| beast.npc.has(Trait::Burrows))
                .map(|(entity, _, at)| (entity, at.0.distance(took.at)))
                .filter(|(_, away)| *away <= Deed::Till.reach() + REACH_SLACK)
                .min_by(|one, two| one.1.total_cmp(&two.1))
                .map(|(entity, _)| entity),
            Deed::Collect => {
                let born = world_to_tile(took.at);
                bodies
                    .iter()
                    .find(|(_, beast, _)| beast.born == born)
                    .map(|(entity, ..)| entity)
            }
            _ => None,
        };
        if let Some(body) = found {
            commands.entity(body).despawn();
        }
    }
}

/// Takes a chunk's creatures away once everybody has walked off, but not a
/// raid's, which goes for its town whether or not anybody is there.
fn cull(
    mut commands: Commands,
    mut stocked: ResMut<Stocked>,
    mut stocking: ResMut<Stocking>,
    players: Query<&Position, With<PlayerId>>,
    beasts: Query<(Entity, &Beast), Without<crate::raid::Raider>>,
    born: Query<(), Added<Beast>>,
    mut middles: Local<Vec<ChunkCoord>>,
) {
    if !crossed(&players, &mut middles) && born.is_empty() {
        return;
    }
    let kept = around(&middles, KEEPS);
    stocked.0.retain(|coord, _| kept.contains(coord));
    stocking.asked.retain(|coord, _| kept.contains(coord));
    stocking.held_up.retain(|coord, _| kept.contains(coord));

    for (entity, beast) in beasts.iter() {
        if !kept.contains(&ChunkCoord::from_tile(beast.born)) {
            commands.entity(entity).despawn();
        }
    }
}

/// Puts the creatures that keep to the light to bed, and gets them up again.
///
/// The flag is the whole of what the clients are told: each draws the pose it
/// has for its own creature. See [`Asleep`].
fn bed_down(
    mut commands: Commands,
    hours: Res<Hours>,
    // Only a shell has a pose to sleep in. The hour is shared -- see
    // `rareicon_world::clock::is_night` -- because the client draws the shell
    // and the sky has to be dark when it does.
    beasts: Query<(Entity, Has<Asleep>), With<Shell>>,
) {
    let night = hours.0.is_night();
    for (entity, asleep) in beasts.iter() {
        match (night, asleep) {
            (true, false) => {
                commands.entity(entity).insert(Asleep);
            }
            (false, true) => {
                commands.entity(entity).remove::<Asleep>();
            }
            _ => {}
        }
    }
}

/// What shutting a shell needs of the creature in it.
type Shelled = (
    Entity,
    &'static Beast,
    &'static mut Tuck,
    Has<Asleep>,
    Has<Tucked>,
    Option<&'static crate::near::Sought>,
    Option<&'static mut crate::near::Seek>,
);

/// Shuts a shell against whoever comes near, and to sleep in, and opens it
/// again: noticed inside the row's aggro and let go past its leash.
fn tuck(
    time: Res<Time<Fixed>>,
    mut commands: Commands,
    mut shells: Query<Shelled, Without<Slain>>,
) {
    for (who, beast, mut shell, asleep, tucked, sought, seek) in shells.iter_mut() {
        let Some(fighter) = beast.npc.fighter() else {
            continue;
        };
        crate::near::ask(&mut commands, who, seek, |seek| {
            seek.prey(fighter.aggro.max(fighter.leash))
        });
        let nearest = sought
            .and_then(|sought| sought.prey)
            .map(|(_, apart)| apart);
        let threatened = nearest.is_some_and(|away| fighter.holds(away, shell.is_shut()));
        match threatened || asleep {
            true => shell.shut(),
            false => shell.open(),
        }
        shell.tick(time.delta_secs());
        match (threatened, tucked) {
            (true, false) => {
                commands.entity(who).insert(Tucked);
            }
            (false, true) => {
                commands.entity(who).remove::<Tucked>();
            }
            _ => {}
        }
    }
}

/// A creature in a fight: its own clock, how long a blow it took keeps it
/// roused, and who struck it last. On every creature whose row says how it
/// fights; see `rareicon_world::fight`. Whom it is fighting is its
/// [`Conduct`]'s goal.
#[derive(Component, Debug)]
#[require(crate::navigate::Navigating)]
pub(crate) struct Brawl {
    cooling: Timer,
    riled: f32,
    /// Who struck it since it last chose, for one that only answers blows.
    provoked: Option<Entity>,
    /// A blow begun on someone, and the seconds until it lands.
    winding: Option<(Entity, f32)>,
    /// Seconds since it was last in a fight or struck.
    calm: f32,
    /// Tenths of health mended and not yet whole.
    mending: f32,
    /// Health at the last look, for a creature that routs to feel its wounds by.
    felt: Option<u16>,
}

impl Brawl {
    /// Born ready, as offline: a creature just arrived is not safe to walk
    /// into.
    fn new(fighter: Fighter) -> Brawl {
        let mut cooling = Timer::from_seconds(fighter.every, TimerMode::Once);
        cooling.tick(cooling.duration());
        Brawl {
            cooling,
            riled: 0.0,
            provoked: None,
            winding: None,
            calm: 0.0,
            mending: 0.0,
            felt: None,
        }
    }

    /// Struck by `by`: answered, by one that only answers blows and by one
    /// that strikes first alike, unless it is biting somebody already.
    pub(crate) fn struck(&mut self, fighter: Fighter, by: Entity) {
        if let Some(riled) = fighter.riled_for {
            self.riled = riled;
        }
        self.provoked = Some(by);
        self.calm = 0.0;
    }
}

/// Gives a creature whose row fights the means to, the moment it exists.
fn arm(added: On<Add<Beast>>, beasts: Query<(&Beast, Option<&Position>)>, mut commands: Commands) {
    if let Some((fighter, home)) = beasts.get(added.entity).ok().and_then(|(beast, at)| {
        beast
            .npc
            .fighter()
            .map(|fighter| (fighter, at.map_or(Vec2::ZERO, |at| at.0)))
    }) {
        // Counted from birth, so a client that saw it arrive sees its first
        // blow go up from nothing rather than arrive with it.
        commands.entity(added.entity).insert((
            Brawl::new(fighter),
            Conduct::wild(&fighter, home),
            Gnashed::default(),
        ));
        if let Ok((beast, _)) = beasts.get(added.entity)
            && beast.npc.routs()
            && !beast.npc.has(Trait::Packs)
        {
            let will = beast.npc.will().map(|will| will as f32);
            commands.entity(added.entity).insert(Heart::of_will(will));
        }
    }
    if beasts
        .get(added.entity)
        .is_ok_and(|(beast, _)| beast.npc.has(Trait::Shell))
    {
        commands.entity(added.entity).insert(Tuck::default());
    }
}

/// Whom a creature may fight: a player or a companion, standing, and never
/// a trooper in the air.
pub(crate) type Quarry = (
    Or<(
        With<PlayerId>,
        With<mmorpg_net::dim2::Companion>,
        With<mmorpg_net::dim2::Minion>,
        With<crate::squads::Posted>,
        With<crate::airdrop::Trooper>,
    )>,
    Without<Beast>,
    Without<rareicon_world::airdrop::Embarked>,
    Without<rareicon_world::airdrop::Descent>,
);

/// What fighting needs of a creature.
type Brawler = (
    Entity,
    &'static Beast,
    &'static Position,
    &'static mut Velocity,
    &'static mut Brawl,
    &'static mut Conduct,
    Has<Burrows>,
    Has<Surfaced>,
    Option<&'static mut Gnashed>,
    Option<&'static mut Tuck>,
    Has<Planted>,
    &'static mut crate::navigate::Navigating,
    Option<&'static mmorpg_net::dim2::Storey>,
    Option<&'static InPack>,
);

/// A body a creature may have its teeth in: where it stands, how it is, and
/// the storey it keeps, if it keeps one.
type Bitten = (
    Entity,
    &'static Position,
    &'static Health,
    Option<&'static mmorpg_net::dim2::Storey>,
);

/// Every creature that fights, by the rule its row gives it. A blow is begun
/// on its cadence -- the count it bumps is what a client plays the attack off
/// -- and lands [`Fighter::windup`] later, on whoever is still close enough.
#[allow(clippy::too_many_arguments)]
pub(crate) fn brawl(
    time: Res<Time<Fixed>>,
    timeline: Option<Res<LocalTimeline>>,
    now: Option<Res<mmorpg_net::dim2::Now>>,
    mut commands: Commands,
    mut landed: MessageWriter<Landed>,
    mut brawlers: Query<Brawler, (Without<Slain>, Without<Asleep>)>,
    quarry: Query<Bitten, (Quarry, Without<mmorpg_net::dim2::Downed>)>,
    steered: Query<(), With<mmorpg_net::dim2::Driven>>,
    hearts: Query<&Heart>,
) {
    let step = time.delta_secs();
    let tick = tick_of(timeline.as_deref(), &time);
    let now = now.map_or_else(rareicon_world::WorldTime::default, |now| now.0);
    // The storey `them` keeps, if it keeps one.
    let on = |them: Entity| {
        quarry
            .get(them)
            .ok()
            .and_then(|(.., storey)| storey.copied())
    };
    for (
        who,
        beast,
        at,
        mut velocity,
        mut brawl,
        mut conduct,
        burrows,
        up,
        gnashed,
        shell,
        planted,
        mut navigating,
        mine,
        pack,
    ) in brawlers.iter_mut()
    {
        let heart = hearts.get(pack.map_or(who, |pack| pack.0)).ok();
        let mine = mine.copied();
        // Measured as a bite reaches, height and all, by the storey each
        // keeps: nothing on the ground gets its teeth into a body up a tower
        // above it, nor into one on the floor over its head.
        let apart = |them: Entity, there: Vec2| {
            rareicon_world::structures::apart_kept(there, on(them), at.0, mine, now)
        };
        let stopped = |them: Entity, there: Vec2| {
            let level = rareicon_world::structures::Level::of;
            level(at.0, mine, now).steel_stopped(&level(there, on(them), now))
        };
        let Some(fighter) = beast.npc.fighter() else {
            continue;
        };
        brawl.cooling.tick(time.delta());
        brawl.riled = (brawl.riled - step).max(0.0);
        if heart.is_some_and(Heart::broken) {
            brawl.riled = 0.0;
            brawl.provoked = None;
            brawl.winding = None;
            if !conduct.can.is_empty() {
                conduct.can = Can::empty();
            }
            let home = conduct.post;
            let goal = match at.0.distance(home) > rareicon_world::sheet::GUARD_REACH {
                true => Goal::FallBack(home),
                false => Goal::Idle,
            };
            if conduct.goal != goal {
                conduct.goal = goal;
            }
            match (goal, fighter.chase) {
                (Goal::FallBack(home), Some(speed)) if !navigating.stalled() => {
                    navigating.roam(home, speed, CREATURE_FEET * size_of(beast), tick);
                }
                _ => crate::walk::head(&mut velocity, Vec2::ZERO),
            }
            continue;
        }
        // Willing whenever it strikes first or is roused; whom it goes for is
        // `conduct::decide`'s, but a blow it took is answered at once.
        let willing = fighter.first_strike || brawl.riled > 0.0;
        let can = match willing {
            true => Can::FIGHT,
            false => Can::empty(),
        };
        if conduct.can != can {
            conduct.can = can;
        }
        let standing = |them: Entity| {
            quarry
                .get(them)
                .ok()
                .filter(|(_, _, health, _)| !health.is_dead())
                .map(|(_, there, ..)| there.0)
        };
        // Whoever hurts it is answered, unless it has its teeth in somebody
        // already: a mage pelting a slime that was after somebody else was
        // never turned on. Only somebody it could fight -- dragon's fire is
        // nobody to answer.
        if let Some(by) = brawl.provoked.take()
            && standing(by).is_some()
        {
            let biting = match conduct.goal {
                Goal::Fight(them) if them != by => standing(them).is_some_and(|there| {
                    fighter.reaches(apart(them, there), size_of(beast)) && !stopped(them, there)
                }),
                _ => false,
            };
            if !biting {
                conduct.goal = Goal::Fight(by);
            }
        }

        if let Some((them, left)) = brawl.winding {
            crate::walk::head(&mut velocity, Vec2::ZERO);
            let left = left - step;
            if left > 0.0 {
                brawl.winding = Some((them, left));
                continue;
            }
            brawl.winding = None;
            if standing(them)
                .is_some_and(|there| fighter.lands(apart(them, there)) && !stopped(them, there))
            {
                landed.write(Landed {
                    from: who,
                    on: them,
                    hurt: sheet_of(beast).hit() as u16,
                    venom: beast.npc.venom(),
                    bleed: beast.npc.bleed(),
                });
            }
            continue;
        }

        if planted {
            continue;
        }

        let target = match conduct.goal {
            Goal::Fight(them) if willing => standing(them).map(|there| (them, there)),
            _ => None,
        };

        if burrows {
            match (target.is_some(), up) {
                (true, false) => {
                    commands.entity(who).insert(Surfaced);
                }
                (false, true) => {
                    commands.entity(who).remove::<Surfaced>();
                }
                _ => {}
            }
            // Out of its hole on the tick it comes up, and biting from the next.
            if !up {
                continue;
            }
        }
        let Some((them, there)) = target else {
            continue;
        };

        let away = apart(them, there);
        let size = size_of(beast);
        // In reach across a rim is no nearer than out of it: stopped short
        // there, it stood at the lip biting at nothing, so it is walked
        // round to the quarry itself.
        let across = stopped(them, there);
        if !fighter.reaches(away, size) || across {
            if let Some(speed) = fighter.chase {
                // Let go where the walker found the way round further than it
                // will go; else after it, stopping inside its reach.
                if navigating.stalled() {
                    conduct.goal = Goal::Idle;
                    crate::walk::head(&mut velocity, Vec2::ZERO);
                    continue;
                }
                let short = match across {
                    true => 0.0,
                    false => fighter.closes_to(size),
                };
                navigating.chase(
                    there,
                    speed,
                    short,
                    CREATURE_FEET * size,
                    fighter.chase_budget(),
                    tick,
                );
                navigating.after(them);
            }
            continue;
        }
        crate::walk::head(&mut velocity, Vec2::ZERO);
        if !brawl.cooling.is_finished() {
            continue;
        }
        // A shell snaps only from all the way inside it, and the snap is the
        // one moment it is open to a blow.
        if let Some(mut shell) = shell {
            if !shell.ready() {
                continue;
            }
            shell.snap();
        }
        brawl.cooling.reset();
        crate::combat::swing(
            &mut commands,
            who,
            gnashed,
            there - at.0,
            Planted::new(tick_of(timeline.as_deref(), &time), fighter.blow),
        );
        let late = match steered.contains(them) {
            true => rareicon_world::fight::SEEN_LATE,
            false => 0.0,
        };
        brawl.winding = Some((them, fighter.windup + late));
    }
}

/// A creature that routs loses heart as it loses health, and takes it back
/// once let be, by the heart row as a band does. A pack loses it by the
/// health all of it has lost, the slain's with the rest.
#[allow(clippy::type_complexity)]
fn shaken(
    time: Res<Time<Fixed>>,
    mut creatures: Query<(&mut Brawl, &Health, &mut Heart), (With<Beast>, Without<Slain>)>,
    mut dens: Query<(&mut Den, &Pack, &mut Heart), Without<Beast>>,
    healths: Query<&Health, With<Beast>>,
) {
    let step = time.delta_secs();
    for (mut brawl, health, mut heart) in &mut creatures {
        if let Some(felt) = brawl.felt {
            heart.lost(felt.saturating_sub(health.current), health.max);
        }
        brawl.felt = Some(health.current);
        heart.pass(step);
    }
    for (mut den, pack, mut heart) in &mut dens {
        let (standing, whole) = pack.0.iter().filter_map(|one| healths.get(*one).ok()).fold(
            (0u32, 0u32),
            |(standing, whole), health| {
                (
                    standing + u32::from(health.current),
                    whole + u32::from(health.max),
                )
            },
        );
        if let Some(felt) = den.felt {
            let narrow = |of: u32| of.min(u32::from(u16::MAX)) as u16;
            heart.lost(narrow(felt.saturating_sub(standing)), narrow(whole));
        }
        den.felt = Some(standing);
        heart.pass(step);
    }
}

/// Lets a pack's den go once the last of the pack has.
fn disband(mut commands: Commands, dens: Query<Entity, (With<Den>, Without<Pack>)>) {
    for den in &dens {
        commands.entity(den).despawn();
    }
}

/// Every creature out of a fight a while mends to whole, over
/// [`rareicon_world::fight::MENDS_IN`].
fn mend(
    time: Res<Time<Fixed>>,
    mut creatures: Query<(&mut Brawl, &Conduct, &mut Health), Without<Slain>>,
) {
    use rareicon_world::fight::{MENDS_AFTER, MENDS_IN};
    let step = time.delta_secs();
    for (mut brawl, conduct, mut health) in &mut creatures {
        if conduct.engaged() || brawl.winding.is_some() || brawl.riled > 0.0 {
            brawl.calm = 0.0;
            brawl.mending = 0.0;
            continue;
        }
        brawl.calm += step;
        if brawl.calm < MENDS_AFTER || health.current >= health.max || health.is_dead() {
            continue;
        }
        brawl.mending += f32::from(health.max) * step / MENDS_IN;
        let whole = brawl.mending.floor();
        if whole >= 1.0 {
            brawl.mending -= whole;
            health.restore(whole as u32);
        }
    }
}

/// A slime shrinks as it splits; everything else is full size, a pack's
/// brood counting only which of it this is.
pub(crate) fn size_of(beast: &Beast) -> f32 {
    match beast.npc.has(Trait::Splits) {
        true => slime_size(generation_of(beast.brood)),
        false => 1.0,
    }
}

/// What walking a creature needs of it, and the two reasons not to: asleep in
/// its shell, or up out of its hole.
type Roamer = (
    &'static mut Wandering,
    &'static Position,
    &'static mut Velocity,
    &'static mut crate::navigate::Navigating,
    Has<Asleep>,
    Has<Surfaced>,
    Option<&'static Conduct>,
    &'static Beast,
    Option<&'static Tuck>,
    Option<&'static Answering>,
);

/// A creature left to wander: alive, not mid-blow and on no raid.
type Strays = (
    Without<Slain>,
    Without<Planted>,
    Without<crate::raid::Raider>,
);

/// Goals a creature rolls before it settles for staying put a while.
const TRIES: u32 = 6;

/// World pixels between two looks along a leg, under the narrowest trunk and
/// the feet round it.
const LOOKS_EVERY: f32 = 8.0;

/// Whether a creature `feet` wide walks from `from` to `goal` without coming up
/// against a trunk, a stone or goods. Rock is the route's to go round.
fn way_is_clear(from: Vec2, goal: Vec2, feet: f32, footing: &crate::ground::Footing) -> bool {
    if rareicon_world::route::blocked(from, goal, &rareicon_world::route::Unknown) {
        return true;
    }
    let looks = (from.distance(goal) / LOOKS_EVERY).ceil().max(1.0) as u32;
    (1..=looks).all(|look| {
        let on = from.lerp(goal, look as f32 / looks as f32);
        rareicon_world::structures::keep_out(on, feet) == on
            && rareicon_world::props::clear_of_props(on, feet, footing) == on
            && footing.clear_of_goods(on, feet) == on
    })
}

/// Walks each creature somewhere near where it came from. One on a raid is
/// `raid`'s to walk.
fn wander(
    time: Res<Time<Fixed>>,
    asking: crate::navigate::Asking,
    footing: crate::ground::Footing,
    mut beasts: Query<Roamer, Strays>,
) {
    let tick = asking.tick();

    for (
        mut roaming,
        at,
        mut velocity,
        mut navigating,
        asleep,
        up,
        brawl,
        beast,
        shell,
        answering,
    ) in beasts.iter_mut()
    {
        // A worm out of its hole is anchored in it, a shell shut is shut where
        // it stands, and anything in a fight is `brawl`'s to move.
        let shut = shell.is_some_and(Tuck::is_shut);
        if asleep || up || shut || brawl.is_some_and(Conduct::engaged) {
            // Where it stood at dusk is where it wakes up; the goal is dropped
            // rather than kept, or it would set off again at dawn for
            // somewhere it decided on the night before.
            roaming.goal = None;
            roaming.patrol = None;
            crate::walk::head(&mut velocity, Vec2::ZERO);
            continue;
        }
        // Gone out to what the watch sighted: down within breath of it, and
        // up again only when it is out of reach.
        if let Some(answer) = answering {
            roaming.patrol = None;
            let grounded = roaming.goal.is_none() || roaming.gait != Gait::Fly;
            roaming.answering = true;
            if roaming.goal.is_none() && rareicon_world::watch::in_breath(at.0, answer.at) {
                crate::walk::head(&mut velocity, Vec2::ZERO);
                continue;
            }
            if grounded {
                roaming.from = at.0;
            }
            roaming.gait = Gait::Fly;
            roaming.goal = Some(rareicon_world::watch::stand_off(at.0, answer.at));
        } else if roaming.answering {
            roaming.answering = false;
            roaming.goal = None;
            roaming.next = Timer::from_seconds(SETTLES, TimerMode::Once);
        }
        if let Some(patrol) = roaming.patrol {
            let patrol = patrol.passing(roaming.home, at.0);
            roaming.patrol = Some(patrol);
            roaming.goal = Some(patrol.goal(roaming.home));
        }
        if let Some(goal) = roaming.goal {
            let away = goal.distance(at.0);
            if away > 1.0 {
                let pace = match roaming.patrol {
                    Some(patrol) => patrol.pace(roaming.home, roaming.from, at.0),
                    None => rareicon_world::fauna::leg_pace(roaming.gait, roaming.from, at.0, goal),
                };
                // On the wing it goes over whatever is in the way; afoot, round
                // it, and a leg cut short by it ends where it was cut.
                if roaming.gait == Gait::Fly {
                    navigating.fly(goal, pace, tick);
                    continue;
                }
                if !navigating.stalled() {
                    navigating.roam(goal, pace, CREATURE_FEET * size_of(beast), tick);
                    continue;
                }
            }
            roaming.goal = None;
            roaming.patrol = None;
            crate::walk::head(&mut velocity, Vec2::ZERO);
            let (least, most) =
                rareicon_world::fauna::rests(roaming.home, at.0).unwrap_or((SETTLES, RESTLESS));
            let wait = least + roaming.roll() * (most - least);
            roaming.next = Timer::from_seconds(wait, TimerMode::Once);
        }

        roaming.next.tick(time.delta());
        if !roaming.next.is_finished() {
            continue;
        }

        // From home rather than from here, so a creature cannot walk away a
        // little at a time and end up in the next wood.
        let soars = beast.npc.has(Trait::Soars);
        // Kept in a town, it flies a patrol round it now and then.
        if soars && let Some(patrol) = Patrol::from(roaming.home, at.0, roaming.rolls) {
            roaming.gait = Gait::Fly;
            roaming.from = at.0;
            roaming.patrol = Some(patrol);
            roaming.goal = Some(patrol.goal(roaming.home));
            continue;
        }
        // A soaring creature flies to a roof now and then, and always home
        // from one rather than walking off it.
        if soars
            && let Some(goal) =
                rareicon_world::fauna::flight_goal(roaming.home, at.0, roaming.rolls)
        {
            roaming.gait = Gait::Fly;
            roaming.from = at.0;
            roaming.goal = Some(goal);
            continue;
        }
        // Nothing sets off for a house, a square or a tree in its way; it waits
        // and rolls again. The realm's dragon is kept to its post's ground
        // instead.
        let pen = rareicon_world::fauna::kept_to(roaming.home);
        let feet = CREATURE_FEET * size_of(beast);
        let goal = (0..TRIES).find_map(|_| {
            let goal = match pen {
                Some(pen) => {
                    rareicon_world::fauna::somewhere_in(pen, roaming.roll(), roaming.roll())
                }
                None => {
                    let turn = roaming.roll() * std::f32::consts::TAU;
                    let far = roams(soars) * (0.2 + 0.8 * roaming.roll());
                    roaming.home + Vec2::from_angle(turn) * far
                }
            };
            let fits = soars
                || (rareicon_world::fauna::wild(goal)
                    && !rareicon_world::fauna::out_of_its_depth(goal)
                    && way_is_clear(at.0, goal, feet, &footing));
            fits.then_some(goal)
        });
        let Some(goal) = goal else {
            let wait = SETTLES + roaming.roll() * (RESTLESS - SETTLES);
            roaming.next = Timer::from_seconds(wait, TimerMode::Once);
            continue;
        };
        roaming.gait = Gait::for_leg(soars, goal.distance(at.0));
        roaming.from = at.0;
        roaming.goal = Some(goal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::fauna::ROAMS;
    use rareicon_world::sheet::NpcId;

    #[test]
    fn a_creature_has_the_health_its_sheet_gives_it() {
        let beast = |kind, roll, brood| Beast::grown(kind, roll, IVec2::ZERO, brood);
        for roll in 0..sheet::BIRDS.len() as u32 {
            assert_eq!(
                u32::from(health_of(&beast(Creature::Bird, roll, 0))),
                sheet::bird(roll).max_hp as u32 * sheet::SCALE
            );
        }
        for roll in 0..sheet::SLIMES.len() as u32 {
            assert_eq!(
                u32::from(health_of(&beast(Creature::Slime, roll, 0))),
                sheet::slime(roll).max_hp as u32 * sheet::SCALE
            );
            let child = beast(Creature::Slime, roll, brood_of(0, 0));
            assert!(health_of(&child) < health_of(&beast(Creature::Slime, roll, 0)));
        }
    }

    /// A tile answers for one creature and the same one every time, or two
    /// clients told about it in different ticks draw different animals.
    #[test]
    fn a_tile_grows_one_kind_and_keeps_growing_it() {
        let mut found = 0;
        for y in -120..120 {
            for x in -120..120 {
                let tile = IVec2::new(x, y);
                let Some((kind, roll)) = generated(tile) else {
                    continue;
                };
                found += 1;
                assert_eq!(generated(tile), Some((kind, roll)));
            }
        }
        assert!(found > 0, "nothing alive in fifty-seven thousand tiles");
    }

    /// The ring is the whole of what stops a player pacing a chunk border from
    /// spawning and despawning a wood on every client nearby.
    #[test]
    fn a_chunk_is_emptied_further_out_than_it_is_stocked() {
        const { assert!(KEEPS > STOCKS) };
    }

    /// It strays from where it was generated rather than from where it is, so
    /// a long walk cannot carry it into the next wood a step at a time.
    #[test]
    fn a_creature_stays_within_reach_of_where_it_grew() {
        let home = Vec2::new(400.0, -250.0);
        let mut roaming = Wandering::new(home, IVec2::new(25, -16), 0);
        for _ in 0..200 {
            let turn = roaming.roll() * std::f32::consts::TAU;
            let far = ROAMS * (0.2 + 0.8 * roaming.roll());
            let goal = home + Vec2::from_angle(turn) * far;
            assert!(
                goal.distance(home) <= ROAMS + 0.001,
                "{goal} is {} from home",
                goal.distance(home)
            );
        }
    }

    /// Only the worm is under the ground, so only the worm has anywhere to
    /// come up from; only the turtle has a shell to sleep in; only a slime
    /// comes apart; and a party fights only what its faction says is a foe.
    #[test]
    fn a_creature_is_marked_with_what_its_row_says_it_does() {
        let mut app = App::new();
        app.add_observer(mmorpg_net::dim2::mark_beast);
        let mut grow = |kind| {
            app.world_mut()
                .spawn(Beast::grown(kind, 0, IVec2::ZERO, 0))
                .id()
        };
        let (worm, turtle, slime, bird) = (
            grow(Creature::Worm),
            grow(Creature::Turtle),
            grow(Creature::Slime),
            grow(Creature::Bird),
        );
        app.world_mut().flush();
        let has = |who: Entity, burrows: bool, shell: bool, splits: bool, foe: bool| {
            let world = app.world();
            assert_eq!(world.get::<Burrows>(who).is_some(), burrows);
            assert_eq!(world.get::<Shell>(who).is_some(), shell);
            assert_eq!(world.get::<Splits>(who).is_some(), splits);
            assert_eq!(world.get::<rareicon_world::marks::Foe>(who).is_some(), foe);
        };
        has(worm, true, false, false, true);
        has(turtle, false, true, false, false);
        has(slime, false, false, true, true);
        has(bird, false, false, false, false);
    }

    /// A fight with one body in it, ticked the way the server ticks it.
    fn a_fight(kind: Creature, apart: f32) -> (App, Entity, Entity) {
        a_fight_near(kind, apart, Vec2::new(2000.0, 2000.0))
    }

    /// [`a_fight`] on the first open ground north of `near`, so a chase is
    /// not a test of the router.
    fn a_fight_near(kind: Creature, apart: f32, near: Vec2) -> (App, Entity, Entity) {
        let mut app = a_world(3.5);
        app.add_plugins(MinimalPlugins)
            .add_message::<Landed>()
            .init_resource::<crate::route::Routes>()
            .add_plugins(crate::near::NearPlugin)
            .add_systems(
                FixedUpdate,
                (
                    mmorpg_net::dim2::unplant,
                    tuck,
                    shaken,
                    crate::conduct::decide,
                    brawl,
                    mend,
                    crate::combat::recover,
                    crate::combat::land,
                )
                    .chain()
                    .after(crate::near::NearSet)
                    .in_set(crate::navigate::NavSet::Decide),
            )
            .add_plugins(crate::navigate::NavPlugin);
        app.world_mut().resource_mut::<crate::near::Near>().waits = true;
        let here = (0..64)
            .map(|row| near + Vec2::new(0.0, row as f32 * 16.0))
            .find(|here| {
                !rareicon_world::route::blocked(
                    *here,
                    *here + Vec2::new(apart, 0.0),
                    &rareicon_world::route::Unknown,
                )
            })
            .expect("no open ground to fight on");
        let beast = app
            .world_mut()
            .spawn((
                Beast::grown(kind, 0, world_to_tile(here), 0),
                Position(here),
                Velocity(Vec2::ZERO),
                Health::full(1000),
            ))
            .id();
        let player = app
            .world_mut()
            .spawn((
                PlayerId(1),
                Position(here + Vec2::new(apart, 0.0)),
                Health::full(1000),
            ))
            .id();
        app.world_mut().flush();
        (app, beast, player)
    }

    fn fight_for(app: &mut App, seconds: f32) {
        let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
        for _ in 0..(seconds / step) as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut().run_schedule(FixedUpdate);
            app.world_mut().flush();
        }
    }

    fn health(app: &App, who: Entity) -> u16 {
        app.world().get::<Health>(who).unwrap().current
    }

    /// Rareford's watch sights a demonic slime by its castle gate, and the
    /// realm's dragon flies out from its pit, comes down within breath of it
    /// and breathes on it.
    #[test]
    fn the_dragon_answers_what_its_watch_sights() {
        use rareicon_world::watch::{BREATH_REACHES, in_breath, posts};
        let mut app = a_world(3.5);
        app.add_plugins(MinimalPlugins)
            .add_message::<Landed>()
            .init_resource::<crate::route::Routes>()
            .add_systems(Startup, rareicon_world::watch::raise)
            .add_systems(
                FixedUpdate,
                (
                    crate::watch::keep_watch,
                    crate::watch::dispatch,
                    crate::watch::aim,
                    wander,
                    crate::watch::breathe,
                    crate::combat::land,
                )
                    .chain()
                    .in_set(crate::navigate::NavSet::Decide),
            )
            .add_plugins(crate::navigate::NavPlugin);
        let (born, npc) = rareicon_world::fauna::posts()
            .iter()
            .next()
            .map(|(born, npc)| (*born, *npc))
            .expect("the realm's dragon");
        let home = (born.as_vec2() + Vec2::splat(0.5)) * 16.0;
        let dragon = app
            .world_mut()
            .spawn((
                Beast {
                    npc,
                    born,
                    brood: 0,
                },
                Position(home),
                Velocity(Vec2::ZERO),
                Health::full(5000),
                Wandering::new(home, born, 0),
            ))
            .id();
        // The dragon keeps its post in Rareford and answers that town's watch.
        let lookout = posts()
            .iter()
            .find(|post| rareicon_world::settlement::settlements()[post.town].slug == "rareford")
            .expect("a watch")
            .lookout;
        let there = lookout + Vec2::new(0.0, -160.0);
        let slime = app
            .world_mut()
            .spawn((
                Beast {
                    npc: NpcId::of("demonic-slime"),
                    born: world_to_tile(there),
                    brood: 0,
                },
                Position(there),
                Health::full(1000),
            ))
            .id();
        app.update();
        fight_for(&mut app, 40.0);
        let at = app.world().get::<Position>(dragon).unwrap().0;
        assert!(
            in_breath(at, there),
            "{} tiles off, past its {BREATH_REACHES}",
            at.distance(there) / 16.0
        );
        assert!(health(&app, slime) < 1000, "never breathed on it");
    }

    /// Online a slime closes and strikes, as alone.
    #[test]
    fn a_slime_closes_on_a_player_and_strikes() {
        let (mut app, slime, player) = a_fight(Creature::Slime, 100.0);
        fight_for(&mut app, 4.0);
        assert!(health(&app, player) < 1000, "the slime never landed a blow");
        let near = app.world().get::<Position>(slime).unwrap().0;
        let there = app.world().get::<Position>(player).unwrap().0;
        assert!(
            near.distance(there) <= 22.0,
            "it struck from {}",
            near.distance(there)
        );
    }

    fn goal(app: &App, who: Entity) -> Goal {
        app.world().get::<Conduct>(who).unwrap().goal
    }

    /// Only a row tagged `routs` is given a heart to lose.
    #[test]
    fn a_heart_is_the_rows_to_give() {
        assert!(NpcId::of("wolf").routs());
        assert!(NpcId::of("dusk-bat").routs());
        for wild in ["demonic-slime", "garden-worm", "box-turtle", "dragon"] {
            assert!(!NpcId::of(wild).routs(), "{wild} routs");
        }
        let (app, slime, _) = a_fight(Creature::Slime, 20.0);
        assert!(app.world().get::<Heart>(slime).is_none());
    }

    /// A creature with a heart breaks once badly hurt, lets its quarry be and
    /// comes back to the fight once it has rallied; one without fights on
    /// under the same wound.
    #[test]
    fn a_creature_with_a_heart_breaks_when_hurt_and_one_without_fights_on() {
        let (mut app, slime, player) = a_fight(Creature::Slime, 20.0);
        let at = app.world().get::<Position>(slime).unwrap().0;
        let shaken = app
            .world_mut()
            .spawn((
                Beast::grown(Creature::Slime, 0, world_to_tile(at), 0),
                Position(at + Vec2::new(0.0, 8.0)),
                Velocity(Vec2::ZERO),
                Health::full(1000),
                Heart::default(),
            ))
            .id();
        app.world_mut().flush();
        let broken = |app: &App| app.world().get::<Heart>(shaken).unwrap().broken();
        fight_for(&mut app, 1.0);
        assert!(!broken(&app));
        assert_eq!(goal(&app, shaken), Goal::Fight(player));
        for body in [shaken, slime] {
            app.world_mut().get_mut::<Health>(body).unwrap().current = 250;
        }
        fight_for(&mut app, 0.5);
        assert!(broken(&app), "three quarters of it gone and it held");
        assert_ne!(goal(&app, shaken), Goal::Fight(player));
        assert_eq!(
            goal(&app, slime),
            Goal::Fight(player),
            "the heartless broke"
        );
        app.world_mut().entity_mut(slime).despawn();
        let quiet = health(&app, player);
        fight_for(&mut app, 3.0);
        assert_eq!(health(&app, player), quiet, "a broken creature bit");
        let mut waited = 0.0;
        while broken(&app) && waited < 120.0 {
            fight_for(&mut app, 1.0);
            waited += 1.0;
        }
        assert!(!broken(&app), "it never rallied");
        fight_for(&mut app, 2.0);
        assert_eq!(
            goal(&app, shaken),
            Goal::Fight(player),
            "it rallied and stayed away"
        );
    }

    /// The wolf is the first wild fighter that routs, and it runs in a pack.
    #[test]
    fn a_wolf_fights_routs_and_runs_in_a_pack() {
        let wolf = NpcId::of("wolf");
        let fighter = wolf.fighter().expect("the wolf has no fight in its row");
        assert!(wolf.routs());
        assert!(fighter.chase.is_some(), "a routed wolf would only stand");
        assert_eq!(rareicon_world::fauna::kind_of(wolf), Some(Creature::Wolf));
    }

    /// A pack is put out round its den sharing one heart, none of it with a
    /// heart of its own, and its den goes with the last of it.
    #[test]
    fn a_den_puts_out_a_pack_that_shares_a_heart() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = a_world(3.5);
        app.add_systems(Update, disband);
        let roll = 5;
        let first = app
            .world_mut()
            .run_system_once(
                move |mut commands: Commands,
                      mut parish: ResMut<Parish>,
                      mut allocator: ResMut<RoomAllocator>| {
                    put_out(
                        &mut commands,
                        &mut parish,
                        &mut allocator,
                        IVec2::new(-20, 33),
                        Creature::Wolf,
                        roll,
                    )
                },
            )
            .unwrap();
        app.world_mut().flush();
        let den = app.world().get::<InPack>(first).unwrap().0;
        let pack = app.world().get::<Pack>(den).unwrap().0.clone();
        assert_eq!(pack.len() as u32, rareicon_world::fauna::pack_of(roll));
        assert!(app.world().get::<Heart>(den).is_some());
        let mut broods = Vec::new();
        for wolf in &pack {
            assert!(
                app.world().get::<Heart>(*wolf).is_none(),
                "a heart of its own"
            );
            assert!(app.world().get::<Brawl>(*wolf).is_some());
            let beast = app.world().get::<Beast>(*wolf).unwrap();
            assert_eq!(size_of(beast), 1.0);
            broods.push(beast.brood);
        }
        broods.dedup();
        assert_eq!(broods.len(), pack.len(), "two of a pack answer to one name");
        for wolf in pack {
            app.world_mut().entity_mut(wolf).remove::<InPack>();
        }
        app.update();
        assert!(
            app.world().get_entity(den).is_err(),
            "the den outlived its pack"
        );
    }

    /// Where a den on `tile` puts its pack out.
    fn a_pack_out_at(tile: IVec2, roll: u32) -> Vec<Vec2> {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = a_world(3.5);
        app.world_mut()
            .run_system_once(
                move |mut commands: Commands,
                      mut parish: ResMut<Parish>,
                      mut allocator: ResMut<RoomAllocator>| {
                    put_out(
                        &mut commands,
                        &mut parish,
                        &mut allocator,
                        tile,
                        Creature::Wolf,
                        roll,
                    );
                },
            )
            .unwrap();
        app.world_mut().flush();
        let world = app.world_mut();
        world
            .query_filtered::<&Position, With<InPack>>()
            .iter(world)
            .map(|at| at.0)
            .collect()
    }

    /// A pack of four, the first of it to the den's east, beside `bad` ground.
    fn keeps_off(bad: impl Fn(IVec2) -> bool) {
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * 16.0;
        let den = (-300..300)
            .flat_map(|y| (-300..300).map(move |x| IVec2::new(x, y)))
            .find(|tile| bad(*tile + IVec2::X) && lairs(middle(*tile)))
            .expect("no such ground to den beside");
        let pack = a_pack_out_at(den, 5);
        assert_eq!(pack.len(), 4);
        for at in &pack {
            assert!(lairs(*at), "a wolf put down at {at}, its den {den}");
        }
        assert!(pack.contains(&(middle(den) + Vec2::X * PACK_SPREAD / 2.0)));
        assert_eq!(pack, a_pack_out_at(den, 5));
    }

    #[test]
    fn a_pack_beside_water_is_put_down_dry() {
        keeps_off(rareicon_world::terrain::is_water);
    }

    #[test]
    fn a_pack_beside_a_cliff_is_put_down_off_it() {
        use rareicon_world::{height::walkable, terrain::is_water};
        keeps_off(|tile| !is_water(tile) && !walkable(tile));
    }

    #[test]
    fn a_pack_beside_a_building_is_put_down_outside_it() {
        use rareicon_world::{height::walkable, structures::covers, terrain::is_water};
        keeps_off(|tile| !is_water(tile) && walkable(tile) && covers(tile));
    }

    /// One badly hurt breaks the biggest pack a den runs, those nobody touched
    /// with it; let be, it rallies together and comes back.
    #[test]
    fn a_pack_breaks_together_and_comes_back_together() {
        let (mut app, hurt, player) = a_fight(Creature::Wolf, 20.0);
        let at = app.world().get::<Position>(hurt).unwrap().0;
        let will = NpcId::of("wolf").will().map(|will| will as f32);
        let den = app
            .world_mut()
            .spawn((Den::default(), Heart::of_will(will)))
            .id();
        app.world_mut().entity_mut(hurt).insert(InPack(den));
        let mut wolf = |off: f32| {
            app.world_mut()
                .spawn((
                    Beast::grown(Creature::Wolf, 0, world_to_tile(at), off as u16),
                    Position(at + Vec2::new(0.0, off * 8.0)),
                    Velocity(Vec2::ZERO),
                    Health::full(1000),
                    InPack(den),
                ))
                .id()
        };
        let untouched = [wolf(1.0), wolf(2.0), wolf(3.0)];
        app.world_mut().flush();
        let pack = [hurt, untouched[0], untouched[1], untouched[2]];
        assert_eq!(pack.len() as u32, rareicon_world::fauna::PACK_MOST);
        let broken = |app: &App| app.world().get::<Heart>(den).unwrap().broken();
        fight_for(&mut app, 1.0);
        assert!(!broken(&app));
        for wolf in pack {
            assert_eq!(goal(&app, wolf), Goal::Fight(player));
        }
        app.world_mut().get_mut::<Health>(hurt).unwrap().current = 200;
        fight_for(&mut app, 0.5);
        assert!(broken(&app), "one of it badly hurt and the pack held");
        for wolf in pack {
            assert_ne!(goal(&app, wolf), Goal::Fight(player), "{wolf} fought on");
        }
        let quiet = health(&app, player);
        fight_for(&mut app, 3.0);
        assert_eq!(health(&app, player), quiet, "a broken wolf bit");
        let mut waited = 0.0;
        while broken(&app) && waited < 120.0 {
            fight_for(&mut app, 1.0);
            waited += 1.0;
        }
        assert!(!broken(&app), "it never rallied");
        fight_for(&mut app, 2.0);
        for wolf in untouched {
            assert_eq!(
                goal(&app, wolf),
                Goal::Fight(player),
                "the pack rallied and stayed away"
            );
        }
    }

    /// Led off past twice its leash from home, a slime takes up nobody new
    /// however near they stand.
    #[test]
    fn a_slime_far_from_home_takes_nobody_up() {
        let (mut app, slime, player) = a_fight(Creature::Slime, 20.0);
        let fighter = NpcId::of(rareicon_world::sheet::SLIMES[0])
            .fighter()
            .unwrap();
        let home = app.world().get::<Conduct>(slime).unwrap().post;
        let far = home + Vec2::new(0.0, fighter.leash * crate::conduct::STRAYS + 64.0);
        app.world_mut().get_mut::<Position>(slime).unwrap().0 = far;
        app.world_mut().get_mut::<Position>(player).unwrap().0 = far + Vec2::new(20.0, 0.0);
        fight_for(&mut app, 2.0);
        assert_eq!(goal(&app, slime), Goal::Idle, "it fought on far from home");
        assert_eq!(health(&app, player), 1000);
    }

    /// Out of a fight it mends to whole; in one it does not.
    #[test]
    fn a_slime_mends_once_its_fight_is_over_and_not_before() {
        use rareicon_world::fight::{MENDS_AFTER, MENDS_IN};
        let (mut app, slime, player) = a_fight(Creature::Slime, 20.0);
        app.world_mut().get_mut::<Health>(slime).unwrap().current = 300;
        fight_for(&mut app, MENDS_AFTER + 1.0);
        assert_eq!(goal(&app, slime), Goal::Fight(player));
        assert_eq!(health(&app, slime), 300, "it mended in a fight");

        app.world_mut().get_mut::<Position>(player).unwrap().0 += Vec2::new(4000.0, 0.0);
        fight_for(&mut app, MENDS_AFTER * 0.5);
        assert_eq!(health(&app, slime), 300, "it mended the moment it let go");
        fight_for(&mut app, MENDS_AFTER * 0.5 + MENDS_IN + 0.5);
        assert_eq!(health(&app, slime), 1000, "it never mended");
    }

    /// A body on the ground is left be.
    #[test]
    fn a_slime_leaves_a_downed_body_be() {
        let (mut app, _, player) = a_fight(Creature::Slime, 20.0);
        app.world_mut()
            .entity_mut(player)
            .insert(mmorpg_net::dim2::Downed::at(
                rareicon_world::WorldTime::default(),
            ));
        fight_for(&mut app, 3.0);
        assert_eq!(health(&app, player), 1000, "it bit somebody on the ground");
    }

    /// A slime after one body turns on another who strikes it, while the
    /// first is out of its reach.
    #[test]
    fn a_slime_turns_on_whoever_strikes_it() {
        let (mut app, slime, after) = a_fight(Creature::Slime, 100.0);
        let at = app.world().get::<Position>(slime).unwrap().0;
        let striker = app
            .world_mut()
            .spawn((
                PlayerId(2),
                Position(at - Vec2::new(120.0, 0.0)),
                Health::full(1000),
            ))
            .id();
        fight_for(&mut app, 0.2);
        assert_eq!(goal(&app, slime), Goal::Fight(after));
        app.world_mut().write_message(Landed {
            from: striker,
            on: slime,
            hurt: 1,
            venom: None,
            bleed: None,
        });
        fight_for(&mut app, 0.2);
        assert_eq!(
            goal(&app, slime),
            Goal::Fight(striker),
            "it ignored its attacker"
        );
    }

    /// Everybody arrives in the town, and a slime there stood beside them for
    /// good: no creature is kept out of a town, and alone one fights in it.
    #[test]
    fn a_slime_in_town_comes_for_a_player_as_it_does_alone() {
        let (middle, _) = mmorpg_net::dim2::SANCTUARIES[0];
        let (mut app, _, player) = a_fight_near(Creature::Slime, 60.0, middle + Vec2::splat(64.0));
        assert!(mmorpg_net::dim2::in_sanctuary(
            app.world().get::<Position>(player).unwrap().0
        ));
        fight_for(&mut app, 4.0);
        assert!(health(&app, player) < 1000, "the slime never landed a blow");
    }

    /// The shell lends its armour once shut, and not with the head out.
    #[test]
    fn a_turtle_shut_against_somebody_near_turns_more_of_a_blow() {
        use rareicon_world::fight::{SHELL_SHUTS_IN, SNAP_OPENS_FOR};

        let turtle = NpcId::of("box-turtle").fighter().unwrap();
        let (mut app, shell, player) = a_fight(Creature::Turtle, turtle.aggro * 3.0);
        let blow = |app: &mut App| {
            let before = health(app, shell);
            app.world_mut().write_message(Landed {
                from: player,
                on: shell,
                hurt: 50,
                venom: None,
                bleed: None,
            });
            fight_for(app, 1.0 / f32::from(mmorpg_net::TICK_HZ));
            before - health(app, shell)
        };
        fight_for(&mut app, 0.2);
        assert!(
            app.world().get::<Tucked>(shell).is_none(),
            "it hid from nobody"
        );
        let open = blow(&mut app);

        let near =
            app.world().get::<Position>(shell).unwrap().0 + Vec2::new(turtle.reach / 2.0, 0.0);
        app.world_mut().get_mut::<Position>(player).unwrap().0 = near;
        fight_for(&mut app, rareicon_world::fight::RECOVERY);
        assert!(app.world().get::<Tucked>(shell).is_some(), "it never shut");
        fight_for(&mut app, SHELL_SHUTS_IN);
        // Struck, so riled, and it snaps from inside the shell; past the snap
        // the shell is shut again.
        assert!(
            turtle.every > SNAP_OPENS_FOR * 2.0,
            "it snaps again before the first is in"
        );
        fight_for(&mut app, SNAP_OPENS_FOR + 0.1);
        let shut = *app.world().get::<Tuck>(shell).unwrap();
        assert!(shut.armor() > 0, "{shut:?}");
        let tucked = blow(&mut app);
        assert!(tucked < open, "shut it took {tucked}, open {open}");
    }

    /// Asleep it is in its shell with nobody near, and not marked as hiding
    /// from anybody.
    #[test]
    fn a_turtle_asleep_is_in_its_shell() {
        let turtle = NpcId::of("box-turtle").fighter().unwrap();
        let (mut app, shell, _) = a_fight(Creature::Turtle, turtle.aggro * 3.0);
        app.world_mut().entity_mut(shell).insert(Asleep);
        fight_for(&mut app, rareicon_world::fight::SHELL_SHUTS_IN + 0.1);
        assert!(app.world().get::<Tuck>(shell).unwrap().armor() > 0);
        assert!(app.world().get::<Tucked>(shell).is_none());
    }

    /// A turtle answers a blow and starts nothing.
    #[test]
    fn a_turtle_snaps_only_once_it_has_been_struck() {
        let (mut app, turtle, player) = a_fight(Creature::Turtle, 10.0);
        fight_for(&mut app, 3.0);
        assert_eq!(health(&app, player), 1000, "it snapped unprovoked");

        app.world_mut().write_message(Landed {
            from: player,
            on: turtle,
            hurt: 10,
            venom: None,
            bleed: None,
        });
        fight_for(&mut app, 2.0);
        assert!(health(&app, player) < 1000, "struck, and it did not answer");
    }

    /// Long enough for a creature to ask who is near, hear, and begin a blow.
    const HEARD: f32 = 4.0 / mmorpg_net::TICK_HZ as f32;

    /// A blow lands partway through the swing, as the art draws it, so it can
    /// be seen coming and stepped out of.
    #[test]
    fn a_blow_lands_after_its_windup_and_can_be_stepped_out_of() {
        let slime = NpcId::of(sheet::SLIMES[0]).fighter().unwrap();
        let (mut app, beast, player) = a_fight(Creature::Slime, slime.reach / 2.0);
        fight_for(&mut app, HEARD);
        assert!(
            app.world().get::<Gnashed>(beast).unwrap().count > 0,
            "it never began a blow"
        );
        assert_eq!(health(&app, player), 1000, "it landed before its windup");
        fight_for(&mut app, slime.windup);
        assert!(health(&app, player) < 1000, "the blow never landed");

        let (mut app, beast, player) = a_fight(Creature::Slime, slime.reach / 2.0);
        fight_for(&mut app, HEARD);
        assert!(app.world().get::<Gnashed>(beast).unwrap().count > 0);
        app.world_mut().get_mut::<Position>(player).unwrap().0 +=
            Vec2::new(slime.reach * slime.misses_past + 2.0, 0.0);
        fight_for(&mut app, slime.windup);
        assert_eq!(health(&app, player), 1000, "a blow stepped out of landed");
    }

    /// Teeth no more cross a rim than steel does, and the same bite on level
    /// ground lands.
    #[test]
    fn a_bite_across_a_rim_is_stopped_and_on_level_ground_lands() {
        let slime = NpcId::of(sheet::SLIMES[0]).fighter().unwrap();
        let gap = slime.reach;
        for across_a_rim in [false, true] {
            let (from, on) = crate::combat::a_blow_apart(gap, across_a_rim);
            let (mut app, beast, player) = a_fight(Creature::Slime, gap);
            app.world_mut().get_mut::<Position>(beast).unwrap().0 = from;
            app.world_mut().get_mut::<Position>(player).unwrap().0 = on;
            app.world_mut().get_mut::<Brawl>(beast).unwrap().winding = Some((player, 0.0));
            fight_for(&mut app, 0.1);
            let messages = app.world().resource::<Messages<Landed>>();
            let landed = messages
                .get_cursor()
                .read(messages)
                .filter(|bite| bite.from == beast && bite.on == player)
                .count();
            match across_a_rim {
                false => assert!(landed > 0, "a bite on level ground never landed"),
                true => assert_eq!(landed, 0, "a bite landed across a rim"),
            }
        }
    }

    /// A quarry in reach across a rim is gone round to, not bitten at from
    /// the lip: from just over a tile off, nearer than a creature stops short
    /// of one.
    #[test]
    fn a_slime_goes_round_a_rim_to_a_player_across_it() {
        let slime = NpcId::of(sheet::SLIMES[0]).fighter().unwrap();
        let (from, on) = crate::combat::a_rim_with_a_way_round(
            rareicon_world::TILE_SIZE as f32 + 1.0,
            |_, _| slime.chase_budget(),
            rareicon_world::route::Walker::Beast,
        );
        let (mut app, beast, player) = a_fight(Creature::Slime, slime.reach);
        app.add_plugins(crate::route::RoutePlugin);
        app.world_mut().get_mut::<Position>(beast).unwrap().0 = from;
        app.world_mut().get_mut::<Position>(player).unwrap().0 = on;
        app.world_mut().get_mut::<Conduct>(beast).unwrap().post = from;
        crate::route::routed_for(&mut app, 90);
        assert_eq!(
            goal(&app, beast),
            Goal::Fight(player),
            "it let the player go"
        );
        let at = app.world().get::<Position>(beast).unwrap().0;
        assert!(
            health(&app, player) < 1000 || at.distance(from) > 16.0,
            "it stood at the rim, {} from where it began",
            at.distance(from)
        );
    }

    /// A player sees a blow begin late, so one at a player waits a beat more
    /// before it is judged: a step out just after the wind-up is still in
    /// time. A body nobody steers gets no such beat.
    #[test]
    fn a_player_who_saw_the_blow_late_can_still_step_out_of_it() {
        let slime = NpcId::of(sheet::SLIMES[0]).fighter().unwrap();
        let stepped = |app: &mut App, player: Entity| {
            fight_for(app, HEARD);
            fight_for(app, slime.windup);
            app.world_mut().get_mut::<Position>(player).unwrap().0 +=
                Vec2::new(slime.reach * slime.misses_past + 2.0, 0.0);
            fight_for(app, rareicon_world::fight::SEEN_LATE);
        };
        let (mut app, _, player) = a_fight(Creature::Slime, slime.reach / 2.0);
        app.world_mut()
            .entity_mut(player)
            .insert(mmorpg_net::dim2::Driven);
        stepped(&mut app, player);
        assert_eq!(
            health(&app, player),
            1000,
            "it was in time and still bitten"
        );

        let (mut app, _, player) = a_fight(Creature::Slime, slime.reach / 2.0);
        stepped(&mut app, player);
        assert!(
            health(&app, player) < 1000,
            "a body nobody steers had a beat"
        );
    }

    /// Stood still until the bite has played out, so a quarry that steps off
    /// mid-bite is not chased by a slime still drawn biting.
    #[test]
    fn a_creature_finishes_its_bite_before_it_gives_chase() {
        let slime = NpcId::of(sheet::SLIMES[0]).fighter().unwrap();
        assert!(slime.blow > slime.windup, "a bite that ends as it lands");
        let (mut app, beast, player) = a_fight(Creature::Slime, slime.reach / 2.0);
        fight_for(&mut app, HEARD);
        assert!(app.world().get::<Gnashed>(beast).unwrap().count > 0);
        let from = app.world().get::<Position>(beast).unwrap().0;
        app.world_mut().get_mut::<Position>(player).unwrap().0 +=
            Vec2::new(slime.reach * slime.misses_past + 2.0, 0.0);

        fight_for(&mut app, slime.blow - HEARD);
        assert_eq!(
            app.world().get::<Position>(beast).unwrap().0,
            from,
            "it slid after them mid-bite"
        );
        fight_for(&mut app, 1.0);
        assert!(
            app.world().get::<Position>(beast).unwrap().0 != from,
            "it never gave chase once the bite was done"
        );
    }

    /// A blow is counted with what it was aimed at, so every screen turns the
    /// slime to whoever it bit rather than the way it last walked.
    #[test]
    fn a_creatures_blow_carries_its_aim() {
        let slime = NpcId::of(sheet::SLIMES[0]).fighter().unwrap();
        let (mut app, beast, player) = a_fight(Creature::Slime, slime.reach / 2.0);
        let from = app.world().get::<Position>(beast).unwrap().0;
        let aim = Vec2::new(-1.0, 1.0).normalize();
        app.world_mut().get_mut::<Position>(player).unwrap().0 = from + aim * slime.reach / 2.0;
        fight_for(&mut app, HEARD);
        let gnashed = *app.world().get::<Gnashed>(beast).unwrap();
        assert_eq!(gnashed.count, 1, "it never began a blow");
        assert!(
            gnashed.toward.abs_diff_eq(aim, 1e-4),
            "it bit toward {:?}, not at the player",
            gnashed.toward
        );
    }

    /// Up only for a fight, and its bite carries the venom its row says.
    #[test]
    fn a_worm_comes_up_for_a_fight_and_its_bite_poisons() {
        let (mut app, worm, player) = a_fight(Creature::Worm, 10.0);
        fight_for(&mut app, 2.0);
        assert!(
            app.world().get::<Surfaced>(worm).is_some(),
            "it stayed down"
        );
        assert!(health(&app, player) < 1000, "it never bit");
        assert!(
            app.world()
                .get::<mmorpg_net::dim2::Afflicted>(player)
                .is_some_and(|on| on.course(mmorpg_net::dim2::Condition::Venom).is_some()),
            "the bite carried no venom"
        );

        app.world_mut().get_mut::<Position>(player).unwrap().0 += Vec2::new(500.0, 0.0);
        fight_for(&mut app, 0.5);
        assert!(
            app.world().get::<Surfaced>(worm).is_none(),
            "it stayed up with nobody near"
        );
    }

    fn a_world(days: f64) -> App {
        let mut app = App::new();
        app.add_message::<Worked>()
            .init_resource::<Ground>()
            .init_resource::<Stocked>()
            .init_resource::<Parish>()
            .init_resource::<RoomAllocator>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(rareicon_world::clock::WorldTime::from_days(days)))
            .add_observer(mmorpg_net::dim2::mark_beast)
            .add_observer(arm);
        app
    }

    fn a_worm(app: &mut App, born: IVec2, health: u16) -> Entity {
        app.world_mut()
            .spawn((
                Beast::grown(Creature::Worm, 0, born, 0),
                Position(born.as_vec2() * 16.0),
                Wandering::new(born.as_vec2() * 16.0, born, 0),
                Velocity(Vec2::X),
                Health {
                    current: health,
                    max: 8,
                },
                Surfaced,
            ))
            .id()
    }

    fn a_tile_growing(kind: Creature) -> IVec2 {
        (0..400)
            .flat_map(|y| (0..400).map(move |x| IVec2::new(x, y)))
            .find(|tile| generated(*tile).is_some_and(|(grown, _)| grown == kind))
            .expect("none of its kind in a hundred and sixty thousand tiles")
    }

    /// A worm killed was despawned on the tick it died, so it never sank back
    /// into its hole and there was no hole left to turn over.
    #[test]
    fn a_killed_worm_lies_in_its_hole_rather_than_vanishing() {
        let born = a_tile_growing(Creature::Worm);
        let mut app = a_world(3.5);
        app.add_systems(Update, reap);
        let worm = a_worm(&mut app, born, 0);
        app.update();

        let body = app.world().entity(worm);
        assert!(body.contains::<Slain>(), "it was not laid down");
        assert!(!body.contains::<Surfaced>(), "a dead worm is still up");
        assert_eq!(body.get::<Velocity>().unwrap().0, Vec2::ZERO);
        assert!(
            app.world().resource::<Ground>().removed(born),
            "its tile would be stocked again"
        );
    }

    /// Each record resends its chunk, so a slime's brood dying one after
    /// another, or a slime put somewhere generation never grew one, records
    /// nothing more.
    #[test]
    fn a_death_already_on_the_ground_changes_no_chunk() {
        let born = a_tile_growing(Creature::Slime);
        let mut app = a_world(3.5);
        app.add_systems(Update, reap);
        let dead = |app: &mut App, born: IVec2, brood: u16| {
            app.world_mut().spawn((
                Beast::grown(Creature::Slime, 0, born, brood),
                Velocity(Vec2::ZERO),
                Health { current: 0, max: 8 },
            ));
            app.update();
            let changed = app.world().resource::<Ground>().changed().count();
            app.world_mut().resource_mut::<Ground>().settled();
            changed
        };

        assert_eq!(
            dead(&mut app, born, 0),
            1,
            "the slime it grew went unrecorded"
        );
        assert!(app.world().resource::<Ground>().removed(born));
        assert_eq!(
            dead(&mut app, born, brood_of(0, 0)),
            0,
            "its brood resent it"
        );
        assert_eq!(
            dead(&mut app, born, brood_of(0, 1)),
            0,
            "its brood resent it"
        );

        let elsewhere = (0..400)
            .map(|x| IVec2::new(x, -7))
            .find(|tile| generated(*tile).is_none())
            .expect("every tile grows something");
        assert_eq!(
            dead(&mut app, elsewhere, 0),
            0,
            "a slime put out of place was recorded"
        );
        assert!(!app.world().resource::<Ground>().removed(elsewhere));
    }

    /// A pack shares its den's tile, so one of it dying must not take the
    /// rest off the ground.
    #[test]
    fn a_den_is_cleared_only_with_the_last_of_its_pack() {
        use bevy::ecs::system::RunSystemOnce;
        let born = a_tile_growing(Creature::Wolf);
        let roll = generated(born).unwrap().1;
        let mut app = a_world(3.5);
        app.add_systems(Update, reap);
        let first = app
            .world_mut()
            .run_system_once(
                move |mut commands: Commands,
                      mut parish: ResMut<Parish>,
                      mut allocator: ResMut<RoomAllocator>| {
                    put_out(
                        &mut commands,
                        &mut parish,
                        &mut allocator,
                        born,
                        Creature::Wolf,
                        roll,
                    )
                },
            )
            .unwrap();
        app.world_mut().flush();
        let den = app.world().get::<InPack>(first).unwrap().0;
        let pack = app.world().get::<Pack>(den).unwrap().0.clone();
        let (last, rest) = pack.split_last().unwrap();
        for wolf in rest {
            app.world_mut().get_mut::<Health>(*wolf).unwrap().current = 0;
            app.update();
            assert!(
                !app.world().resource::<Ground>().removed(born),
                "the living of the pack would not be stocked again"
            );
        }
        app.world_mut().get_mut::<Health>(*last).unwrap().current = 0;
        app.update();
        assert!(app.world().resource::<Ground>().removed(born));
    }

    #[test]
    fn a_body_lies_for_a_day_and_then_goes() {
        let mut app = a_world(3.5);
        app.add_systems(Update, (reap, rot).chain());
        let worm = a_worm(&mut app, IVec2::new(40, 12), 0);
        app.update();
        app.update();
        assert!(app.world().get_entity(worm).is_ok(), "it went at once");

        app.world_mut().resource_mut::<Hours>().0 =
            rareicon_world::clock::WorldTime::from_days(3.5 + CARCASS_DAYS * 0.9);
        app.update();
        assert!(app.world().get_entity(worm).is_ok(), "it went early");

        app.world_mut().resource_mut::<Hours>().0 =
            rareicon_world::clock::WorldTime::from_days(3.5 + CARCASS_DAYS);
        app.update();
        assert!(app.world().get_entity(worm).is_err(), "it never went");
    }

    /// The hoe is swung at the hole, so the hole nearest the swing is the one
    /// turned over, and a living worm is not.
    #[test]
    fn turning_over_a_hole_takes_the_body_away() {
        let mut app = a_world(3.5);
        app.add_systems(Update, (reap, clear).chain());
        let dead = a_worm(&mut app, IVec2::new(40, 12), 0);
        let alive = a_worm(&mut app, IVec2::new(60, 12), 8);
        app.update();

        let at = app.world().get::<Position>(alive).unwrap().0;
        app.world_mut().write_message(Worked {
            deed: Deed::Till,
            at,
        });
        app.update();
        assert!(
            app.world().get_entity(alive).is_ok(),
            "a living worm was tilled"
        );
        assert!(
            app.world().get_entity(dead).is_ok(),
            "a hole out of reach of the hoe was tilled"
        );

        let at = app.world().get::<Position>(dead).unwrap().0;
        app.world_mut().write_message(Worked {
            deed: Deed::Till,
            at,
        });
        app.update();
        assert!(app.world().get_entity(dead).is_err(), "the hole was left");
    }

    /// Worked out on a worker and put out once it answers, and only once.
    #[test]
    fn a_chunk_somebody_comes_near_is_stocked_from_a_worker() {
        let tile = (0..400)
            .flat_map(|y| (0..400).map(move |x| IVec2::new(x, y)))
            .find(|tile| generated(*tile).is_some())
            .expect("nothing alive in a hundred and sixty thousand tiles");
        let coord = ChunkCoord::from_tile(tile);
        let mut app = a_world(3.5);
        app.init_resource::<Stocking>().add_systems(Update, stock);
        app.world_mut().spawn((
            PlayerId(1),
            Position((tile.as_vec2() + Vec2::splat(0.5)) * rareicon_world::TILE_SIZE as f32),
        ));
        // Cold: the search above lays no roads, so the worker lays what it needs.
        crate::waits::answered("the chunk's creatures", || {
            app.update();
            let stocked = &app.world().resource::<Stocked>().0;
            stocked.contains_key(&coord).then_some(())
        });
        let born = |app: &mut App| {
            app.world_mut()
                .query::<&Beast>()
                .iter(app.world())
                .filter(|beast| beast.born == tile)
                .count()
        };
        assert_eq!(born(&mut app), 1, "never put out");
        app.update();
        assert_eq!(born(&mut app), 1, "put out twice");
    }

    /// Asked before the place there is laid out, no creature is found on what
    /// it takes: one put out in a house stayed in it.
    #[test]
    fn nothing_is_put_out_in_a_place_not_laid_out_yet() {
        use rareicon_world::settle::network::as_a_frame;
        let mut taken = 0;
        for region in (24..36).map(|x| IVec2::new(x, -31)) {
            let Some(site) = rareicon_world::generated::kept_site(region) else {
                continue;
            };
            let (low, high) = site.bounds();
            let (low, high) = (ChunkCoord::from_tile(low).0, ChunkCoord::from_tile(high).0);
            let chunks: Vec<ChunkCoord> = (low.y..=high.y)
                .flat_map(|y| (low.x..=high.x).map(move |x| ChunkCoord(IVec2::new(x, y))))
                .collect();
            // As the tick finds it, for a sample that would show the fault.
            let early: Vec<Born> = as_a_frame(|| {
                (chunks.iter())
                    .flat_map(|chunk| creatures_in(*chunk).to_vec())
                    .collect()
            });
            let found: Vec<Born> = as_a_frame(|| {
                (chunks.iter())
                    .flat_map(|chunk| all_in(*chunk).expect("roads laid here").to_vec())
                    .collect()
            });
            let covered = |born: &&Born| rareicon_world::structures::covers(born.0);
            taken += early.iter().filter(covered).count();
            assert_eq!(found.iter().find(covered), None, "in the place at {region}");
        }
        assert!(taken > 0, "nothing would have been, so this shows nothing");
    }

    /// Before it the overlay let a tile go and nothing put its creature back
    /// until everybody had walked away and returned.
    #[test]
    fn a_creature_grows_back_in_a_chunk_somebody_stayed_in() {
        let tile = (0..400)
            .flat_map(|y| (0..400).map(move |x| IVec2::new(x, y)))
            .find(|tile| generated(*tile).is_some())
            .expect("nothing alive in a hundred and sixty thousand tiles");
        let born = |app: &mut App| {
            app.world_mut()
                .query::<&Beast>()
                .iter(app.world())
                .filter(|beast| beast.born == tile)
                .count()
        };

        let mut app = a_world(3.5);
        app.add_systems(Update, refill);
        app.world_mut().resource_mut::<Stocked>().0.insert(
            ChunkCoord::from_tile(tile),
            creatures_in(ChunkCoord::from_tile(tile)),
        );
        app.world_mut().resource_mut::<Ground>().remove(tile, 3);
        app.update();
        assert_eq!(born(&mut app), 0, "it came back while its tile was taken");

        app.world_mut()
            .resource_mut::<Ground>()
            .regrow(|_, went, _| 5 - went >= 2);
        app.world_mut().resource_mut::<Hours>().0 =
            rareicon_world::clock::WorldTime::from_days(5.1);
        app.update();
        assert_eq!(born(&mut app), 1, "it never came back");

        app.world_mut().resource_mut::<Hours>().0 =
            rareicon_world::clock::WorldTime::from_days(6.1);
        app.update();
        assert_eq!(born(&mut app), 1, "it came back twice");
    }

    /// A slime comes apart into a smaller pair, and each of those into a
    /// smaller pair again, and then no further. Each is named apart, or a
    /// blow aimed at one lands on its sibling.
    #[test]
    fn a_slime_comes_apart_twice_and_then_goes() {
        let born = IVec2::new(-20, 33);
        let at = born.as_vec2() * 16.0;
        // What a slime of `brood` leaves behind once it has died and come
        // apart. Each generation is killed in a world of its own: the pair
        // are put out replicated, and despawning one needs the whole of
        // lightyear standing behind it.
        let comes_apart = |brood: u16| {
            let mut app = a_world(3.5);
            app.add_systems(Update, (reap, rot).chain());
            let slime = Beast::grown(Creature::Slime, 0, born, brood);
            app.world_mut().spawn((
                slime,
                Position(at),
                Velocity(Vec2::ZERO),
                Wandering::new(at, born, brood),
                Health {
                    current: 0,
                    max: health_of(&slime),
                },
            ));
            app.update();
            assert_eq!(
                app.world_mut().query::<&Beast>().iter(app.world()).count(),
                1,
                "it came apart before its death was drawn"
            );
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(SLIME_COMES_APART));
            app.update();
            app.update();
            let mut left: Vec<(u16, u16)> = app
                .world_mut()
                .query::<(&Beast, &Health)>()
                .iter(app.world())
                .map(|(beast, health)| (beast.brood, health.max))
                .collect();
            left.sort();
            left
        };

        let whole = health_of(&Beast::grown(Creature::Slime, 0, born, 0));
        let pair = comes_apart(0);
        assert_eq!(pair.len(), 2, "{pair:?}");
        assert_ne!(pair[0].0, pair[1].0, "a pair with one name");
        assert!(pair.iter().all(|(_, most)| *most < whole));

        let smaller = comes_apart(pair[0].0);
        assert_eq!(smaller.len(), 2, "{smaller:?}");
        assert!(smaller.iter().all(|(_, most)| *most < pair[0].1));
        assert!(
            smaller
                .iter()
                .all(|(brood, _)| pair.iter().all(|(had, _)| had != brood)),
            "a grandchild named for one of the pair"
        );

        assert!(
            comes_apart(smaller[0].0).is_empty(),
            "the smallest came apart again"
        );
    }

    /// A creature is sent the gait it walks by, not where it stands each tick.
    #[test]
    fn a_creature_put_out_is_sent_its_gait() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = a_world(3.5);
        app.add_plugins(crate::walk::PacePlugin);
        let slime = app
            .world_mut()
            .run_system_once(
                |mut commands: Commands,
                 mut parish: ResMut<Parish>,
                 mut allocator: ResMut<RoomAllocator>| {
                    let tile = IVec2::new(-20, 33);
                    put_out(
                        &mut commands,
                        &mut parish,
                        &mut allocator,
                        tile,
                        Creature::Slime,
                        0,
                    )
                },
            )
            .unwrap();
        app.world_mut().run_schedule(FixedPostUpdate);
        app.world_mut().flush();
        assert!(
            app.world().get::<mmorpg_net::dim2::Gait>(slime).is_some(),
            "it is sent where it stands"
        );
    }

    /// The overlay lets a tile go no sooner than a day after the day it was
    /// taken on; a body still lying there then would have a new creature
    /// stocked on top of it.
    #[test]
    fn the_body_is_gone_before_its_tile_grows_back() {
        const { assert!(CARCASS_DAYS <= (rareicon_world::props::STUMP_DAYS - 1) as f64) };
    }

    /// A slime grown at a village's edge wanders about it for minutes and
    /// never sets foot on its square, its lanes or in its houses.
    /// A leg up a cliff is walked round by the creature's own route, up the
    /// way the rock allows, rather than ended at the foot of it.
    #[test]
    fn a_wander_up_a_cliff_goes_round_by_its_route() {
        let wall = Vec2::new(-2776.0, 6392.0);
        let tile = rareicon_world::TILE_SIZE as f32;
        let below = Vec2::new(wall.x, wall.y - 7.0 * tile);
        let lip = Vec2::new(wall.x, wall.y + tile);
        assert!(rareicon_world::route::blocked(
            below,
            lip,
            &rareicon_world::route::Unknown
        ));
        let mut app = a_world(3.5);
        app.add_plugins(MinimalPlugins)
            .add_plugins((crate::route::RoutePlugin, crate::navigate::NavPlugin))
            .add_systems(FixedUpdate, wander.in_set(crate::navigate::NavSet::Decide));
        let mut wandering = Wandering::new(below, world_to_tile(below), 0);
        wandering.goal = Some(lip);
        wandering.from = below;
        wandering.gait = Gait::Walk;
        let slime = app
            .world_mut()
            .spawn((
                Beast::grown(Creature::Slime, 0, world_to_tile(below), 0),
                Position(below),
                Velocity(Vec2::ZERO),
                wandering,
            ))
            .id();
        let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
        let mut closest = f32::MAX;
        for _ in 0..(90.0 / step) as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut().run_schedule(FixedFirst);
            app.world_mut().run_schedule(FixedUpdate);
            let at = app.world().get::<Position>(slime).unwrap().0;
            closest = closest.min(at.distance(lip));
            if app.world().get::<Wandering>(slime).unwrap().goal.is_none() {
                break;
            }
        }
        assert!(
            closest < tile * 2.0,
            "got no nearer than {} tiles",
            closest / tile
        );
    }

    /// A slime at the foot of a height shot from ten tiles up it, out of its
    /// notice and inside its leash, where its chase can or cannot `go_round`
    /// to the shooter. What it came to: how near the shooter it got, its goal
    /// and its health once it has had time to mend.
    fn shot_from_a_height(go_round: bool) -> (f32, Goal, u16, Entity) {
        use rareicon_world::height::{height, walkable};
        use rareicon_world::route::{Field, Unknown};
        let fighter = NpcId::of(rareicon_world::sheet::SLIMES[0])
            .fighter()
            .unwrap();
        let tile = rareicon_world::TILE_SIZE as f32;
        let centre = |at: IVec2| (at.as_vec2() + 0.5) * tile;
        let span = CHUNK_TILES as i32;
        let (below, above) = (0..64)
            .find_map(|n| {
                let chunk = ChunkCoord(IVec2::new(n % 8 - 4, n / 8 - 4) * 3);
                rareicon_world::work_out_levels(chunk);
                (0..span * span).find_map(|k| {
                    let foot = chunk.origin_tile() + IVec2::new(k % span, k / span);
                    [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y]
                        .into_iter()
                        .map(|way| foot + way * 10)
                        .find(|up| {
                            walkable(foot)
                                && walkable(*up)
                                && height(*up) > height(foot)
                                && !rareicon_world::terrain::is_water(foot)
                                && !rareicon_world::spells::breaks(
                                    centre(*up),
                                    centre(*up),
                                    centre(foot),
                                )
                                && Field::spread(*up, fighter.chase_budget(), &Unknown)
                                    .reach(centre(foot))
                                    .is_some()
                                    == go_round
                        })
                        .map(|up| (centre(foot), centre(up)))
                })
            })
            .expect("no height near the origin with ground below it");
        let mut app = a_world(3.5);
        app.add_plugins(MinimalPlugins)
            .add_message::<Landed>()
            .add_plugins((crate::near::NearPlugin, crate::route::RoutePlugin))
            .add_systems(
                FixedUpdate,
                (
                    mmorpg_net::dim2::unplant,
                    crate::conduct::decide,
                    brawl,
                    mend,
                    crate::combat::recover,
                    crate::combat::land,
                )
                    .chain()
                    .after(crate::near::NearSet)
                    .in_set(crate::navigate::NavSet::Decide),
            )
            .add_plugins(crate::navigate::NavPlugin);
        app.world_mut().resource_mut::<crate::near::Near>().waits = true;
        let slime = app
            .world_mut()
            .spawn((
                Beast::grown(Creature::Slime, 0, world_to_tile(below), 0),
                Position(below),
                Velocity(Vec2::ZERO),
                Health::full(1000),
            ))
            .id();
        let player = app
            .world_mut()
            .spawn((PlayerId(1), Position(above), Health::full(1000)))
            .id();
        app.world_mut().flush();
        app.world_mut().get_mut::<Health>(slime).unwrap().current = 500;
        app.world_mut().write_message(Landed {
            from: player,
            on: slime,
            hurt: 1,
            venom: None,
            bleed: None,
        });
        let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
        let (mut took_up, mut closest) = (false, f32::MAX);
        let seconds = rareicon_world::fight::MENDS_AFTER + rareicon_world::fight::MENDS_IN + 30.0;
        for _ in 0..(seconds / step) as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut().run_schedule(FixedFirst);
            app.world_mut().run_schedule(FixedUpdate);
            app.world_mut().flush();
            took_up |= goal(&app, slime) == Goal::Fight(player);
            let at = app.world().get::<Position>(slime).unwrap().0;
            closest = closest.min(at.distance(above));
        }
        assert!(took_up, "it never answered the shot, so it proves nothing");
        (
            closest / tile,
            goal(&app, slime),
            health(&app, slime),
            player,
        )
    }

    #[test]
    fn a_creature_shot_from_a_height_comes_up_by_the_way_round() {
        let (closest, goal, _, player) = shot_from_a_height(true);
        assert!(closest <= 2.0, "it got no nearer than {closest} tiles");
        assert_eq!(goal, Goal::Fight(player));
    }

    #[test]
    fn a_creature_shot_from_a_height_with_no_way_up_lets_go_and_mends() {
        let (closest, goal, health, _) = shot_from_a_height(false);
        assert_eq!(goal, Goal::Idle, "it stood {closest} tiles off its shooter");
        assert_eq!(health, 1000, "it never mended");
    }

    #[test]
    fn a_creature_wanders_round_a_village_rather_than_into_it() {
        let size = rareicon_world::TILE_SIZE as f32;
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * size;
        let village = &rareicon_world::settlement::settlements()[0];
        let edge = (0..village.extent.y)
            .flat_map(|y| (0..village.extent.x).map(move |x| IVec2::new(x, y)))
            .map(|off| village.origin + off)
            .filter(|tile| rareicon_world::structures::covers(*tile))
            .find_map(|tile| {
                [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y]
                    .into_iter()
                    .map(|way| middle(tile + way))
                    .find(|at| {
                        rareicon_world::fauna::wild(*at)
                            && rareicon_world::walkable(world_to_tile(*at))
                    })
            })
            .expect("a village has an edge");
        let mut app = a_world(3.5);
        app.add_plugins(MinimalPlugins)
            .add_plugins((crate::route::RoutePlugin, crate::navigate::NavPlugin))
            .add_systems(FixedUpdate, wander.in_set(crate::navigate::NavSet::Decide));
        let slime = app
            .world_mut()
            .spawn((
                Beast::grown(Creature::Slime, 0, world_to_tile(edge), 0),
                Position(edge),
                Velocity(Vec2::ZERO),
                Wandering::new(edge, world_to_tile(edge), 0),
            ))
            .id();
        let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
        let mut legs = 0;
        for _ in 0..(240.0 / step) as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut().run_schedule(FixedUpdate);
            let at = app.world().get::<Position>(slime).unwrap().0;
            assert!(
                rareicon_world::fauna::wild(at),
                "a slime on built ground at {at}"
            );
            legs += usize::from(app.world().get::<Wandering>(slime).unwrap().goal.is_some());
        }
        assert!(legs > 0, "it never set off, so it proves nothing");
    }

    /// Two creatures from two tiles do not move as one, which is what a shared
    /// stream of numbers would look like.
    #[test]
    fn two_creatures_do_not_walk_in_step() {
        let mut one = Wandering::new(Vec2::ZERO, IVec2::new(3, 4), 0);
        let mut two = Wandering::new(Vec2::ZERO, IVec2::new(5, 6), 0);
        let ones: Vec<f32> = (0..8).map(|_| one.roll()).collect();
        let twos: Vec<f32> = (0..8).map(|_| two.roll()).collect();
        assert_ne!(ones, twos);
    }

    /// Turtles where they grow, one whose reach takes in a wall and three in
    /// among trees: none walks on the spot, and few legs end against anything.
    #[test]
    fn a_turtle_neither_walks_on_the_spot_nor_keeps_running_into_things() {
        let size = rareicon_world::TILE_SIZE as f32;
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * size;
        let mut app = a_world(3.5);
        app.add_plugins(MinimalPlugins)
            .add_plugins((crate::route::RoutePlugin, crate::navigate::NavPlugin))
            .add_systems(FixedUpdate, wander.in_set(crate::navigate::NavSet::Decide));
        let tiles = [(-54, -43), (18, -19), (-8, 60), (29, 71)].map(IVec2::from);
        let all = tiles.map(|tile| {
            app.world_mut()
                .spawn((
                    Beast::grown(Creature::Turtle, 0, tile, 0),
                    Position(middle(tile)),
                    Velocity(Vec2::ZERO),
                    Wandering::new(middle(tile), tile, 0),
                ))
                .id()
        });
        let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
        let mut was = tiles.map(|tile| (middle(tile), None::<Vec2>));
        let (mut moving, mut stuck, mut legs, mut cut) = (0, 0, 0, 0);
        for _ in 0..(90.0 / step) as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut().run_schedule(FixedUpdate);
            for (who, was) in all.iter().zip(&mut was) {
                let world = app.world();
                let at = world.get::<Position>(*who).unwrap().0;
                let going = world.get::<Velocity>(*who).unwrap().0.length();
                let goal = world.get::<Wandering>(*who).unwrap().goal;
                if going > 1.0 {
                    moving += 1;
                    stuck += u32::from(at.distance(was.0) < going * step * 0.25);
                }
                if let (Some(old), None) = (was.1, goal) {
                    legs += 1;
                    cut += u32::from(old.distance(at) > 2.0);
                }
                *was = (at, goal);
            }
        }
        assert!(legs > 20, "they hardly went anywhere: {legs} legs");
        assert!(stuck * 50 < moving, "{stuck} of {moving} on the spot");
        assert!(cut * 10 < legs, "{cut} of {legs} legs cut short");
    }
}
