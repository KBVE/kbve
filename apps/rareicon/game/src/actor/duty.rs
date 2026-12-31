//! Standing orders for bodies on the player's side, as opposed to
//! `minion::Order`, which lasts one frame.

use bevy::prelude::*;
use rareicon_world::stance::{Alert, Call, PRESSES, Stance};
use rareicon_world::steer::Stall;
use rareicon_world::structures::{Storey, storey_at};

use crate::GameSet;
use crate::actor::player::{Gait, Player, Velocity};
use crate::actor::solid::Solids;
use crate::world::chunk::TILE_SIZE;

/// How far past its stop distance a body falls before setting off again;
/// without the gap an arriving follower stops and starts every frame.
const SETS_OFF: f32 = rareicon_world::line::LEAVES_STATION;

/// How near a held spot counts as being on it.
const SETTLED: f32 = rareicon_world::line::HOLDS_STATION;

/// How far behind its place a follower falls before running on its own.
/// While the leader runs, followers run regardless: at matched top speed a
/// follower parks on this threshold and flickers between gaits, worst on
/// diagonals.
const BREAKS_INTO_A_RUN: f32 = TILE_SIZE as f32 * 3.0;

/// Hysteresis for [`BREAKS_INTO_A_RUN`]; between the two the gait is kept.
const BACK_TO_A_WALK: f32 = TILE_SIZE as f32 * 1.5;

/// Speed multiplier while closing a gap: at matched speeds a follower never
/// regains its place. Only while behind, or it overshoots.
const CATCHES_UP: f32 = 1.15;

/// `winded` overrides every reason to run.
fn keeping_up(was: Gait, behind: f32, hurrying: bool, winded: bool) -> Gait {
    let breaks_into_a_run = match was {
        Gait::Run => BACK_TO_A_WALK,
        _ => BREAKS_INTO_A_RUN,
    };
    match !winded && (hurrying || behind > breaks_into_a_run) {
        true => Gait::Run,
        false => Gait::Walk,
    }
}

fn closing(pace: f32, behind: f32) -> f32 {
    match behind > BACK_TO_A_WALK {
        true => pace * CATCHES_UP,
        false => pace,
    }
}

/// Nominal leader-to-follower distance, in world units.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by tests, not read by the game")
)]
const HEEL: f32 = 26.0;

use rareicon_world::line::slot_of;
pub(crate) use rareicon_world::line::{FORMATION, station};

/// `Marching`, `Job`, `Guards` and `Alert` are required because every system here
/// queries them together; a body missing one is silently matched by none.
#[derive(Component, Clone, Copy, Default, PartialEq, Debug)]
#[require(Marching, Job, Guards, Alert)]
pub enum Duty {
    #[default]
    Follow,
    Hold(Vec2),
}

impl Duty {
    /// `None` for a follower with no player, which can happen for a frame while
    /// things spawn or stream.
    pub fn place(self, leader: Option<Vec2>) -> Option<Vec2> {
        match self {
            Duty::Follow => leader,
            Duty::Hold(spot) => Some(spot),
        }
    }

    /// Must stay below the gaps in [`FORMATION`], or followers bunch into one circle.
    pub fn near_enough(self) -> f32 {
        match self {
            Duty::Follow | Duty::Hold(_) => SETTLED,
        }
    }
}

/// Hysteresis state: sets off past [`SETS_OFF`], stops on arrival, and keeps the way it went round
/// whatever was in the way.
#[derive(Component, Default)]
pub struct Marching {
    going: bool,
    /// The deflection that got past the obstacle last frame. Held because choosing afresh every
    /// frame is what makes a companion at a cliff edge pick one way round, step, pick the other,
    /// and stand there flipping between the two.
    veer: f32,
    /// How far off the goal it was last frame, which is what says a way round paid.
    far: f32,
    /// A walker that gets nowhere has to stand rather than keep trying: against a cliff the try
    /// costs it a heading every frame, and a heading that changes every frame is a body spinning
    /// on the spot.
    stall: Stall,
}

#[cfg(test)]
impl Marching {
    pub fn new(going: bool) -> Self {
        Self {
            going,
            veer: 0.0,
            far: f32::MAX,
            stall: Stall::default(),
        }
    }
}

/// Sets [`Velocity`] rather than moving, so companions share the player's
/// `apply_velocity` and collision.
pub(crate) fn march(
    time: Res<Time>,
    speeds: Res<crate::actor::player::Speeds>,
    // See `route::Trails`, which is what makes asking every frame cheap.
    mut trails: ResMut<crate::world::route::Trails>,
    // Worked out a chunk at a time off the frame; see `world::levels`.
    levels: Res<crate::world::levels::Levels>,
    party: Res<crate::actor::party::Party>,
    clock: Res<crate::world::clock::Clock>,
    leader: Query<(Entity, &Transform, &Gait, Option<&Storey>), With<Player>>,
    solids: Res<Solids>,
    mut bodies: Query<
        (
            Entity,
            &Duty,
            &Transform,
            &mut Velocity,
            &mut Gait,
            &mut Marching,
            // No pool means no energy limit.
            Option<&crate::actor::vitals::Energy>,
            Option<&Storey>,
        ),
        (
            Without<Player>,
            // `downed::lie_still` zeroes its velocity; this stops it being set again.
            Without<crate::actor::downed::Downed>,
            Without<crate::actor::vitals::Dead>,
        ),
    >,
) {
    let driven = leader.single().ok();
    let hurrying = driven.is_some_and(|(_, _, gait, _)| matches!(gait, Gait::Run));
    let keys = driven.map(|(who, ..)| who);
    let leader = driven.map(|(_, at, _, _)| at.translation.truncate());
    let leads_on = driven.map(|(_, at, _, on)| {
        on.copied()
            .unwrap_or_else(|| storey_at(at.translation.truncate()))
    });

    for (who, duty, at, mut velocity, mut gait, mut marching, energy, on) in &mut bodies {
        let here = at.translation.truncate();
        let on = on.copied().unwrap_or_else(|| storey_at(here));
        // Non-members walk at the back.
        let slot = slot_of(
            party.members().iter().map(|member| member.who),
            keys.as_ref(),
            &who,
        )
        .unwrap_or(FORMATION.len());
        let following = leader.map(|leader| station(leader, slot));
        // By the car when the leader has gone up the tower or come down it,
        // and by the stair when they have gone up a house's.
        let Some(goal) = duty
            .place(following)
            // Not onto standing ground when the leader is aboard: the place
            // is on the ship, over whatever ground it is.
            .map(|goal| match leads_on == Some(Storey::ABOARD) {
                true => goal,
                false => crate::actor::solid::nearest_standing(goal),
            })
            .map(|goal| {
                rareicon_world::structures::way_to_on(
                    here,
                    on,
                    goal,
                    leader.unwrap_or(goal),
                    leads_on.unwrap_or(on),
                    clock.0,
                )
            })
        else {
            velocity.0 = Vec2::ZERO;
            marching.going = false;
            continue;
        };

        let stop = duty.near_enough();
        let far = here.distance(goal);
        marching.going = match marching.going {
            true => far > stop,
            false => far > stop + SETS_OFF,
        };
        if !marching.going {
            velocity.0 = Vec2::ZERO;
            marching.stall.rest();
            continue;
        }

        // Progress is the only thing that says a heading was any good. Without it the straight
        // line looks clear again the moment a step sideways is taken, and the walker alternates
        // between the two ways round a corner for as long as it is asked to stand there.
        let closer = far + STILL_CLOSING < marching.far;
        marching.far = far;
        if marching.stall.given_up(goal, clock.0) {
            velocity.0 = Vec2::ZERO;
            continue;
        }
        if marching.stall.stuck(here, time.delta_secs()) {
            marching.stall.give_up(goal, clock.0);
            velocity.0 = Vec2::ZERO;
            continue;
        }

        let behind = far - stop;
        *gait = keeping_up(
            *gait,
            behind,
            hurrying,
            !crate::actor::vitals::has_wind(*gait, energy),
        );
        let pace = closing(speeds.of(*gait), behind);

        // `steer_velocity` only looks a stride ahead, which cannot get round a
        // lake, so past [`ROUTES_FROM`] the heading comes from a flow field.
        // And nearer than that where a wall is in the way: a house's door is
        // seldom on the straight line, and a wall slides nobody round to it.
        let indoors = rareicon_world::structures::walks_straight(here, on);
        let goal = match !indoors && on == Storey::GROUND {
            true => rareicon_world::streets::waypoint(here, goal).unwrap_or(goal),
            false => goal,
        };
        let walled = || rareicon_world::route::blocked(here, goal, &*levels);
        let heading = match !indoors && (far > ROUTES_FROM || walled()) {
            true => trails
                .to(
                    crate::world::chunk::world_to_tile(goal),
                    crate::world::route::budget(here, goal, &*levels),
                    &levels,
                )
                .and_then(|field| field.step(here)),
            false => None,
        }
        // Straight line when the field has no answer: out of budget or on the goal.
        .unwrap_or_else(|| (goal - here).normalize_or_zero());

        // Still needed with a field: the field knows terrain, not boulders.
        // Aboard there is neither under it.
        velocity.0 = match on == Storey::ABOARD {
            true => heading * pace,
            false => steer_velocity(here, heading * pace, &solids, &mut marching.veer, closer),
        };
    }
}

/// World units of ground a walker has to make up on its goal for the frame to count as progress.
/// Small: it is there to ignore the jitter of a body being settled against something, not to
/// demand a stride.
const STILL_CLOSING: f32 = 0.05;

/// Past this distance the heading comes from a flow field. Not lower: a
/// field has only eight headings, and the last stretch wants the straight line.
const ROUTES_FROM: f32 = TILE_SIZE as f32 * 4.0;

fn steer_velocity(here: Vec2, want: Vec2, solids: &Solids, veer: &mut f32, closer: bool) -> Vec2 {
    let feet = TILE_SIZE as f32 / 4.0;
    // Rock as well as boulders: a companion that only avoids what is in the solids index runs on
    // the spot against a cliff, because the walk is refused and the gait never hears of it.
    rareicon_world::steer::around(here, want, veer, closer, |ahead| {
        solids.taken(ahead, feet) || crate::actor::solid::off_rock(ahead).is_some()
    })
}

/// World units. Deliberately short: a companion strikes what comes within
/// arm's reach rather than chasing, so it needs no leash or recall.
const GUARDS_TO: f32 = rareicon_world::sheet::GUARD_REACH;

const BETWEEN_BLOWS: f32 = rareicon_world::sheet::GUARD_EVERY;

/// Not on the driven character, which swings via `combat::swing`; both
/// would hit twice per press.
#[derive(Component)]
pub struct Guards {
    blow: Timer,
}

impl Default for Guards {
    fn default() -> Self {
        Guards {
            blow: ready(BETWEEN_BLOWS),
        }
    }
}

/// Starts finished so a companion swings on arrival.
fn ready(seconds: f32) -> Timer {
    let mut timer = Timer::from_seconds(seconds, TimerMode::Once);
    timer.tick(std::time::Duration::from_secs_f32(seconds));
    timer
}

/// World units, measured from the station rather than the body: from the body
/// it would be a leash a companion could extend one stone at a time.
const NOTICES: f32 = 64.0;

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by this module's tests")
)]
const AT_THE_FACE: f32 = crate::scenery::harvest::STONE_REACH;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Task {
    Quarry,
    Fight,
    Rescue,
    Aid,
    Cleanse,
    Fell,
}

impl Task {
    pub fn tool(self) -> Option<crate::actor::attire::Slot> {
        match self {
            Task::Quarry => Some(crate::actor::attire::Slot::Pick),
            Task::Fight => Some(crate::actor::attire::Slot::Sword),
            Task::Rescue => None,
            Task::Aid => None,
            Task::Cleanse => None,
            Task::Fell => Some(crate::actor::attire::Slot::Axe),
        }
    }

    /// A pickaxe and a hoe share a slot, so quarrying names its head. Fighting
    /// names none so that any sword counts.
    pub fn head(self) -> Option<u16> {
        match self {
            Task::Quarry => Some(crate::actor::attire::PICKAXE),
            Task::Fell => Some(crate::actor::attire::AXE),
            Task::Fight | Task::Rescue | Task::Aid | Task::Cleanse => None,
        }
    }

    pub fn reach(self) -> f32 {
        match self {
            Task::Quarry => crate::scenery::harvest::STONE_REACH,
            // Must equal what `defend` swings at, or a companion stands just out of reach.
            Task::Fight => GUARDS_TO,
            // Must match `downed::pick_up`'s reach.
            Task::Rescue => crate::actor::downed::REACH,
            Task::Aid => crate::actor::downed::REACH,
            // From the spell's row, so retuning `range` in
            // `docs/spelldb/holy-shield.mdx` moves where the caster stops.
            Task::Cleanse => crate::actor::spell::Spell::HolyShield.reach(),
            // The player's axe range; `chop::land` does not check distance.
            Task::Fell => crate::scenery::chop::SWING_RANGE,
        }
    }

    /// Energy per swing, matching what the player pays. `None` is free; fighting
    /// is `None` because [`defend`] throws that blow, not [`labour`].
    pub fn effort(self) -> Option<u32> {
        match self {
            Task::Fell => Some(crate::scenery::chop::AXE_COST),
            Task::Quarry | Task::Fight | Task::Rescue | Task::Aid | Task::Cleanse => None,
        }
    }

    /// Explicit rather than `self as u8` so the bits stay stable if ever sent.
    fn bit(self) -> u8 {
        match self {
            Task::Quarry => 1 << 0,
            Task::Fight => 1 << 1,
            Task::Rescue => 1 << 2,
            Task::Aid => 1 << 3,
            Task::Cleanse => 1 << 4,
            Task::Fell => 1 << 5,
        }
    }

    pub fn in_hand(self, worn: &crate::actor::attire::Worn) -> bool {
        let Some(slot) = self.tool() else {
            return true;
        };
        worn.get(slot)
            .is_some_and(|tool| self.head().is_none_or(|head| tool.pick == head))
    }

    pub fn swing(
        self,
        facing: crate::actor::memao::Facing,
    ) -> Option<crate::actor::memao::Working> {
        match self {
            Task::Quarry => Some(crate::actor::memao::Working::striking(facing)),
            Task::Fight => Some(crate::actor::memao::Working::slashing(facing)),
            // No clip, and a sword swing over a downed friend reads as finishing them off.
            Task::Rescue => None,
            // The drinking clip plays on the recipient; see `drink::swallow`.
            Task::Aid => None,
            // Its visual is the sigil from `blessing::raise_shield`.
            Task::Cleanse => None,
            Task::Fell => Some(crate::actor::memao::Working::chopping(facing)),
        }
    }
}

/// Scenery is named by cell rather than `Entity`: entities are recycled as
/// chunks stream and mean nothing to a worker thread or a server. Bodies stay
/// entities until the protocol names them; they are only compared, and looked
/// up again before use.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Target {
    Stone(IVec2),
    Tree(IVec2),
    Body(Entity),
}

impl Target {
    pub fn body(self) -> Option<Entity> {
        match self {
            Target::Body(who) => Some(who),
            Target::Stone(_) | Target::Tree(_) => None,
        }
    }

    /// Why [`Chores`] stores no task: the kind of target decides it.
    pub fn chore(self) -> Option<Task> {
        match self {
            Target::Stone(_) => Some(Task::Quarry),
            Target::Tree(_) => Some(Task::Fell),
            Target::Body(_) => None,
        }
    }
}

/// Self-assigned work, distinct from [`Duty`], which is the player's order and
/// outranks it. Fields rather than a state enum because the stages overlap.
#[derive(Component, Default, Debug)]
pub struct Job {
    task: Option<Task>,
    at: Option<Target>,
    /// Whether the swing in the air has yet to land, as in `scenery::mine`.
    struck: bool,
    /// The spot this system chose, so [`stop_working`] can tell its own order
    /// from the player's and never cancels the latter.
    holding: Option<Vec2>,
}

impl Job {
    /// Task and target together; the target is meaningless without its task.
    pub fn on(&self, task: Task) -> Option<Target> {
        self.at.filter(|_| self.task == Some(task))
    }

    pub fn on_body(&self, task: Task) -> Option<Entity> {
        self.on(task).and_then(Target::body)
    }

    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by this module's tests")
    )]
    pub fn busy_with(&self) -> Option<Task> {
        self.task
    }

    /// Keeps the held spot but resets `struck`: a swing in the air was thrown at the last target.
    pub fn take_up(&mut self, task: Task, at: Target) {
        *self = Job {
            task: Some(task),
            at: Some(at),
            struck: false,
            holding: self.holding,
        };
    }
}

/// Measured from the station, like [`NOTICES`].
fn joins_in() -> f32 {
    rareicon_world::stance::party().joins_in
}

/// Radians per rank around a creature. Without it every companion computes the
/// same spot from the same two points and they stack on one tile. Just under
/// a right angle leaves a body's width between ranks at this reach.
const FLANK: f32 = 1.4;

/// Alternates sides and widens by rank, measured off the line's approach.
fn flank(slot: usize) -> f32 {
    let rank = slot.saturating_sub(1);
    let side = match rank % 2 {
        0 => 1.0,
        _ => -1.0,
    };
    (rank / 2 + 1) as f32 * FLANK * side
}

/// World units. Longer than the fight and stone leashes: a downed friend is
/// worth leaving the formation for, but not crossing the map.
const GOES_FOR: f32 = 220.0;

/// Health fraction. Above [`WORTH_A_BOTTLE`] so the cheap rune is tried before
/// a bottle. Some of the heal overflows here; waiting longer risks casting too
/// late.
pub const TENDS_AT: f32 = 0.55;

/// `spell::cast` owns every refusal; this only decides whether to ask. The
/// cheap checks are repeated so a refused cast does not log `Fizzled` every
/// frame.
fn tend_themselves(
    mut casts: MessageWriter<crate::actor::spell::Cast>,
    hurt: Query<
        (
            Entity,
            &crate::actor::vitals::Health,
            &crate::ui::inventory::Bag,
            Option<&crate::actor::vitals::Mana>,
            Option<&crate::actor::spell::Cooling>,
        ),
        (
            Without<Player>,
            Without<crate::actor::vitals::Dead>,
            Without<crate::actor::downed::Downed>,
            Without<crate::actor::spell::Gathering>,
        ),
    >,
) {
    let spell = crate::actor::spell::Spell::Heal;
    for (who, health, bag, mana, cooling) in &hurt {
        if health.fraction() > TENDS_AT {
            continue;
        }
        if !affordable(spell, Some(bag), mana, cooling) {
            continue;
        }
        casts.write(crate::actor::spell::Cast::on(who, spell));
    }
}

/// The cheap half of `spell::cast`'s checks, so companions do not spam
/// `Fizzled`. Range and target stay with `spell::cast`.
fn affordable(
    spell: crate::actor::spell::Spell,
    bag: Option<&crate::ui::inventory::Bag>,
    mana: Option<&crate::actor::vitals::Mana>,
    cooling: Option<&crate::actor::spell::Cooling>,
) -> bool {
    bag.is_some_and(|bag| bag.runes(spell) > 0)
        && !mana.is_some_and(|mana| mana.now() < spell.draws())
        && !cooling.is_some_and(|cooling| !cooling.ready(spell))
}

/// World units. Between `fauna::worm::SURFACE_RANGE` and [`joins_in`]: wider
/// wards against every passing worm, narrower lands the ward after the bite.
const VENOM_IS_COMING: f32 = 72.0;

/// Casts Holy Shield to cure weak venom or pre-empt an incoming bite; one
/// system so the two reasons do not race to spend the same rune. Skips
/// [`Shielded`] bodies and venom stronger than `blessing::WARDED_AGAINST`.
///
/// [`Shielded`]: crate::actor::blessing::Shielded
fn ward_themselves(
    mut casts: MessageWriter<crate::actor::spell::Cast>,
    // Buried worms are ignored, or the party would ward itself at every step.
    venomous: Query<
        (&Transform, &crate::actor::ailment::Venomous),
        (
            Without<crate::actor::party::Ours>,
            Without<crate::actor::vitals::Dead>,
            Without<crate::actor::vitals::Hidden>,
        ),
    >,
    bodies: Query<
        (
            Entity,
            &Transform,
            &crate::ui::inventory::Bag,
            Option<&crate::actor::ailment::Afflicted>,
            Option<&crate::actor::vitals::Mana>,
            Option<&crate::actor::spell::Cooling>,
        ),
        (
            Without<Player>,
            Without<crate::actor::blessing::Shielded>,
            Without<crate::actor::vitals::Dead>,
            Without<crate::actor::downed::Downed>,
            Without<crate::actor::spell::Gathering>,
        ),
    >,
) {
    let spell = crate::actor::spell::Spell::HolyShield;
    let ward = crate::actor::blessing::WARDED_AGAINST;
    for (who, at, bag, poison, mana, cooling) in &bodies {
        let here = at.translation.truncate();
        let poisoned = poison
            .and_then(|on| on.course(crate::actor::ailment::Condition::Venom))
            .is_some_and(|venom| venom.level <= ward);
        let coming = || {
            venomous.iter().any(|(there, venom)| {
                venom.0 <= ward && here.distance(there.translation.truncate()) <= VENOM_IS_COMING
            })
        };
        if !poisoned && !coming() {
            continue;
        }
        if !affordable(spell, Some(bag), mana, cooling) {
            continue;
        }
        casts.write(crate::actor::spell::Cast::on(who, spell));
    }
}

/// Health fraction. A drink restores about twenty of a ~45 pool, so below
/// half little is wasted; much lower and the body is already down.
pub const WORTH_A_BOTTLE: f32 = 0.5;

#[derive(Clone, Copy, Debug)]
pub struct Standing {
    /// Not stored in a [`Job`]: the entity does not survive a chunk streaming out.
    pub thing: Entity,
    pub at: Vec2,
}

/// Every stone and tree, keyed by [`Target`] (a cell) so a chunk that streams
/// back maps the same name to its new entity. Kept by observers so it is never
/// a frame behind and no system walks all scenery each think.
#[derive(Resource, Default, Debug)]
pub struct Chores(bevy::platform::collections::HashMap<Target, Standing>);

impl Chores {
    pub fn get(&self, what: Target) -> Option<Standing> {
        self.0.get(&what).copied()
    }
}

fn stone_stands(
    trigger: On<Add<crate::scenery::stone::Standing>>,
    mut chores: ResMut<Chores>,
    stones: Query<(&Transform, &crate::scenery::stone::Standing)>,
) {
    let Ok((at, stone)) = stones.get(trigger.entity) else {
        return;
    };
    chores.0.insert(
        Target::Stone(stone.tile),
        Standing {
            thing: trigger.entity,
            at: at.translation.truncate(),
        },
    );
}

fn stone_gone(
    trigger: On<Remove<crate::scenery::stone::Standing>>,
    mut chores: ResMut<Chores>,
    stones: Query<&crate::scenery::stone::Standing>,
) {
    let Ok(stone) = stones.get(trigger.entity) else {
        return;
    };
    // A reloaded chunk can spawn the replacement before this removal is
    // observed; only remove the entry if it is still this entity.
    let named = Target::Stone(stone.tile);
    if chores
        .get(named)
        .is_some_and(|it| it.thing == trigger.entity)
    {
        chores.0.remove(&named);
    }
}

/// The local `Transform`, as [`stone_stands`] reads: a chunk hangs its contents off a parent at
/// the origin, so a tree's own transform is already where it stands. The global one is not -- this
/// runs the moment the component is added and propagation is a whole frame away, so every tree was
/// filed at the world origin and a companion standing near it was in range of the lot.
fn tree_stands(
    trigger: On<Add<crate::scenery::tree::Rooted>>,
    mut chores: ResMut<Chores>,
    wood: Query<(&Transform, &crate::scenery::tree::Rooted)>,
) {
    let Ok((at, rooted)) = wood.get(trigger.entity) else {
        return;
    };
    // Never filed as work at all, so nothing downstream has to remember to
    // skip it. An allowlist: what the party does not recognise as its own to
    // take is left standing.
    if !rareicon_world::props::helpers_fell(rareicon_world::props::Felling {
        stage: crate::scenery::tree::stage_of(rooted.drawing),
        planted: rooted.planted,
    }) {
        return;
    }
    chores.0.insert(
        Target::Tree(rooted.cell),
        Standing {
            thing: trigger.entity,
            at: at.translation.truncate(),
        },
    );
}

fn tree_gone(
    trigger: On<Remove<crate::scenery::tree::Rooted>>,
    mut chores: ResMut<Chores>,
    wood: Query<&crate::scenery::tree::Rooted>,
) {
    let Ok(rooted) = wood.get(trigger.entity) else {
        return;
    };
    let named = Target::Tree(rooted.cell);
    if chores
        .get(named)
        .is_some_and(|it| it.thing == trigger.entity)
    {
        chores.0.remove(&named);
    }
}

/// A falling tree stops being work well before its entity despawns.
fn tree_falls(
    trigger: On<Add<crate::scenery::chop::Falling>>,
    mut chores: ResMut<Chores>,
    wood: Query<&crate::scenery::tree::Rooted>,
) {
    let Ok(rooted) = wood.get(trigger.entity) else {
        return;
    };
    chores.0.remove(&Target::Tree(rooted.cell));
}

/// Frames between party thinks. Plans may be this stale, which
/// [`finish_thinking`] already tolerates; [`labour`] still swings every frame.
pub const THINKS_EVERY: u32 = 4;

/// `Local` because a run condition must be read-only against the world.
fn a_think_is_due(mut frames: Local<u32>) -> bool {
    *frames = frames.wrapping_add(1);
    (*frames).is_multiple_of(THINKS_EVERY)
}

/// Tasks a body is tooled for, as bits: `attire::Worn` holds a `Vec` and cannot
/// ride in a plain-data [`Scene`]. [`Task::in_hand`] stays the rule.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Tooled(u8);

impl Tooled {
    fn with(self, task: Task) -> Self {
        Tooled(self.0 | task.bit())
    }

    fn has(self, task: Task) -> bool {
        self.0 & task.bit() != 0
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Chore {
    pub task: Task,
    pub what: Target,
    pub at: Vec2,
}

/// Includes the player.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Folk {
    pub who: Entity,
    pub at: Vec2,
    pub down: bool,
    /// Fraction of the pool, 1.0 is full.
    pub health: f32,
    pub venom: Option<u8>,
    /// Whether the patient can ward itself; if so nobody is sent. See [`cure_offers`].
    pub can_ward: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Foe {
    pub who: Entity,
    pub at: Vec2,
    /// The nearest of the party it is within [`PRESSES`] of: this end's
    /// word for who a fight is with, as a hostile creature here is one that
    /// traded a blow with the party and stays so.
    pub on: Option<Pressed>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pressed {
    pub who: Entity,
    pub at: Vec2,
    pub leads: bool,
}

impl Pressed {
    /// What it is to `hand`, for [`Stance::answers`].
    fn call(on: Option<Pressed>, hand: Entity) -> Call {
        match on {
            None => Call::Passing,
            Some(on) if on.who == hand => Call::OnIt,
            Some(on) if on.leads => Call::Leader(on.at),
            Some(on) => Call::Beside(on.at),
        }
    }
}

/// `post` is `None` when there is no leader to form on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hand {
    pub who: Entity,
    pub at: Vec2,
    pub post: Option<Vec2>,
    /// Formation slot, which picks the side taken in a fight. See [`flank`].
    pub slot: usize,
    /// Holding a spot the player chose; outranks every job.
    pub ordered: bool,
    pub busy: Option<Task>,
    pub on: Option<Target>,
    pub holding: Option<Vec2>,
    pub tooled: Tooled,
    /// Carries a drink and is not waiting out `drink::Sipping`.
    pub bottle: bool,
    /// Rune, mana and cooldown for a Holy Shield.
    pub can_ward: bool,
    /// Whether it goes after a fight at all.
    pub stance: Stance,
    /// Energy left; `None` has no pool and never tires.
    pub breath: Option<u32>,
    /// Long enough since its last fight to take up work; see [`Alert`].
    pub at_peace: bool,
}

/// Plain data gathered from the world so [`decide`] can run on a worker, or
/// eventually a server, with no `World`. Entities are only copied and
/// compared; [`finish_thinking`] resolves them again before acting.
#[derive(Clone, Default, Debug)]
pub struct Scene {
    pub chores: Vec<Chore>,
    pub hands: Vec<Hand>,
    pub folk: Vec<Folk>,
    pub foes: Vec<Foe>,
    /// Walking-distance field per hand, spread from its station. Absent means the
    /// straight line, as in tests.
    pub routes:
        bevy::platform::collections::HashMap<Entity, std::sync::Arc<crate::world::route::Field>>,
}

/// An intent; [`finish_thinking`] checks it still holds before applying.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Plan {
    pub who: Entity,
    pub want: Want,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Want {
    Idle,
    /// No swing: plans arrive every [`THINKS_EVERY`] frames, [`labour`] swings every frame.
    Work {
        task: Task,
        what: Target,
        stand: Vec2,
    },
}

/// A cell as one number that sorts the way the pair does.
fn pack(cell: IVec2) -> u64 {
    ((cell.x as u32 as u64) << 32) | cell.y as u32 as u64
}

impl Want {
    /// Deterministic tiebreak, so two clients given the same world agree.
    fn order_key(self) -> (u8, u8, u8, u64) {
        match self {
            Want::Idle => (0, 0, 0, 0),
            Want::Work { task, what, .. } => {
                let (kind, which) = match what {
                    Target::Stone(cell) => (1, pack(cell)),
                    Target::Tree(cell) => (2, pack(cell)),
                    Target::Body(who) => (3, who.to_bits()),
                };
                (1, task.bit(), kind, which)
            }
        }
    }
}

/// Twenty apart and [`SLIP`] is ten, so distance only decides within a rank:
/// a downed body far away still beats a boulder underfoot. Cleanse sits below
/// Fight because poison wears off and a fight does not.
impl Task {
    fn worth(self) -> f32 {
        match self {
            Task::Rescue => 100.0,
            Task::Aid => 80.0,
            Task::Fight => 60.0,
            Task::Cleanse => 40.0,
            // Equal, so the nearer of stone or tree wins.
            Task::Quarry | Task::Fell => 20.0,
        }
    }
}

/// Most distance can take off a job's worth; below the gap between ranks.
const SLIP: f32 = 10.0;

/// Bonus for keeping the current job, so two bodies do not swap targets every think.
const STICKS: f32 = SLIP;

#[derive(Clone, Copy, Debug)]
struct Offer {
    who: Entity,
    want: Want,
    worth: f32,
    /// Set for jobs only one body should take; fights and chores can be shared.
    holds: Option<(Exclusive, Entity)>,
}

/// Separate so one body can carry a bottle while another cures the same patient.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Exclusive {
    Care,
    Cure,
}

/// Pure function of [`Scene`], so it can run on a worker and in tests with no
/// `App`.
///
/// Scores every body against every job and assigns best first, so the result
/// does not depend on iteration order. Greedy rather than an optimal
/// assignment, which is fine for a party of five. Ties break on entity and
/// target so two clients given the same world agree.
pub fn decide(scene: &Scene) -> Vec<Plan> {
    let mut offers: Vec<Offer> = Vec::new();
    for hand in &scene.hands {
        // A player order outranks every job.
        let (Some(post), false) = (hand.post, hand.ordered) else {
            continue;
        };
        care_offers(hand, post, scene, &mut offers);
        fight_offers(hand, post, scene, &mut offers);
        cure_offers(hand, post, scene, &mut offers);
        chore_offers(
            hand,
            post,
            &scene.chores,
            scene.routes.get(&hand.who).map(|field| &**field),
            &mut offers,
        );
    }

    offers.sort_by(|a, b| {
        b.worth
            .total_cmp(&a.worth)
            .then_with(|| a.who.to_bits().cmp(&b.who.to_bits()))
            .then_with(|| a.want.order_key().cmp(&b.want.order_key()))
    });

    let mut taken: Vec<Entity> = Vec::new();
    let mut spoken_for: Vec<(Exclusive, Entity)> = Vec::new();
    let mut plans: Vec<Plan> = Vec::new();
    for offer in offers {
        if taken.contains(&offer.who) {
            continue;
        }
        if offer.holds.is_some_and(|held| spoken_for.contains(&held)) {
            continue;
        }
        taken.push(offer.who);
        if let Some(held) = offer.holds {
            spoken_for.push(held);
        }
        plans.push(Plan {
            who: offer.who,
            want: offer.want,
        });
    }

    // Explicit `Idle`: without a plan the last one stands, possibly for a stone
    // that is gone.
    for hand in &scene.hands {
        if !taken.contains(&hand.who) {
            plans.push(Plan {
                who: hand.who,
                want: Want::Idle,
            });
        }
    }
    plans
}

/// Measured from the post, not the walker: a spot relative to a moving body
/// slides away and it never arrives.
fn beside(there: Vec2, post: Vec2, reach: f32) -> Vec2 {
    there + (post - there).normalize_or(Vec2::NEG_Y) * reach
}

fn worth(hand: &Hand, task: Task, what: Target, away: f32, leash: f32) -> f32 {
    let settled = hand.busy == Some(task) && hand.on == Some(what);
    task.worth() - (away / leash).min(1.0) * SLIP + if settled { STICKS } else { 0.0 }
}

/// Rescue and Aid share [`Exclusive::Care`]: a casualty already being rescued
/// does not also need a potion.
fn care_offers(hand: &Hand, post: Vec2, scene: &Scene, out: &mut Vec<Offer>) {
    for folk in &scene.folk {
        if folk.who == hand.who {
            continue;
        }
        let away = hand.at.distance(folk.at);
        if away > GOES_FOR {
            continue;
        }
        let task = if folk.down {
            Task::Rescue
        } else if hand.bottle && folk.health <= WORTH_A_BOTTLE {
            Task::Aid
        } else {
            continue;
        };
        let what = Target::Body(folk.who);
        out.push(Offer {
            who: hand.who,
            want: Want::Work {
                task,
                what,
                stand: beside(folk.at, post, task.reach() * 0.5),
            },
            worth: worth(hand, task, what, away, GOES_FOR),
            holds: Some((Exclusive::Care, folk.who)),
        });
    }
}

/// Every foe in range is offered, so an idle body takes a second creature
/// instead of crowding the first.
fn fight_offers(hand: &Hand, post: Vec2, scene: &Scene, out: &mut Vec<Offer>) {
    let task = Task::Fight;
    if !hand.tooled.has(task) {
        return;
    }
    for foe in &scene.foes {
        let away = post.distance(foe.at);
        let already = hand.busy == Some(task) && hand.on == Some(Target::Body(foe.who));
        let call = Pressed::call(foe.on, hand.who);
        // What a defender answers from its place is `defend`'s blow.
        if !hand.stance.answers(hand.at, post, foe.at, call, already)
            || !hand.stance.leaves_the_line(hand.at, foe.at)
        {
            continue;
        }
        let approach = (post - foe.at).normalize_or(Vec2::NEG_Y);
        let side = Vec2::from_angle(flank(hand.slot)).rotate(approach);
        let what = Target::Body(foe.who);
        out.push(Offer {
            who: hand.who,
            want: Want::Work {
                task,
                what,
                stand: foe.at + side * (task.reach() * 0.6),
            },
            worth: worth(hand, task, what, away, joins_in()),
            holds: None,
        });
    }
}

/// Skips patients who can ward themselves: [`ward_themselves`] runs first, and
/// a second ward wastes a rune.
fn cure_offers(hand: &Hand, post: Vec2, scene: &Scene, out: &mut Vec<Offer>) {
    let task = Task::Cleanse;
    if !hand.can_ward {
        return;
    }
    for folk in &scene.folk {
        if folk.who == hand.who || folk.can_ward {
            continue;
        }
        if !folk
            .venom
            .is_some_and(|level| level <= crate::actor::blessing::WARDED_AGAINST)
        {
            continue;
        }
        let away = hand.at.distance(folk.at);
        if away > GOES_FOR {
            continue;
        }
        let what = Target::Body(folk.who);
        out.push(Offer {
            who: hand.who,
            want: Want::Work {
                task,
                what,
                stand: beside(folk.at, post, task.reach() * 0.5),
            },
            worth: worth(hand, task, what, away, GOES_FOR),
            holds: Some((Exclusive::Cure, folk.who)),
        });
    }
}

/// Swings' worth of energy a companion has to have caught before it goes back
/// to a job it dropped for want of one.
const WINDED: u32 = 3;

/// Stone and tree share a rank so the nearer wins. No claim: two pickaxes on
/// one boulder is fine.
fn chore_offers(
    hand: &Hand,
    post: Vec2,
    chores: &[Chore],
    route: Option<&crate::world::route::Field>,
    out: &mut Vec<Offer>,
) {
    for chore in chores {
        if !hand.tooled.has(chore.task) {
            continue;
        }
        // Only the job it already had while it is on its guard, which it goes
        // on walking to and does not swing at; see `labour`.
        let kept = hand.busy == Some(chore.task) && hand.on == Some(chore.what);
        if !hand.at_peace && !kept {
            continue;
        }
        // Kept while a swing is affordable, as `labour` keeps it; taken up again
        // only with breath for a few. Offered the moment one was affordable, a
        // winded companion was sent back to the tree it had just left for want
        // of breath, found itself short again and walked off, over and over.
        if let (Some(cost), Some(breath)) = (chore.task.effort(), hand.breath)
            && breath < if kept { cost } else { cost * WINDED }
        {
            continue;
        }
        // From the station, along the ground (see `route::WADE`); no field means the
        // straight line.
        let Some(away) = route
            .map(|route| route.reach(chore.at).map(|cost| cost as f32))
            .unwrap_or(Some(post.distance(chore.at)))
        else {
            continue;
        };
        if away > NOTICES {
            continue;
        }
        out.push(Offer {
            who: hand.who,
            want: Want::Work {
                task: chore.task,
                what: chore.what,
                stand: beside(chore.at, post, chore.task.reach() * 0.7),
            },
            worth: worth(hand, chore.task, chore.what, away, NOTICES),
            holds: None,
        });
    }
}

/// One think in flight at a time, as with [`world::forge::Pending`]; a tick
/// that finds one still running skips.
///
/// [`world::forge::Pending`]: crate::world::forge::Pending
#[derive(Resource, Default)]
struct Thinking {
    going: Option<bevy_tasker::SpawnedTask<Vec<Plan>>>,
    /// Filled only by [`Thinking::wait`].
    waited: Option<Vec<Plan>>,
}

impl Thinking {
    /// Blocks on the think, for tests; like `world::forge::Pending::drain_now`.
    #[cfg_attr(not(test), expect(dead_code, reason = "the inline path is the tests'"))]
    fn wait(&mut self) {
        self.waited = self.going.take().map(bevy::tasks::block_on);
    }
}

/// One field per hand from its station; the leash budget keeps each small. A hand with none yet
/// walks the straight line this think: its field is spread on a worker and lands on a later one.
fn station_routes(
    fields: &mut crate::world::route::Trails,
    shared: Option<&crate::world::route::Trails>,
    posts: impl Iterator<Item = (Entity, Vec2)>,
    levels: &crate::world::levels::Levels,
) -> bevy::platform::collections::HashMap<Entity, std::sync::Arc<crate::world::route::Field>> {
    // Private to `start_thinking`, so neither `route::land_routes` nor `estate::forget_trails`
    // reaches it.
    if let Some(shared) = shared {
        fields.forget_with(shared);
    }
    fields.land(crate::world::route::LANDS_PER_FRAME);
    posts
        .filter_map(|(who, post)| {
            fields
                .to(
                    crate::world::chunk::world_to_tile(post),
                    // A tile of slack, or rounding turns away a chore right on the leash.
                    NOTICES as u32 + crate::world::route::STEP,
                    levels,
                )
                .map(|field| (who, field.clone()))
        })
        .collect()
}

/// Gathers a [`Scene`] and spawns [`decide`] on a worker. Gathering reads the
/// world so it stays on the game thread; it runs every [`THINKS_EVERY`] frames
/// and trims the scene to what the party could reach.
fn start_thinking(
    mut thinking: ResMut<Thinking>,
    levels: Res<crate::world::levels::Levels>,
    // Stations only move when the leader crosses a tile, and a field is a
    // pure function of its source, so most thinks spread nothing new.
    mut fields: Local<crate::world::route::Trails>,
    shared: Option<Res<crate::world::route::Trails>>,
    mut cut: Local<(Option<IVec2>, Vec<Chore>)>,
    party: Res<crate::actor::party::Party>,
    chores: Res<Chores>,
    experience: Res<crate::scenery::spoils::Experience>,
    leader: Query<(Entity, &Transform), With<Player>>,
    // The player included.
    folk: Query<
        (
            Entity,
            &Transform,
            Option<&crate::actor::vitals::Health>,
            Option<&crate::actor::downed::Downed>,
            Option<&crate::actor::ailment::Afflicted>,
            Option<&crate::ui::inventory::Bag>,
            Option<&crate::actor::vitals::Mana>,
            Option<&crate::actor::spell::Cooling>,
        ),
        (
            With<crate::actor::party::Ours>,
            Without<crate::actor::vitals::Dead>,
        ),
    >,
    villains: Query<
        (Entity, &Transform),
        (
            With<crate::actor::vitals::Hostile>,
            Without<crate::actor::party::Ours>,
            Without<crate::actor::vitals::Dead>,
            // A buried worm is not a fight anybody can see.
            Without<crate::actor::vitals::Hidden>,
        ),
    >,
    hands: Query<
        (
            Entity,
            &Transform,
            &crate::actor::attire::Worn,
            Option<&crate::ui::inventory::Bag>,
            Option<&crate::actor::drink::Sipping>,
            Option<&crate::actor::vitals::Mana>,
            Option<&crate::actor::spell::Cooling>,
            &Duty,
            &Job,
            Option<&Stance>,
            Option<&crate::actor::vitals::Energy>,
            Option<&Alert>,
        ),
        (
            Without<Player>,
            Without<crate::actor::vitals::Dead>,
            Without<crate::actor::downed::Downed>,
            Without<crate::actor::spell::Gathering>,
        ),
    >,
) {
    if thinking.going.is_some() {
        return;
    }
    let keys = leader.single().ok().map(|(who, _)| who);
    let leader = leader
        .single()
        .ok()
        .map(|(_, at)| at.translation.truncate());
    let ward = crate::actor::spell::Spell::HolyShield;

    // Every station, which is what "near the party" is measured from.
    let posts: Vec<Vec2> = leader
        .into_iter()
        .flat_map(|leader| (0..=FORMATION.len()).map(move |slot| station(leader, slot)))
        .collect();

    // Pre-cut to reachable chores so the scene is cheap to build and send;
    // `decide` repeats the cut because the rule belongs there. Cut a tile and
    // a half wide and kept while the leader stays on one tile, as the
    // stations move with it.
    let on = leader.map(crate::world::chunk::world_to_tile);
    if cut.0 != on || chores.is_changed() || experience.is_changed() {
        cut.0 = on;
        cut.1.clear();
        cut.1.extend(
            chores
                .0
                .iter()
                .filter(|(_, standing)| {
                    posts
                        .iter()
                        .any(|post| post.distance(standing.at) <= NOTICES + TILE_SIZE as f32 * 1.5)
                })
                // A companion breaks only what the player could, as online.
                .filter(|(what, _)| match what {
                    Target::Stone(tile) => crate::scenery::spoils::levelled_for(&experience, *tile),
                    _ => true,
                })
                // A town is worked by its own people, as online: judged where the
                // thing stands, which for a tree is its trunk's tile.
                .filter(|(what, standing)| match what {
                    Target::Stone(_) | Target::Tree(_) => rareicon_world::props::helpers_gather(
                        crate::world::chunk::world_to_tile(standing.at),
                    ),
                    Target::Body(_) => true,
                })
                .filter_map(|(what, standing)| {
                    Some(Chore {
                        task: what.chore()?,
                        what: *what,
                        at: standing.at,
                    })
                }),
        );
    }
    let mut scene = Scene {
        chores: cut.1.clone(),
        hands: Vec::new(),
        routes: bevy::platform::collections::HashMap::new(),
        folk: folk
            .iter()
            .map(|(who, at, health, down, poison, bag, mana, cooling)| Folk {
                who,
                at: at.translation.truncate(),
                down: down.is_some(),
                // No pool counts as full health.
                health: health.map_or(1.0, |health| health.fraction()),
                venom: poison
                    .and_then(|on| on.course(crate::actor::ailment::Condition::Venom))
                    .map(|venom| venom.level),
                can_ward: affordable(ward, bag, mana, cooling),
            })
            .collect(),
        foes: villains
            .iter()
            .map(|(who, at)| {
                let at = at.translation.truncate();
                let on = folk
                    .iter()
                    .map(|(them, there, ..)| (them, there.translation.truncate()))
                    .filter(|(_, there)| there.distance(at) <= PRESSES)
                    .min_by(|one, other| one.1.distance(at).total_cmp(&other.1.distance(at)))
                    .map(|(them, there)| Pressed {
                        who: them,
                        at: there,
                        leads: keys == Some(them),
                    });
                Foe { who, at, on }
            })
            .collect(),
    };

    for (who, at, worn, bag, sipping, mana, cooling, duty, working, stance, energy, alert) in &hands
    {
        let slot = slot_of(
            party.members().iter().map(|member| member.who),
            keys.as_ref(),
            &who,
        )
        .unwrap_or(FORMATION.len());
        let mut tooled = Tooled::default();
        for task in [Task::Quarry, Task::Fell, Task::Fight] {
            if task.in_hand(worn) {
                tooled = tooled.with(task);
            }
        }
        scene.hands.push(Hand {
            who,
            at: at.translation.truncate(),
            post: leader.map(|leader| station(leader, slot)),
            slot,
            ordered: match (*duty, working.holding) {
                (Duty::Hold(spot), Some(ours)) => spot != ours,
                (Duty::Hold(_), None) => true,
                (Duty::Follow, _) => false,
            },
            busy: working.task,
            on: working.at,
            holding: working.holding,
            tooled,
            // `drink::Sipping` sits on the giver, not the drinker.
            bottle: bag
                .filter(|_| sipping.is_none())
                .and_then(|bag| bag.carrying_drink())
                .is_some(),
            can_ward: affordable(ward, bag, mana, cooling),
            stance: stance.copied().unwrap_or_default(),
            breath: energy.map(|energy| energy.now()),
            at_peace: alert.is_none_or(Alert::at_peace),
        });
    }

    scene.routes = station_routes(
        &mut fields,
        shared.as_deref(),
        scene
            .hands
            .iter()
            .filter_map(|hand| Some((hand.who, hand.post?))),
        &levels,
    );

    thinking.going = Some(bevy_tasker::spawn(async move { decide(&scene) }));
}

/// Runs every frame so a finished think is applied at once. Every plan is
/// checked against this world first; one naming something gone is dropped
/// and the body returns to the line.
fn finish_thinking(
    mut thinking: ResMut<Thinking>,
    chores: Res<Chores>,
    folk: Query<
        (),
        (
            With<crate::actor::party::Ours>,
            Without<crate::actor::vitals::Dead>,
        ),
    >,
    foes: Query<
        (),
        (
            With<crate::actor::vitals::Hostile>,
            Without<crate::actor::vitals::Dead>,
        ),
    >,
    mut hands: Query<(&mut Duty, &mut Job)>,
    storeys: Query<&Storey>,
    leader: Query<&Storey, With<Player>>,
) {
    let aboard = |on: Option<&Storey>| on == Some(&Storey::ABOARD);
    // Nothing of the ground is worked from the ship, nor by a hand whose
    // leader is aboard and who is on its way after them.
    let leader_aboard = aboard(leader.single().ok());
    let plans = match thinking.waited.take() {
        Some(plans) => plans,
        None => {
            let Some(task) = thinking.going.as_mut() else {
                return;
            };
            let Some(plans) = bevy::tasks::block_on(bevy::tasks::poll_once(task)) else {
                return;
            };
            thinking.going = None;
            plans
        }
    };

    for plan in plans {
        let Ok((mut duty, mut working)) = hands.get_mut(plan.who) else {
            continue;
        };
        let Want::Work { task, what, stand } = plan.want else {
            stop_working(&mut working, &mut duty);
            continue;
        };
        let afloat = leader_aboard || aboard(storeys.get(plan.who).ok());
        if afloat && !matches!(what, Target::Body(_)) {
            stop_working(&mut working, &mut duty);
            continue;
        }
        // Or the target; a server may also have given it to someone else.
        let there = match what {
            Target::Body(them) => folk.contains(them) || foes.contains(them),
            named => chores.get(named).is_some(),
        };
        if !there {
            stop_working(&mut working, &mut duty);
            continue;
        }

        if working.at != Some(what) || working.task != Some(task) {
            working.take_up(task, what);
        }
        if working.holding != Some(stand) {
            working.holding = Some(stand);
            *duty = Duty::Hold(stand);
        }
    }
}

/// Carries out the standing [`Job`] every frame; only thinking is throttled,
/// or swings would stutter at [`THINKS_EVERY`].
fn labour(
    mut commands: Commands,
    chores: Res<Chores>,
    mut casts: MessageWriter<crate::actor::spell::Cast>,
    folk: Query<&Transform, (With<crate::actor::party::Ours>, Without<Player>)>,
    mut quarry_of: crate::scenery::mine::Quarry,
    mut bites: MessageWriter<crate::scenery::chop::Bite>,
    mut stones: Query<(&mut crate::actor::vitals::Health, &Transform)>,
    ringing: Query<&crate::scenery::chop::Shaken>,
    mut hands: Query<
        (
            Entity,
            &Transform,
            &Marching,
            // Only swings are aimed; a ward needs no facing.
            Option<&crate::actor::memao::Facing>,
            Option<&crate::actor::memao::Working>,
            // Pays for [`Task::effort`]; a body with no pool is charged nothing.
            Option<&mut crate::actor::vitals::Energy>,
            &mut Duty,
            &mut Job,
            Option<&Alert>,
        ),
        (
            Without<Player>,
            Without<crate::actor::vitals::Dead>,
            Without<crate::actor::downed::Downed>,
        ),
    >,
) {
    for (who, at, marching, facing, swinging, mut energy, mut duty, mut working, alert) in
        &mut hands
    {
        let (Some(task), Some(what)) = (working.task, working.at) else {
            continue;
        };
        let here = at.translation.truncate();

        // Holy Shield has no gathering time, so cast mid-stride. `struck` makes it
        // cast once rather than `Fizzled` every frame of the cooldown.
        if task == Task::Cleanse {
            let Some(them) = what.body() else {
                continue;
            };
            let Ok(there) = folk.get(them) else {
                stop_working(&mut working, &mut duty);
                continue;
            };
            if here.distance(there.translation.truncate()) > task.reach() {
                continue;
            }
            if std::mem::replace(&mut working.struck, true) {
                continue;
            }
            casts.write(crate::actor::spell::Cast {
                who,
                spell: crate::actor::spell::Spell::HolyShield,
                at: Some(them),
            });
            continue;
        }

        if !matches!(task, Task::Quarry | Task::Fell) {
            continue;
        }
        // The stone may have been broken since the last think.
        let Some(standing) = chores.get(what) else {
            stop_working(&mut working, &mut duty);
            continue;
        };

        // No blows while walking, as in `memao::decide`, nor while on its guard.
        if marching.going
            || here.distance(standing.at) > task.reach()
            || swinging.is_some()
            || alert.is_some_and(|alert| !alert.at_peace())
        {
            continue;
        }

        // Charged up front and refused if short, as `chop::swing` does for the player.
        if let Some(cost) = task.effort()
            && let Some(energy) = energy.as_mut()
        {
            if energy.now() < cost {
                // `vitals::breathe` only recovers a body that has dropped its job.
                stop_working(&mut working, &mut duty);
                continue;
            }
            energy.take(cost);
        }

        // Only a swing already in the air lands, as in `scenery::mine`.
        let thrown = std::mem::replace(&mut working.struck, true);
        let toward = crate::actor::memao::Facing::toward(
            standing.at - here,
            facing.copied().unwrap_or_default(),
        );
        if let Some(clip) = task.swing(toward) {
            commands.entity(who).insert(clip);
        }
        if !thrown {
            continue;
        }

        match task {
            Task::Quarry => {
                let Target::Stone(tile) = what else {
                    continue;
                };
                if crate::scenery::mine::strike(
                    standing.thing,
                    tile,
                    0,
                    here,
                    &mut quarry_of,
                    &mut commands,
                    &mut stones,
                    &ringing,
                ) {
                    stop_working(&mut working, &mut duty);
                }
            }
            // A felling blow adds `Falling`; an observer drops the tree from the index
            // and the job ends next frame.
            Task::Fell => {
                bites.write(crate::scenery::chop::Bite {
                    at: standing.thing,
                    from: Some(here),
                });
            }
            Task::Fight | Task::Rescue | Task::Aid | Task::Cleanse => {}
        }
    }
}

/// Clears the job and gives back only a spot this system chose; a spot the
/// player chose stays.
fn stop_working(working: &mut Job, duty: &mut Duty) {
    working.at = None;
    // Clearing the task matters: jobs give way by checking it, so a stale task
    // blocked every lower-ranked job for good.
    working.task = None;
    working.struck = false;
    let Some(ours) = working.holding.take() else {
        return;
    };
    if *duty == Duty::Hold(ours) {
        *duty = Duty::Follow;
    }
}

/// Counts a body's quiet since its last fight; [`defend`] counts a blow.
fn keep_watch(time: Res<Time>, mut bodies: Query<(&mut Alert, &Job)>) {
    for (mut alert, working) in &mut bodies {
        alert.calm(time.delta_secs());
        if working.task == Some(Task::Fight) {
            alert.fought();
        }
    }
}

/// Never moves anybody; only [`march`] does.
fn defend(
    time: Res<Time>,
    mut blows: MessageWriter<crate::actor::vitals::Hurt>,
    mut swings: MessageWriter<crate::actor::combat::Swung>,
    mut guards: Query<
        (
            Entity,
            &Transform,
            Option<&crate::actor::stats::Stats>,
            Option<&crate::actor::combat::Armed>,
            &mut Guards,
            Option<&mut crate::actor::vitals::Energy>,
            Has<crate::actor::vitals::Mirrored>,
            Option<&mut Alert>,
        ),
        (
            Without<Player>,
            Without<crate::actor::vitals::Dead>,
            Without<crate::actor::downed::Downed>,
        ),
    >,
    villains: Query<
        (Entity, &Transform),
        (
            // Tagged by `vitals::take_offence`.
            With<crate::actor::vitals::Hostile>,
            Without<crate::actor::party::Ours>,
            Without<crate::actor::vitals::Dead>,
            Without<crate::actor::vitals::Hidden>,
            Without<crate::actor::party::PartyMember>,
        ),
    >,
) {
    for (who, at, stats, armed, mut guard, energy, mirrored, alert) in &mut guards {
        if !guard.blow.tick(time.delta()).is_finished() {
            continue;
        }
        let here = at.translation.truncate();
        let Some((villain, there)) = villains
            .iter()
            .map(|(entity, at)| (entity, at.translation.truncate()))
            .filter(|(_, at)| here.distance(*at) <= GUARDS_TO)
            .min_by(|a, b| here.distance(a.1).total_cmp(&here.distance(b.1)))
        else {
            continue;
        };
        // Paid for as the player's swing is, and not thrown on less; online
        // the paying is the server's.
        if let Some(mut energy) = energy {
            if energy.now() < crate::actor::combat::SWING_COST {
                continue;
            }
            if !mirrored {
                energy.take(crate::actor::combat::SWING_COST);
            }
        }
        guard.blow.reset();
        if let Some(mut alert) = alert {
            alert.fought();
        }
        blows.write(crate::actor::vitals::Hurt {
            target: villain,
            // Whatever it hit turns on the companion.
            from: Some(who),
            amount: crate::actor::combat::swing_worth(stats, armed.is_some()),
            guarded: true,
            soaked: true,
        });
        // Drives the rig via `memao::answer_a_swing`, as the player's key does.
        swings.write(crate::actor::combat::Swung {
            who,
            toward: (there - here).normalize_or_zero(),
        });
    }
}

pub struct DutyPlugin;

/// A party walked and set to work on this end, which is only ever a party
/// alone: with a server there, every body but the player's is the server's,
/// and the one left behind on a take-over was routed here every frame only to
/// be put back where the server had it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
struct Dutiful;

impl Plugin for DutyPlugin {
    fn build(&self, app: &mut App) {
        // In `Input`: it steers like the player's keys, and `apply_velocity` moves in `Movement`.
        app.init_resource::<Chores>()
            .init_resource::<crate::scenery::spoils::Experience>()
            .init_resource::<crate::world::route::Trails>()
            .init_resource::<crate::world::levels::Levels>()
            .add_observer(stone_stands)
            .add_observer(stone_gone)
            .add_observer(tree_stands)
            .add_observer(tree_gone)
            .add_observer(tree_falls)
            .configure_sets(
                Update,
                Dutiful.run_if(not(resource_exists::<crate::net::Online>)),
            )
            .add_systems(Update, march.in_set(GameSet::Input).in_set(Dutiful))
            // Resolved with the rest of the fighting.
            .add_systems(Update, defend.in_set(GameSet::Simulate).in_set(Dutiful))
            // After `march`: a body on its way is not idle enough to take work.
            .init_resource::<Thinking>()
            .add_systems(
                Update,
                start_thinking
                    .run_if(a_think_is_due)
                    .after(march)
                    .in_set(GameSet::Input)
                    .in_set(Dutiful),
            )
            .add_systems(
                Update,
                finish_thinking
                    .after(start_thinking)
                    .in_set(GameSet::Input)
                    .in_set(Dutiful),
            )
            .add_systems(
                Update,
                keep_watch
                    .before(start_thinking)
                    .in_set(GameSet::Input)
                    .in_set(Dutiful),
            )
            .add_systems(
                Update,
                labour
                    .after(finish_thinking)
                    .in_set(GameSet::Input)
                    .in_set(Dutiful),
            )
            // Must run before `start_thinking`, which assumes a body able to ward itself
            // already has; otherwise a second ward is sent and a rune wasted.
            .add_systems(
                Update,
                (tend_themselves, ward_themselves)
                    .before(start_thinking)
                    .in_set(GameSet::Input)
                    .in_set(Dutiful),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::solid::Blocking;

    use bevy::ecs::system::RunSystemOnce;

    /// [`start_thinking`] keeps fields between thinks; a kept one must answer
    /// exactly as one spread fresh.
    #[test]
    fn a_kept_field_is_the_field_spread_fresh() {
        use crate::world::levels::Levels;
        use crate::world::route::{Field, STEP, Trails};
        let budget = NOTICES as u32 + STEP;
        let from = IVec2::new(3, -2);
        let mut kept = Trails::default();
        // Asked for, then waited for: the spread is worked out on a worker now, and the frame
        // that asks gets the straight line until it lands.
        // Waited on the clock rather than on a count of turns around the loop.
        // A spin of ten thousand is however long ten thousand of them take,
        // which on a CI runner sharing its cores can be less than the spread
        // needs: it passes on a developer's machine every time and failed the
        // runner on 6d46fab with "the route never landed".
        let landed = |kept: &mut Trails| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while std::time::Instant::now() < deadline {
                if let Some(field) = kept.to(from, budget, &Levels::default()) {
                    return field.clone();
                }
                kept.land(4);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            panic!("the route never landed in a minute");
        };
        let again = landed(&mut kept);
        kept.to(IVec2::new(40, 40), budget, &Levels::default());
        assert_eq!(
            again.reach(from.as_vec2() * TILE_SIZE as f32),
            landed(&mut kept).reach(from.as_vec2() * TILE_SIZE as f32),
            "the kept field was worked out again"
        );
        let fresh = Field::spread(from, budget, &Levels::default());
        let tile = TILE_SIZE as f32;
        for x in -8..=8 {
            for y in -8..=8 {
                let at = (from + IVec2::new(x, y)).as_vec2() * tile + tile / 2.0;
                assert_eq!(again.reach(at), fresh.reach(at), "at {at}");
                assert_eq!(again.step(at), fresh.step(at), "at {at}");
            }
        }
    }

    /// [`start_thinking`]'s fields are its own, so it lands them and follows the shared forgetting.
    #[test]
    fn a_station_route_lands_on_a_later_think() {
        let mut fields = crate::world::route::Trails::default();
        let levels = crate::world::levels::Levels::default();
        let who = Entity::PLACEHOLDER;
        let post = station(Vec2::ZERO, 1);
        let mut shared = crate::world::route::Trails::default();
        let mut think = |shared: &crate::world::route::Trails| {
            station_routes(
                &mut fields,
                Some(shared),
                std::iter::once((who, post)),
                &levels,
            )
        };
        assert!(
            think(&shared).is_empty(),
            "a field was ready before it was spread"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !think(&shared).contains_key(&who) {
            assert!(
                std::time::Instant::now() < deadline,
                "the station's route never landed in a minute"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        shared.forget();
        assert!(
            think(&shared).is_empty(),
            "a station route outlived a rebuild"
        );
    }

    #[test]
    fn a_companion_leaves_the_line_for_a_stone_and_no_further() {
        // The leash is measured from the station, not the feet.
        assert!(
            AT_THE_FACE < NOTICES,
            "a companion only works at what it is already standing on"
        );
        assert!(
            NOTICES < HEEL * 4.0,
            "a companion wanders {NOTICES} from its place in the line"
        );
        assert_eq!(
            AT_THE_FACE,
            crate::scenery::harvest::STONE_REACH,
            "a companion reaches further than the player does"
        );
    }

    fn line() -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<crate::actor::party::Party>()
            // Observers must exist before anything is spawned.
            .init_resource::<Chores>()
            .init_resource::<crate::scenery::spoils::Experience>()
            .init_resource::<crate::world::route::Trails>()
            .init_resource::<crate::world::levels::Levels>()
            .add_observer(stone_stands)
            .add_observer(stone_gone)
            .add_observer(tree_stands)
            .add_observer(tree_gone)
            .add_observer(tree_falls)
            .init_resource::<crate::scenery::mine::Mined>()
            .init_resource::<crate::world::clock::Clock>()
            .init_resource::<crate::scenery::mine::Cracks>()
            .init_resource::<crate::scenery::mine::Working>()
            .add_message::<crate::scenery::mine::Broke>()
            .add_message::<crate::scenery::chop::Bite>()
            .add_message::<crate::actor::spell::Cast>()
            .init_resource::<Thinking>();
        let player = app
            .world_mut()
            .spawn((Player, Transform::from_xyz(0.0, 0.0, 0.0)))
            .id();
        let mate = app
            .world_mut()
            .spawn((
                crate::actor::attire::Worn::nth(1),
                // The stance that goes after a fight, which most of these test.
                Stance::Aggressive,
                Duty::default(),
                Job::default(),
                Transform::from_xyz(0.0, -HEEL, 0.0),
            ))
            .id();
        for (who, name) in [(player, "You"), (mate, "Mate")] {
            app.world_mut()
                .run_system_once(
                    move |mut commands: Commands, mut party: ResMut<crate::actor::party::Party>| {
                        party.enlist(&mut commands, who, name);
                    },
                )
                .expect("the party takes them on");
        }
        (app, mate)
    }

    /// Waits on the worker so tests check the decision, not the scheduling.
    fn thinks(app: &mut App) {
        app.world_mut()
            .run_system_once(start_thinking)
            .expect("the party gathers");
        app.world_mut().resource_mut::<Thinking>().wait();
        app.world_mut()
            .run_system_once(finish_thinking)
            .expect("and acts on what it decided");
    }

    fn villain(app: &mut App, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                crate::actor::vitals::Health::new(9),
                crate::actor::vitals::Hostile,
                Transform::from_xyz(at.x, at.y, 0.0),
            ))
            .id()
    }

    fn held(app: &App, who: Entity) -> Option<Vec2> {
        match app.world().get::<Duty>(who) {
            Some(Duty::Hold(spot)) => Some(*spot),
            _ => None,
        }
    }

    /// A defender leaves a fight passing it to `defend`, from its place in
    /// the line, and leaves the line only for one that is on the party.
    #[test]
    fn a_defender_leaves_the_line_only_for_what_is_on_the_party() {
        let (mut app, mate) = line();
        app.world_mut().entity_mut(mate).insert(Stance::Defensive);
        let passing = villain(&mut app, Vec2::new(0.0, -HEEL - PRESSES - 10.0));
        thinks(&mut app);
        assert_eq!(app.world().get::<Job>(mate).unwrap().at, None);

        let on_it = Vec2::new(0.0, -HEEL - rareicon_world::sheet::GUARD_REACH - 4.0);
        app.world_mut()
            .get_mut::<Transform>(passing)
            .unwrap()
            .translation = on_it.extend(0.0);
        thinks(&mut app);
        assert_eq!(
            app.world().get::<Job>(mate).unwrap().at,
            Some(Target::Body(passing)),
            "it stood under a foe biting it from past arm's reach"
        );
    }

    #[test]
    fn a_companion_closes_with_what_is_fighting_the_party() {
        let (mut app, mate) = line();
        let worm = villain(&mut app, Vec2::new(0.0, -64.0));
        thinks(&mut app);

        assert_eq!(
            app.world().get::<Job>(mate).unwrap().at,
            Some(Target::Body(worm)),
            "the companion did not take the fight up"
        );
        let spot = held(&app, mate).expect("it should have been sent somewhere");
        assert!(
            spot.distance(Vec2::new(0.0, -64.0)) <= Task::Fight.reach(),
            "it was sent to {spot}, which is not within swinging distance"
        );
    }

    fn fallen(app: &mut App, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                crate::actor::party::Ours,
                crate::actor::party::PartyMember,
                crate::actor::vitals::Health::new(9),
                crate::actor::downed::Downed::at(rareicon_world::WorldTime::default()),
                Transform::from_xyz(at.x, at.y, 0.0),
            ))
            .id()
    }

    #[test]
    fn a_companion_goes_to_a_fallen_friend() {
        let (mut app, mate) = line();
        let at = Vec2::new(0.0, -70.0);
        let down = fallen(&mut app, at);
        thinks(&mut app);

        assert_eq!(
            app.world().get::<Job>(mate).unwrap().at,
            Some(Target::Body(down)),
            "nobody went to pick them up"
        );
        let spot = held(&app, mate).expect("it was not sent anywhere");
        assert!(
            spot.distance(at) <= crate::actor::downed::REACH,
            "it was sent to {spot}, which is not close enough to lift from"
        );
    }

    fn hurt(app: &mut App, at: Vec2, left: f32) -> Entity {
        let most = 100;
        let mut health = crate::actor::vitals::Health::new(most);
        health.take(most - (most as f32 * left) as u32);
        app.world_mut()
            .spawn((
                crate::actor::party::Ours,
                crate::actor::party::PartyMember,
                health,
                Transform::from_xyz(at.x, at.y, 0.0),
            ))
            .id()
    }

    fn stocked(app: &mut App, who: Entity) {
        let mut bag = crate::ui::inventory::Bag::default();
        assert!(bag.take_in(crate::ui::inventory::Stack::Drink {
            what: crate::actor::drink::Drink::EctoCooler,
            count: 1,
        }));
        app.world_mut().entity_mut(who).insert(bag);
    }

    #[test]
    fn a_companion_carries_a_bottle_to_a_hurt_friend() {
        let (mut app, mate) = line();
        stocked(&mut app, mate);
        let at = Vec2::new(0.0, -70.0);
        let friend = hurt(&mut app, at, 0.2);
        thinks(&mut app);

        assert_eq!(
            app.world().get::<Job>(mate).unwrap().on_body(Task::Aid),
            Some(friend),
            "nobody took the bottle over"
        );
        let spot = held(&app, mate).expect("it was not sent anywhere");
        assert!(
            spot.distance(at) <= Task::Aid.reach(),
            "it was sent to {spot}, which is not near enough to hand anything over"
        );
    }

    fn asked(app: &App) -> Vec<crate::actor::spell::Cast> {
        let messages = app
            .world()
            .resource::<Messages<crate::actor::spell::Cast>>();
        messages.get_cursor().read(messages).copied().collect()
    }

    fn wounded(app: &mut App, who: Entity, left: f32) {
        let most = 100;
        let mut health = crate::actor::vitals::Health::new(most);
        health.take(most - (most as f32 * left) as u32);
        app.world_mut().entity_mut(who).insert((
            health,
            crate::actor::vitals::Mana::new(100 * crate::actor::stats::SCALE),
        ));
    }

    fn stocked_with_runes(app: &mut App, who: Entity) {
        let mut bag = crate::ui::inventory::Bag::default();
        assert!(bag.take_in(crate::ui::inventory::Stack::Rune {
            spell: crate::actor::spell::Spell::Heal,
            count: 2,
        }));
        app.world_mut().entity_mut(who).insert(bag);
    }

    #[test]
    fn a_hurt_companion_mends_itself() {
        let (mut app, mate) = line();
        stocked_with_runes(&mut app, mate);
        wounded(&mut app, mate, 0.3);
        app.add_systems(Update, tend_themselves);
        app.update();

        let asked = asked(&app);
        assert_eq!(asked.len(), 1, "nobody mended themselves");
        assert_eq!(asked[0].who, mate);
        assert_eq!(asked[0].spell, crate::actor::spell::Spell::Heal);
    }

    #[test]
    fn a_companion_does_not_mend_a_scratch() {
        let (mut app, mate) = line();
        stocked_with_runes(&mut app, mate);
        wounded(&mut app, mate, TENDS_AT + 0.1);
        app.add_systems(Update, tend_themselves);
        app.update();

        assert!(asked(&app).is_empty(), "a rune was spent on a scratch");
    }

    #[test]
    fn a_companion_with_no_rune_asks_for_nothing() {
        // Not even asked, since a refused cast logs a `Fizzled`.
        let (mut app, mate) = line();
        app.world_mut()
            .entity_mut(mate)
            .insert(crate::ui::inventory::Bag::default());
        wounded(&mut app, mate, 0.1);
        app.add_systems(Update, tend_themselves);
        app.update();

        assert!(asked(&app).is_empty(), "somebody cast a rune they lack");
    }

    fn caster(app: &mut App, who: Entity, spell: crate::actor::spell::Spell) {
        let mut bag = crate::ui::inventory::Bag::default();
        assert!(bag.take_in(crate::ui::inventory::Stack::Rune { spell, count: 2 }));
        app.world_mut().entity_mut(who).insert((
            bag,
            crate::actor::vitals::Mana::new(100 * crate::actor::stats::SCALE),
        ));
    }

    /// Via the message, so the test follows `ailment`'s rules if they change.
    fn envenomed(app: &mut App, who: Entity, level: u8) {
        app.add_message::<crate::actor::ailment::Envenom>();
        app.world_mut()
            .write_message(crate::actor::ailment::Envenom { target: who, level });
        app.world_mut()
            .run_system_once(crate::actor::ailment::envenom)
            .expect("the dose lands");
    }

    fn ailing(app: &mut App, at: Vec2, level: u8) -> Entity {
        let them = app
            .world_mut()
            .spawn((
                crate::actor::party::Ours,
                crate::actor::party::PartyMember,
                crate::actor::vitals::Health::new(100),
                Transform::from_xyz(at.x, at.y, 0.0),
            ))
            .id();
        envenomed(app, them, level);
        them
    }

    #[test]
    fn a_poisoned_companion_burns_the_venom_off_itself() {
        let (mut app, mate) = line();
        caster(&mut app, mate, crate::actor::spell::Spell::HolyShield);
        envenomed(&mut app, mate, crate::actor::blessing::WARDED_AGAINST);
        app.add_systems(Update, ward_themselves);
        app.update();

        let asked = asked(&app);
        assert_eq!(asked.len(), 1, "it sat there being poisoned");
        assert_eq!(asked[0].who, mate);
        assert_eq!(asked[0].spell, crate::actor::spell::Spell::HolyShield);
        assert_eq!(asked[0].at, None, "it warded somebody else instead");
    }

    #[test]
    fn a_venom_the_ward_cannot_swallow_is_not_worth_a_rune() {
        let (mut app, mate) = line();
        caster(&mut app, mate, crate::actor::spell::Spell::HolyShield);
        envenomed(&mut app, mate, crate::actor::blessing::WARDED_AGAINST + 1);
        app.add_systems(Update, ward_themselves);
        app.update();

        assert!(
            asked(&app).is_empty(),
            "a rune went on a venom the ward cannot touch"
        );
    }

    fn lurker(app: &mut App, at: Vec2, level: u8) -> Entity {
        app.world_mut()
            .spawn((
                crate::actor::ailment::Venomous(level),
                Transform::from_xyz(at.x, at.y, 0.0),
            ))
            .id()
    }

    #[test]
    fn a_companion_wards_itself_before_the_bite() {
        let (mut app, mate) = line();
        caster(&mut app, mate, crate::actor::spell::Spell::HolyShield);
        lurker(
            &mut app,
            Vec2::new(0.0, -40.0),
            crate::actor::blessing::WARDED_AGAINST,
        );
        app.add_systems(Update, ward_themselves);
        app.update();

        let asked = asked(&app);
        assert_eq!(asked.len(), 1, "it waited to be bitten");
        assert_eq!(asked[0].who, mate);
        assert_eq!(asked[0].spell, crate::actor::spell::Spell::HolyShield);
    }

    #[test]
    fn a_worm_across_the_field_is_not_worth_a_rune() {
        let (mut app, mate) = line();
        caster(&mut app, mate, crate::actor::spell::Spell::HolyShield);
        lurker(
            &mut app,
            Vec2::new(0.0, -(VENOM_IS_COMING + HEEL + 1.0)),
            crate::actor::blessing::WARDED_AGAINST,
        );
        app.add_systems(Update, ward_themselves);
        app.update();

        assert!(asked(&app).is_empty(), "it warded itself against nothing");
    }

    #[test]
    fn a_ward_already_on_is_not_cast_again() {
        let (mut app, mate) = line();
        caster(&mut app, mate, crate::actor::spell::Spell::HolyShield);
        lurker(
            &mut app,
            Vec2::new(0.0, -40.0),
            crate::actor::blessing::WARDED_AGAINST,
        );
        app.world_mut()
            .entity_mut(mate)
            .insert(crate::actor::blessing::Shielded::new());
        app.add_systems(Update, ward_themselves);
        app.update();

        assert!(asked(&app).is_empty(), "a second ward went over the first");
    }

    #[test]
    fn a_companion_carries_a_ward_to_a_poisoned_friend() {
        let (mut app, mate) = line();
        caster(&mut app, mate, crate::actor::spell::Spell::HolyShield);
        let at = Vec2::new(0.0, -70.0);
        let friend = ailing(&mut app, at, crate::actor::blessing::WARDED_AGAINST);
        thinks(&mut app);
        app.add_systems(Update, labour);
        app.update();

        assert_eq!(
            app.world().get::<Job>(mate).unwrap().on_body(Task::Cleanse),
            Some(friend),
            "nobody took the cure over"
        );
        let asked = asked(&app);
        assert_eq!(asked.len(), 1, "nobody cast it");
        assert_eq!(asked[0].who, mate);
        assert_eq!(asked[0].at, Some(friend));
        let spot = held(&app, mate).expect("it was not sent anywhere");
        assert!(
            spot.distance(at) <= Task::Cleanse.reach(),
            "it was sent to {spot}, which is out of the spell's own range"
        );
    }

    #[test]
    fn nobody_walks_to_somebody_who_can_cure_themselves() {
        // The self-cast is requested but unresolved until `Simulate`, so the friend
        // still looks poisoned this frame.
        let (mut app, mate) = line();
        caster(&mut app, mate, crate::actor::spell::Spell::HolyShield);
        let friend = ailing(
            &mut app,
            Vec2::new(0.0, -70.0),
            crate::actor::blessing::WARDED_AGAINST,
        );
        caster(&mut app, friend, crate::actor::spell::Spell::HolyShield);
        thinks(&mut app);
        app.add_systems(Update, labour);
        app.update();

        assert_eq!(
            app.world().get::<Job>(mate).unwrap().busy_with(),
            None,
            "somebody set off to cure a friend who was already curing themselves"
        );
        assert!(asked(&app).is_empty(), "two runes went on one poisoning");
    }

    #[test]
    fn a_ward_is_asked_for_once_and_not_every_frame() {
        let (mut app, mate) = line();
        caster(&mut app, mate, crate::actor::spell::Spell::HolyShield);
        ailing(
            &mut app,
            Vec2::new(0.0, -70.0),
            crate::actor::blessing::WARDED_AGAINST,
        );
        thinks(&mut app);
        app.add_systems(Update, labour);
        app.update();
        app.update();

        assert_eq!(asked(&app).len(), 1, "it asked again while it waited");
    }

    #[test]
    fn work_finished_is_work_let_go_of() {
        let mut working = Job::default();
        let mut duty = Duty::Follow;
        working.take_up(Task::Fight, Target::Body(Entity::from_raw_u32(1).unwrap()));
        stop_working(&mut working, &mut duty);

        assert_eq!(
            working.busy_with(),
            None,
            "it is still down as fighting something that is not there"
        );
        assert_eq!(working.at, None);
    }

    fn a_working_day(app: &mut App, who: Entity) {
        app.world_mut()
            .entity_mut(who)
            .insert(crate::actor::memao::Facing::default());
    }

    fn stone(app: &mut App, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                crate::scenery::stone::Standing {
                    tile: IVec2::ZERO,
                    drawing: 0,
                    top: 0.0,
                },
                crate::actor::vitals::Health::new(9),
                Transform::from_xyz(at.x, at.y, 0.0),
            ))
            .id()
    }

    /// Full grown, because a helper leaves the young ones standing and a
    /// seedling would never be filed as work at all.
    fn tree(app: &mut App, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                crate::scenery::tree::Rooted {
                    cell: IVec2::ZERO,
                    drawing: rareicon_world::props::drawing_of(
                        0,
                        rareicon_world::props::Stage::Mature,
                    ),
                    planted: false,
                    top: 0.0,
                    wide: 0.0,
                },
                Transform::from_xyz(at.x, at.y, 0.0),
                GlobalTransform::from_xyz(at.x, at.y, 0.0),
            ))
            .id()
    }

    fn hand(who: Entity, at: Vec2) -> Hand {
        Hand {
            who,
            at,
            post: Some(Vec2::new(0.0, -HEEL)),
            slot: 1,
            ordered: false,
            busy: None,
            on: None,
            holding: None,
            tooled: Tooled::default().with(Task::Quarry).with(Task::Fell),
            bottle: false,
            can_ward: false,
            stance: Stance::Aggressive,
            breath: None,
            at_peace: true,
        }
    }

    /// Dropped for want of a swing, the tree was offered straight back and
    /// the companion walked to it and away again until it had rested.
    #[test]
    fn a_winded_companion_is_not_sent_back_to_its_tree() {
        use crate::scenery::chop::AXE_COST;

        let who = Entity::from_raw_u32(1).unwrap();
        let post = Vec2::new(0.0, -HEEL);
        let tree = Target::Tree(IVec2::ZERO);
        let chore = Chore {
            task: Task::Fell,
            what: tree,
            at: post + Vec2::new(NOTICES * 0.5, 0.0),
        };
        let offered = |hand: Hand| {
            let mut offers = Vec::new();
            chore_offers(&hand, post, &[chore], None, &mut offers);
            !offers.is_empty()
        };
        let winded = Hand {
            breath: Some(AXE_COST * WINDED - 1),
            ..hand(who, post)
        };
        assert!(!offered(winded), "sent back to the tree short of breath");
        assert!(
            offered(Hand {
                breath: Some(AXE_COST * WINDED),
                ..winded
            }),
            "kept from the tree once rested"
        );
        assert!(
            offered(Hand {
                breath: Some(AXE_COST),
                busy: Some(Task::Fell),
                on: Some(tree),
                ..winded
            }),
            "taken off a tree it could still swing at"
        );
    }

    /// On its guard it takes up no new work, and keeps only the job it had.
    /// Offered the work the moment a fight fell out of reach, it walked to the
    /// tree and back to the foe each time the foe stepped past the leash.
    #[test]
    fn a_companion_on_its_guard_takes_up_no_work() {
        let who = Entity::from_raw_u32(1).unwrap();
        let post = Vec2::new(0.0, -HEEL);
        let tree = Target::Tree(IVec2::ZERO);
        let chore = Chore {
            task: Task::Fell,
            what: tree,
            at: post + Vec2::new(NOTICES * 0.5, 0.0),
        };
        let offered = |hand: Hand| {
            let mut offers = Vec::new();
            chore_offers(&hand, post, &[chore], None, &mut offers);
            !offers.is_empty()
        };
        let guarded = Hand {
            at_peace: false,
            ..hand(who, post)
        };
        assert!(!offered(guarded), "sent to a tree mid-fight");
        assert!(
            offered(Hand {
                busy: Some(Task::Fell),
                on: Some(tree),
                ..guarded
            }),
            "taken off the tree it had"
        );
    }

    /// A foe on a companion out at its work is fought there, though it is
    /// further from the line than a fight is joined: otherwise the body worked
    /// on with the foe chewing on it.
    #[test]
    fn a_foe_on_a_companion_at_work_beats_the_work() {
        let who = Entity::from_raw_u32(1).unwrap();
        let them = Entity::from_raw_u32(2).unwrap();
        let post = Vec2::new(0.0, -HEEL);
        let out = post
            + Vec2::new(
                joins_in() + rareicon_world::stance::party().lets_go + 10.0,
                0.0,
            );
        let mut working = hand(who, out);
        working.tooled = working.tooled.with(Task::Fight);
        working.busy = Some(Task::Fell);
        working.on = Some(Target::Tree(IVec2::ZERO));
        let scene = |pressing: bool| Scene {
            chores: vec![Chore {
                task: Task::Fell,
                what: Target::Tree(IVec2::ZERO),
                at: post + Vec2::new(NOTICES * 0.5, 0.0),
            }],
            hands: vec![working],
            foes: vec![Foe {
                who: them,
                at: out + Vec2::new(8.0, 0.0),
                on: pressing.then_some(Pressed {
                    who,
                    at: out,
                    leads: false,
                }),
            }],
            ..Scene::default()
        };

        let task = |plans: Vec<Plan>| match plans[0].want {
            Want::Work { task, .. } => Some(task),
            Want::Idle => None,
        };
        assert_eq!(task(decide(&scene(true))), Some(Task::Fight));
        assert_eq!(
            task(decide(&scene(false))),
            Some(Task::Fell),
            "a foe merely passing that far out was chased"
        );
    }

    #[test]
    fn a_chore_the_walk_cannot_get_to_is_not_offered() {
        let who = Entity::from_raw_u32(1).unwrap();
        let post = Vec2::new(0.0, -HEEL);
        let chore = Chore {
            task: Task::Fell,
            what: Target::Tree(IVec2::ZERO),
            at: post + Vec2::new(NOTICES * 0.5, 0.0),
        };
        let mut offers = Vec::new();
        chore_offers(&hand(who, post), post, &[chore], None, &mut offers);
        assert_eq!(offers.len(), 1, "a tree half a leash away was passed over");

        let nowhere = crate::world::route::Field::spread(
            crate::world::chunk::world_to_tile(post),
            0,
            &crate::world::levels::Levels::default(),
        );
        let mut offers = Vec::new();
        chore_offers(
            &hand(who, post),
            post,
            &[chore],
            Some(&nowhere),
            &mut offers,
        );
        assert!(offers.is_empty(), "it was sent to a tree it cannot walk to");
    }

    #[test]
    fn a_decision_is_made_without_a_world() {
        let who = Entity::from_raw_u32(1).unwrap();
        let scene = Scene {
            chores: vec![Chore {
                task: Task::Quarry,
                what: Target::Stone(IVec2::new(3, 4)),
                at: Vec2::new(0.0, -40.0),
            }],
            hands: vec![hand(who, Vec2::new(0.0, -HEEL))],
            ..Scene::default()
        };

        let plans = decide(&scene);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].who, who);
        let Want::Work { task, what, .. } = plans[0].want else {
            panic!("it was given nothing to do with a boulder in front of it");
        };
        assert_eq!(task, Task::Quarry);
        assert_eq!(what, Target::Stone(IVec2::new(3, 4)));
    }

    fn folk(who: Entity, at: Vec2) -> Folk {
        Folk {
            who,
            at,
            down: false,
            health: 1.0,
            venom: None,
            can_ward: false,
        }
    }

    #[test]
    fn who_gets_what_does_not_depend_on_who_was_asked_first() {
        let wren = Entity::from_raw_u32(1).unwrap();
        let ash = Entity::from_raw_u32(2).unwrap();
        let near = Entity::from_raw_u32(3).unwrap();
        let far = Entity::from_raw_u32(4).unwrap();

        let casualties = vec![
            Folk {
                down: true,
                ..folk(near, Vec2::new(0.0, -60.0))
            },
            Folk {
                down: true,
                ..folk(far, Vec2::new(0.0, -160.0))
            },
        ];
        let hands = vec![
            hand(wren, Vec2::new(0.0, -HEEL)),
            hand(ash, Vec2::new(0.0, -120.0)),
        ];

        let asked = |hands: Vec<Hand>| {
            let plans = decide(&Scene {
                hands,
                folk: casualties.clone(),
                ..Scene::default()
            });
            let mut on: Vec<(Entity, Target)> = plans
                .iter()
                .filter_map(|plan| match plan.want {
                    Want::Work { what, .. } => Some((plan.who, what)),
                    Want::Idle => None,
                })
                .collect();
            on.sort_by_key(|(who, _)| who.to_bits());
            on
        };

        let forwards = asked(hands.clone());
        let backwards = asked(hands.into_iter().rev().collect());
        assert_eq!(
            forwards, backwards,
            "the party decided differently for being asked in a different order"
        );
        assert_eq!(forwards.len(), 2, "somebody was left standing about");
    }

    #[test]
    fn a_body_keeps_the_patient_it_already_has() {
        let who = Entity::from_raw_u32(1).unwrap();
        let theirs = Entity::from_raw_u32(2).unwrap();
        let nearer = Entity::from_raw_u32(3).unwrap();
        let held = Target::Body(theirs);

        let mut settled = hand(who, Vec2::ZERO);
        settled.busy = Some(Task::Rescue);
        settled.on = Some(held);

        let plans = decide(&Scene {
            hands: vec![settled],
            folk: vec![
                Folk {
                    down: true,
                    ..folk(theirs, Vec2::new(0.0, -80.0))
                },
                Folk {
                    down: true,
                    ..folk(nearer, Vec2::new(0.0, -20.0))
                },
            ],
            ..Scene::default()
        });

        let Want::Work { what, .. } = plans[0].want else {
            panic!("it dropped the casualty it was walking to");
        };
        assert_eq!(
            what, held,
            "it turned round for a nearer casualty and left the one it had"
        );
    }

    #[test]
    fn the_rank_beats_the_distance_every_time() {
        let who = Entity::from_raw_u32(1).unwrap();
        let down = Entity::from_raw_u32(2).unwrap();
        let plans = decide(&Scene {
            chores: vec![Chore {
                task: Task::Quarry,
                what: Target::Stone(IVec2::ZERO),
                at: Vec2::new(0.0, -HEEL),
            }],
            hands: vec![hand(who, Vec2::new(0.0, -HEEL))],
            folk: vec![Folk {
                down: true,
                ..folk(down, Vec2::new(0.0, -HEEL - GOES_FOR + 1.0))
            }],
            foes: Vec::new(),
            ..Scene::default()
        });

        let Want::Work { task, .. } = plans[0].want else {
            panic!("it was given nothing at all");
        };
        assert_eq!(
            task,
            Task::Rescue,
            "a boulder underfoot beat a friend on the ground"
        );
    }

    #[test]
    fn a_casualty_outranks_a_boulder_in_the_same_breath() {
        let who = Entity::from_raw_u32(1).unwrap();
        let down = Entity::from_raw_u32(2).unwrap();
        let scene = Scene {
            chores: vec![Chore {
                task: Task::Quarry,
                what: Target::Stone(IVec2::ZERO),
                at: Vec2::new(0.0, -40.0),
            }],
            hands: vec![hand(who, Vec2::new(0.0, -HEEL))],
            folk: vec![Folk {
                who: down,
                at: Vec2::new(0.0, -70.0),
                down: true,
                health: 0.1,
                venom: None,
                can_ward: false,
            }],
            foes: Vec::new(),
            ..Scene::default()
        };

        let plans = decide(&scene);
        assert_eq!(plans.len(), 1);
        let Want::Work { task, what, .. } = plans[0].want else {
            panic!("it was given nothing with a friend on the ground");
        };
        assert_eq!(task, Task::Rescue, "it went quarrying past a casualty");
        assert_eq!(what, Target::Body(down));
    }

    #[test]
    fn the_axe_keeps_swinging_between_thinks() {
        let (mut app, mate) = line();
        a_working_day(&mut app, mate);
        tree(&mut app, Vec2::new(0.0, -34.0));
        thinks(&mut app);
        assert_eq!(
            app.world().get::<Job>(mate).unwrap().busy_with(),
            Some(Task::Fell),
            "it was never given the tree"
        );

        app.add_systems(Update, labour);
        // No rig here, so clear `Working` by hand between swings; `labour` waits for it.
        app.update();
        app.world_mut()
            .entity_mut(mate)
            .remove::<crate::actor::memao::Working>();
        app.update();

        let messages = app
            .world()
            .resource::<Messages<crate::scenery::chop::Bite>>();
        let mut cursor = messages.get_cursor();
        let bites = cursor.read(messages).count();
        assert!(bites > 0, "the axe stopped between thinks");
    }

    #[test]
    fn a_companion_pays_for_its_own_axe_swings() {
        use crate::actor::vitals::Energy;
        use crate::scenery::chop::AXE_COST;

        let (mut app, mate) = line();
        a_working_day(&mut app, mate);
        app.world_mut()
            .entity_mut(mate)
            .insert(Energy::new(AXE_COST * 3));
        tree(&mut app, Vec2::new(0.0, -34.0));
        thinks(&mut app);
        app.add_systems(Update, labour);

        app.update();
        assert_eq!(
            app.world().get::<Energy>(mate).unwrap().now(),
            AXE_COST * 2,
            "the swing went up for nothing"
        );

        for _ in 0..2 {
            app.world_mut()
                .entity_mut(mate)
                .remove::<crate::actor::memao::Working>();
            app.update();
        }
        assert_eq!(app.world().get::<Energy>(mate).unwrap().now(), 0);
        assert_eq!(
            app.world().get::<Job>(mate).unwrap().busy_with(),
            Some(Task::Fell),
            "it gave the tree up while it could still afford the swing"
        );

        app.world_mut()
            .entity_mut(mate)
            .remove::<crate::actor::memao::Working>();
        app.update();
        let job = app.world().get::<Job>(mate).unwrap();
        assert_eq!(job.busy_with(), None, "it went on chopping on an empty bar");
        assert_eq!(
            app.world().get::<Duty>(mate),
            Some(&Duty::Follow),
            "it was left standing at a trunk it cannot swing at"
        );
    }

    #[test]
    fn a_plan_for_something_that_is_not_there_is_refused() {
        let (mut app, mate) = line();
        a_working_day(&mut app, mate);
        app.world_mut()
            .entity_mut(mate)
            .insert(Duty::Hold(Vec2::new(0.0, -40.0)));
        {
            let mut job = app.world_mut().get_mut::<Job>(mate).unwrap();
            job.take_up(Task::Quarry, Target::Stone(IVec2::new(9, 9)));
            job.holding = Some(Vec2::new(0.0, -40.0));
        }
        thinks(&mut app);

        let job = app.world().get::<Job>(mate).unwrap();
        assert_eq!(
            job.busy_with(),
            None,
            "it went on working a stone that is not in this world"
        );
        assert_eq!(
            app.world().get::<Duty>(mate),
            Some(&Duty::Follow),
            "it was left standing at a spot beside nothing"
        );
    }

    #[test]
    fn the_party_goes_back_to_work_when_the_fight_is_over() {
        let (mut app, mate) = line();
        a_working_day(&mut app, mate);
        let _rock = stone(&mut app, Vec2::new(0.0, -40.0));
        let worm = villain(&mut app, Vec2::new(0.0, -64.0));
        thinks(&mut app);
        assert_eq!(
            app.world().get::<Job>(mate).unwrap().busy_with(),
            Some(Task::Fight),
            "it did not join the fight"
        );

        app.world_mut().entity_mut(worm).despawn();
        thinks(&mut app);

        let job = app.world().get::<Job>(mate).unwrap();
        assert_eq!(
            job.busy_with(),
            Some(Task::Quarry),
            "the fight was over and it never picked its pickaxe back up"
        );
        assert_eq!(job.at, Some(Target::Stone(IVec2::ZERO)));
    }

    /// A party that cleared the seedlings would undo the one thing that puts
    /// young trees back in the world. They are never filed as work at all, so
    /// nothing downstream has to remember to skip them.
    #[test]
    fn a_young_tree_is_not_work() {
        for stage in rareicon_world::props::GROWING {
            let (mut app, _mate) = line();
            let cell = IVec2::new(11, 4);
            app.world_mut().spawn((
                crate::scenery::tree::Rooted {
                    cell,
                    drawing: rareicon_world::props::drawing_of(0, stage),
                    planted: false,
                    top: 0.0,
                    wide: 0.0,
                },
                Transform::from_xyz(40.0, 0.0, 0.0),
            ));

            let filed = app
                .world()
                .resource::<Chores>()
                .get(Target::Tree(cell))
                .is_some();
            assert_eq!(
                filed,
                !rareicon_world::props::left_to_grow(stage),
                "a {stage:?} was {}filed as work",
                if filed { "" } else { "not " }
            );
        }
    }

    /// An orchard is somebody's work. A party that cleared it while its owner
    /// was away would be the most expensive bug in the game, so a planted tree
    /// is never filed as work at any age -- not even the ages a wild tree of
    /// the same size would be taken at.
    #[test]
    fn a_planted_tree_is_never_work() {
        for stage in rareicon_world::props::GROWING {
            let (mut app, _mate) = line();
            let cell = IVec2::new(13, -6);
            app.world_mut().spawn((
                crate::scenery::tree::Rooted {
                    cell,
                    drawing: rareicon_world::props::drawing_of(0, stage),
                    planted: true,
                    top: 0.0,
                    wide: 0.0,
                },
                Transform::from_xyz(40.0, 0.0, 0.0),
            ));

            assert!(
                app.world()
                    .resource::<Chores>()
                    .get(Target::Tree(cell))
                    .is_none(),
                "a planted {stage:?} was filed as work"
            );
        }
    }

    /// The streamer hangs a tree off its chunk with a local transform and nothing else; the
    /// global one it would be filed under is still the default until propagation runs, and a whole
    /// forest filed at the origin is a forest every companion standing there can reach.
    #[test]
    fn a_tree_is_filed_where_it_stands_rather_than_where_it_has_not_been_drawn_yet() {
        let (mut app, _mate) = line();
        let far = Vec2::new(600.0, -240.0);
        let chunk = app.world_mut().spawn(Transform::default()).id();
        app.world_mut().spawn((
            ChildOf(chunk),
            crate::scenery::tree::Rooted {
                cell: IVec2::new(7, -3),
                drawing: rareicon_world::props::drawing_of(0, rareicon_world::props::Stage::Mature),
                planted: false,
                top: 0.0,
                wide: 0.0,
            },
            Transform::from_translation(far.extend(0.0)),
        ));

        let filed = app
            .world()
            .resource::<Chores>()
            .get(Target::Tree(IVec2::new(7, -3)))
            .expect("the tree was never filed");
        assert_eq!(filed.at, far, "a tree {} from where it stands", filed.at);
    }

    #[test]
    fn a_companion_fells_a_tree_beside_the_party() {
        let (mut app, mate) = line();
        a_working_day(&mut app, mate);
        let _trunk = tree(&mut app, Vec2::new(0.0, -40.0));
        thinks(&mut app);

        let job = app.world().get::<Job>(mate).unwrap();
        assert_eq!(job.busy_with(), Some(Task::Fell), "it walked past a tree");
        assert_eq!(job.at, Some(Target::Tree(IVec2::ZERO)));
        let spot = held(&app, mate).expect("it was not sent anywhere");
        assert!(
            spot.distance(Vec2::new(0.0, -40.0)) <= Task::Fell.reach(),
            "it was sent to {spot}, which is not within an axe's swing"
        );
    }

    #[test]
    fn the_nearer_chore_wins_whichever_kind_it_is() {
        let (mut app, mate) = line();
        a_working_day(&mut app, mate);
        stone(&mut app, Vec2::new(0.0, -60.0));
        let _trunk = tree(&mut app, Vec2::new(0.0, -34.0));
        thinks(&mut app);

        assert_eq!(
            app.world().get::<Job>(mate).unwrap().on(Task::Fell),
            Some(Target::Tree(IVec2::ZERO)),
            "it crossed the clearing for a stone with a tree at its elbow"
        );
    }

    #[test]
    fn a_rune_is_reached_for_before_a_bottle() {
        assert!(
            TENDS_AT > WORTH_A_BOTTLE,
            "a bottle is spent at {WORTH_A_BOTTLE} before a rune at {TENDS_AT}"
        );
    }

    #[test]
    fn a_bottle_is_not_spent_on_a_scratch() {
        let (mut app, mate) = line();
        stocked(&mut app, mate);
        hurt(&mut app, Vec2::new(0.0, -70.0), WORTH_A_BOTTLE + 0.1);
        thinks(&mut app);

        assert_eq!(
            app.world().get::<Job>(mate).unwrap().busy_with(),
            None,
            "a bottle was carried to somebody who did not need one"
        );
    }

    #[test]
    fn an_empty_pocket_sends_nobody() {
        let (mut app, mate) = line();
        hurt(&mut app, Vec2::new(0.0, -70.0), 0.1);
        thinks(&mut app);

        assert_eq!(
            app.world().get::<Job>(mate).unwrap().busy_with(),
            None,
            "somebody set off to hand over a bottle they do not have"
        );
    }

    #[test]
    fn a_body_on_the_ground_is_left_to_whoever_is_already_going() {
        let (mut app, mate) = line();
        stocked(&mut app, mate);
        let down = fallen(&mut app, Vec2::new(0.0, -70.0));
        thinks(&mut app);

        let job = app.world().get::<Job>(mate).unwrap();
        assert_eq!(
            job.busy_with(),
            Some(Task::Rescue),
            "the bottle was spent on somebody a rescuer was already going to"
        );
        assert_eq!(job.at, Some(Target::Body(down)));
    }

    #[test]
    fn picking_a_friend_up_outranks_the_fight_and_the_stone() {
        let (mut app, mate) = line();
        let down = fallen(&mut app, Vec2::new(0.0, -70.0));
        villain(&mut app, Vec2::new(0.0, -40.0));
        thinks(&mut app);

        let job = app.world().get::<Job>(mate).unwrap();
        assert_eq!(job.task, Some(Task::Rescue), "it went for the fight");
        assert_eq!(job.at, Some(Target::Body(down)));
    }

    #[test]
    fn two_companions_do_not_both_stand_over_one_body() {
        let (mut app, first) = line();
        let second = app
            .world_mut()
            .spawn((
                crate::actor::attire::Worn::nth(2),
                Duty::default(),
                Transform::from_xyz(0.0, -HEEL, 0.0),
            ))
            .id();
        app.world_mut()
            .run_system_once(
                move |mut commands: Commands, mut party: ResMut<crate::actor::party::Party>| {
                    party.enlist(&mut commands, second, "Other");
                },
            )
            .expect("the party takes them on");
        let near = fallen(&mut app, Vec2::new(0.0, -60.0));
        let far = fallen(&mut app, Vec2::new(0.0, -120.0));
        thinks(&mut app);

        let one = app.world().get::<Job>(first).unwrap().at;
        let two = app.world().get::<Job>(second).unwrap().at;
        assert_ne!(one, two, "both went to the same body");
        assert!(one == Some(Target::Body(near)) || one == Some(Target::Body(far)));
        assert!(two == Some(Target::Body(near)) || two == Some(Target::Body(far)));
    }

    #[test]
    fn a_rescue_is_not_a_swing() {
        assert!(
            Task::Rescue
                .swing(crate::actor::memao::Facing::Front)
                .is_none()
        );
        assert!(Task::Rescue.in_hand(&crate::actor::attire::Worn::default()));
    }

    #[test]
    fn a_better_sword_does_not_end_the_partys_fighting_career() {
        use crate::actor::attire::{Garb, Slot, WOODEN, WOODEN_SWORD, Worn};

        let mut worn = Worn::default();
        worn.wear(Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN));
        assert!(Task::Fight.in_hand(&worn), "a wooden sword is not a sword");

        worn.wear(Garb::new(Slot::Sword, 2, WOODEN));
        assert!(
            Task::Fight.in_hand(&worn),
            "the second sword in the pack is not a sword"
        );

        let mut hoed = Worn::default();
        hoed.wear(Garb::new(Slot::Pick, crate::actor::attire::HOE, WOODEN));
        assert!(
            !Task::Quarry.in_hand(&hoed),
            "a hoe was sent to break stone"
        );
    }

    #[test]
    fn a_body_given_orders_has_what_the_orders_need() {
        let mut world = World::new();
        let who = world.spawn(Duty::default()).id();
        assert!(
            world.get::<Job>(who).is_some(),
            "a body with orders has no job to do them with"
        );
        assert!(
            world.get::<Marching>(who).is_some(),
            "a body with orders has no way of being on its way"
        );
        assert!(
            world.get::<Guards>(who).is_some(),
            "a body with orders cannot defend itself"
        );
    }

    #[test]
    fn two_companions_take_two_sides_of_one_creature() {
        let (mut app, first) = line();
        let second = app
            .world_mut()
            .spawn((
                crate::actor::attire::Worn::nth(2),
                Stance::Aggressive,
                Duty::default(),
                Job::default(),
                Transform::from_xyz(0.0, -HEEL, 0.0),
            ))
            .id();
        app.world_mut()
            .run_system_once(
                move |mut commands: Commands, mut party: ResMut<crate::actor::party::Party>| {
                    party.enlist(&mut commands, second, "Other");
                },
            )
            .expect("the party takes them on");

        let at = Vec2::new(0.0, -64.0);
        villain(&mut app, at);
        thinks(&mut app);

        let one = held(&app, first).expect("the first was not sent anywhere");
        let two = held(&app, second).expect("the second was not sent anywhere");
        assert!(
            one.distance(two) > SETTLED * 2.0,
            "both were sent to {one} and {two}, which is the same place"
        );
        for spot in [one, two] {
            assert!(
                spot.distance(at) <= Task::Fight.reach(),
                "a flank at {spot} cannot reach what it is fighting"
            );
        }
    }

    #[test]
    fn the_ranks_bracket_a_creature_rather_than_queueing_behind_it() {
        assert!(flank(1) > 0.0 && flank(2) < 0.0, "both ranks went one way");
        assert_eq!(flank(1), -flank(2), "the party is lopsided");
        assert!(
            flank(3).abs() > flank(1).abs(),
            "the third rank stands where the first does"
        );
    }

    #[test]
    fn nobody_marches_at_a_worm_that_is_underground() {
        let (mut app, mate) = line();
        let worm = villain(&mut app, Vec2::new(0.0, -50.0));
        app.world_mut()
            .entity_mut(worm)
            .insert(crate::actor::vitals::Hidden);
        thinks(&mut app);

        assert_eq!(app.world().get::<Job>(mate).unwrap().at, None);
        assert_eq!(held(&app, mate), None, "the party went to fight a burrow");

        app.world_mut()
            .entity_mut(worm)
            .remove::<crate::actor::vitals::Hidden>();
        thinks(&mut app);
        assert_eq!(
            app.world().get::<Job>(mate).unwrap().at,
            Some(Target::Body(worm)),
            "a worm that surfaced is still not worth fighting"
        );
    }

    #[test]
    fn a_fight_across_the_field_is_not_the_party_s_business() {
        let (mut app, mate) = line();
        villain(&mut app, Vec2::new(0.0, -(joins_in() + 40.0)));
        thinks(&mut app);

        assert_eq!(app.world().get::<Job>(mate).unwrap().at, None);
        assert_eq!(held(&app, mate), None, "the companion wandered off");
    }

    #[test]
    fn a_companion_told_to_hold_a_spot_holds_it_through_a_fight() {
        let (mut app, mate) = line();
        villain(&mut app, Vec2::new(0.0, -50.0));
        let parked = Vec2::new(200.0, 200.0);
        *app.world_mut().get_mut::<Duty>(mate).unwrap() = Duty::Hold(parked);
        thinks(&mut app);

        assert_eq!(held(&app, mate), Some(parked), "the order was overruled");
        assert_eq!(app.world().get::<Job>(mate).unwrap().at, None);
    }

    #[test]
    fn a_companion_goes_back_to_the_line_when_the_fight_is_over() {
        let (mut app, mate) = line();
        let worm = villain(&mut app, Vec2::new(0.0, -50.0));
        thinks(&mut app);
        assert!(held(&app, mate).is_some());

        app.world_mut().entity_mut(worm).despawn();
        thinks(&mut app);
        assert_eq!(
            app.world().get::<Duty>(mate).copied(),
            Some(Duty::Follow),
            "it is still standing where the creature was"
        );
    }

    #[test]
    fn a_thing_with_a_pool_is_not_a_thing_to_fight() {
        // `Health` alone is not "can be hit": stones have it too.
        let mut world = World::new();
        let stone = world
            .spawn((
                crate::actor::vitals::Health::new(3),
                crate::actor::vitals::Inanimate,
                Transform::default(),
            ))
            .id();
        let minion = world
            .spawn((
                crate::actor::vitals::Health::new(6),
                crate::actor::party::Ours,
                Transform::default(),
            ))
            .id();
        let worm = world
            .spawn((crate::actor::vitals::Health::new(4), Transform::default()))
            .id();

        let mut enemies = world.query_filtered::<Entity, (
            With<crate::actor::vitals::Health>,
            Without<crate::actor::vitals::Inanimate>,
            Without<crate::actor::party::Ours>,
        )>();
        let found: Vec<Entity> = enemies.iter(&world).collect();

        assert!(found.contains(&worm), "nothing is worth fighting any more");
        assert!(!found.contains(&stone), "a boulder is an enemy");
        assert!(
            !found.contains(&minion),
            "a minion we raised ourselves is an enemy"
        );
    }

    #[test]
    fn the_spot_beside_a_stone_holds_still() {
        let stone = Vec2::new(100.0, 40.0);
        let post = Vec2::new(60.0, 40.0);
        let beside =
            |from: Vec2| stone + (from - stone).normalize_or(Vec2::NEG_Y) * (AT_THE_FACE * 0.7);

        assert_eq!(
            beside(post),
            beside(post),
            "the spot is not a function of the post"
        );

        let spot = beside(post);
        assert!(
            spot.distance(stone) <= AT_THE_FACE,
            "a companion stands {} from a stone it can reach at {AT_THE_FACE}",
            spot.distance(stone)
        );
        assert!(spot.distance(stone) > Duty::Follow.near_enough());
    }

    #[test]
    fn being_told_to_wait_somewhere_outranks_finding_a_stone() {
        let mine = Vec2::new(40.0, 12.0);
        let theirs = Vec2::new(-90.0, 5.0);

        let mut working = Job {
            task: Some(Task::Quarry),
            at: Some(Target::Body(Entity::from_raw_u32(1).unwrap())),
            struck: true,
            holding: Some(mine),
        };
        let mut duty = Duty::Hold(mine);
        stop_working(&mut working, &mut duty);
        assert_eq!(duty, Duty::Follow, "it never went back to the line");
        assert_eq!(working.at, None);

        let mut working = Job::default();
        let mut duty = Duty::Hold(theirs);
        stop_working(&mut working, &mut duty);
        assert_eq!(
            duty,
            Duty::Hold(theirs),
            "a body told to wait somewhere was sent back to the line"
        );
    }

    #[test]
    fn a_companion_with_no_pick_breaks_nothing() {
        let mut worn = crate::actor::attire::Worn::default();
        assert!(!Task::Quarry.in_hand(&worn), "bare hands broke a boulder");

        worn.wear(crate::actor::attire::Garb::new(
            crate::actor::attire::Slot::Pick,
            crate::actor::attire::PICKAXE,
            crate::actor::attire::WOODEN,
        ));
        assert!(Task::Quarry.in_hand(&worn));

        // A hoe shares the pickaxe's slot.
        worn.wear(crate::actor::attire::Garb::new(
            crate::actor::attire::Slot::Pick,
            crate::actor::attire::HOE,
            crate::actor::attire::WOODEN,
        ));
        assert!(!Task::Quarry.in_hand(&worn), "a hoe broke a boulder");
    }

    #[test]
    fn everybody_in_the_party_starts_able_to_quarry() {
        for seed in [0, 1, 4] {
            assert!(
                Task::Quarry.in_hand(&crate::actor::attire::Worn::nth(seed)),
                "companion {seed} has nothing to break a stone with"
            );
        }
    }

    #[test]
    fn a_follower_running_with_the_leader_does_not_flicker() {
        for behind in [0.0, 1.0, BACK_TO_A_WALK, BREAKS_INTO_A_RUN, 200.0] {
            let mut gait = Gait::Run;
            for _ in 0..8 {
                let next = keeping_up(gait, behind, true, false);
                assert_eq!(
                    next, gait,
                    "at {behind} behind a running leader the gait changes every frame"
                );
                gait = next;
            }
        }
    }

    #[test]
    fn falling_behind_a_walking_leader_is_worth_a_run() {
        assert_eq!(
            keeping_up(Gait::Walk, BREAKS_INTO_A_RUN + 1.0, false, false),
            Gait::Run
        );
        assert_eq!(
            keeping_up(Gait::Walk, BREAKS_INTO_A_RUN - 1.0, false, false),
            Gait::Walk
        );
        assert_eq!(
            keeping_up(Gait::Run, BREAKS_INTO_A_RUN - 1.0, false, false),
            Gait::Run
        );
        assert_eq!(
            keeping_up(Gait::Run, BACK_TO_A_WALK - 1.0, false, false),
            Gait::Walk
        );
        assert!(
            BACK_TO_A_WALK < BREAKS_INTO_A_RUN,
            "the buffer is inside out, which is a body that flickers"
        );
    }

    #[test]
    fn a_long_walk_is_routed_rather_than_pointed_at() {
        // A field has only eight headings, so a goal off all of them shows whether
        // the route was used.
        use crate::actor::player::{Gait, Speeds, Velocity};

        let (mut app, mate) = line();
        app.init_resource::<Speeds>()
            .init_resource::<crate::world::route::Trails>()
            .init_resource::<crate::world::levels::Levels>()
            .init_resource::<Solids>();
        let player = app
            .world_mut()
            .query_filtered::<Entity, With<Player>>()
            .single(app.world())
            .expect("the line has somebody to follow");
        app.world_mut().entity_mut(player).insert(Gait::Walk);
        let out = Vec2::new(ROUTES_FROM * 3.0, ROUTES_FROM * 1.1);
        app.world_mut().entity_mut(mate).insert((
            Velocity::default(),
            Gait::Walk,
            Marching::default(),
            Transform::from_xyz(out.x, out.y, 0.0),
        ));
        // The first march asks for the route; the field is spread on a worker and the frames
        // before it lands walk the straight line on purpose. So: ask, wait, then march again.
        let march_once = |app: &mut App| {
            app.world_mut()
                .run_system_once(march)
                .expect("the party marches");
        };
        march_once(&mut app);
        for _ in 0..10_000 {
            app.world_mut()
                .resource_mut::<crate::world::route::Trails>()
                .land(4);
            if app
                .world()
                .resource::<crate::world::route::Trails>()
                .working()
                == 0
            {
                break;
            }
        }
        march_once(&mut app);

        let went = app.world().get::<Velocity>(mate).unwrap().0;
        assert!(went != Vec2::ZERO, "it did not set off at all");
        let went = went.normalize();

        // The same goal `march` used: a station in rock is moved to ground beside it first.
        let goal = crate::actor::solid::nearest_standing(station(Vec2::ZERO, 1));
        let line = (goal - out).normalize();
        let eight = |way: Vec2| {
            [
                Vec2::X,
                Vec2::NEG_X,
                Vec2::Y,
                Vec2::NEG_Y,
                Vec2::new(1.0, 1.0).normalize(),
                Vec2::new(1.0, -1.0).normalize(),
                Vec2::new(-1.0, 1.0).normalize(),
                Vec2::new(-1.0, -1.0).normalize(),
            ]
            .iter()
            .any(|one| way.dot(*one) > 0.999)
        };
        assert!(
            !eight(line),
            "the goal was put on one of the eight, so this proves nothing"
        );

        // What the field says, rather than what the body did with it: `steer_velocity` may turn a
        // heading aside for whatever is in the way, and rock near the line would then be read as
        // proof that no route was used at all.
        let levels = app
            .world()
            .resource::<crate::world::levels::Levels>()
            .clone();
        let mut trails = app
            .world_mut()
            .remove_resource::<crate::world::route::Trails>()
            .expect("the party has routes");
        // Land whatever this ask starts, the same way the frame does.
        let mut settled = None;
        for _ in 0..10_000 {
            settled = trails
                .to(
                    crate::world::chunk::world_to_tile(goal),
                    crate::world::route::budget(out, goal, &levels),
                    &levels,
                )
                .and_then(|field| field.step(out));
            if settled.is_some() {
                break;
            }
            trails.land(4);
        }
        let routed = settled.expect("the route never landed");
        let _ = trails
            .to(
                crate::world::chunk::world_to_tile(goal),
                crate::world::route::budget(out, goal, &levels),
                &levels,
            )
            .and_then(|field| field.step(out));
        assert!(
            eight(routed),
            "the route gave {routed}, which is not one of a field's eight"
        );
        assert!(
            went.dot(routed) > 0.9,
            "it set off along {went} rather than the route's {routed}"
        );
    }

    #[test]
    fn a_short_walk_is_still_the_straight_line() {
        use crate::actor::player::{Gait, Speeds, Velocity};

        let (mut app, mate) = line();
        app.init_resource::<Speeds>()
            .init_resource::<crate::world::route::Trails>()
            .init_resource::<crate::world::levels::Levels>()
            .init_resource::<Solids>();
        let player = app
            .world_mut()
            .query_filtered::<Entity, With<Player>>()
            .single(app.world())
            .expect("the line has somebody to follow");
        app.world_mut().entity_mut(player).insert(Gait::Walk);
        let out = station(Vec2::ZERO, 1) + Vec2::new(ROUTES_FROM * 0.5, ROUTES_FROM * 0.3);
        app.world_mut().entity_mut(mate).insert((
            Velocity::default(),
            Gait::Walk,
            Marching::new(true),
            Transform::from_xyz(out.x, out.y, 0.0),
        ));
        app.world_mut()
            .run_system_once(march)
            .expect("the party marches");

        let went = app.world().get::<Velocity>(mate).unwrap().0.normalize();
        let line = (station(Vec2::ZERO, 1) - out).normalize();
        assert!(
            went.dot(line) > 0.999,
            "it took {went} for the last step instead of the line at {line}"
        );
    }

    #[test]
    fn a_follower_with_nothing_left_walks() {
        for behind in [0.0, BACK_TO_A_WALK, BREAKS_INTO_A_RUN + 1.0, 200.0] {
            for hurrying in [true, false] {
                for was in [Gait::Walk, Gait::Run] {
                    assert_eq!(
                        keeping_up(was, behind, hurrying, true),
                        Gait::Walk,
                        "a body with no wind ran at {behind} behind"
                    );
                }
            }
        }
    }

    #[test]
    fn a_follower_on_its_place_does_not_outrun_the_leader() {
        assert_eq!(closing(100.0, 0.0), 100.0);
        assert!(closing(100.0, BREAKS_INTO_A_RUN) > 100.0);
    }

    #[test]
    fn everybody_in_the_line_has_a_place_of_their_own() {
        let leader = Vec2::new(100.0, -40.0);
        let places: Vec<Vec2> = (1..FORMATION.len())
            .map(|slot| station(leader, slot))
            .collect();
        for (at, place) in places.iter().enumerate() {
            for other in &places[at + 1..] {
                assert!(
                    place.distance(*other) > HEEL / 2.0,
                    "two followers stand {} apart, which is a heap",
                    place.distance(*other)
                );
            }
        }
    }

    #[test]
    fn the_leaders_own_slot_is_where_the_leader_is() {
        let leader = Vec2::new(-12.0, 60.0);
        assert_eq!(station(leader, 0), leader);
    }

    #[test]
    fn a_follower_past_the_end_of_the_line_still_has_somewhere_to_stand() {
        let leader = Vec2::ZERO;
        assert_eq!(station(leader, 99), station(leader, FORMATION.len() - 1));
    }

    #[test]
    fn the_line_forms_close_enough_to_be_a_party() {
        for (slot, at) in FORMATION.iter().enumerate().skip(1) {
            let out = at.length();
            assert!(
                out > HEEL / 2.0,
                "slot {slot} stands {out} out, which is on top of the leader"
            );
            assert!(
                out < HEEL * 2.5,
                "slot {slot} stands {out} out, which is a straggler rather than a follower"
            );
        }
    }

    #[test]
    fn a_follower_walks_onto_its_place_rather_than_near_it() {
        let gaps = (1..FORMATION.len())
            .flat_map(|a| (a + 1..FORMATION.len()).map(move |b| (a, b)))
            .map(|(a, b)| FORMATION[a].distance(FORMATION[b]))
            .fold(f32::INFINITY, f32::min);
        assert!(
            Duty::Follow.near_enough() * 2.0 < gaps,
            "two followers stop within {} of their places and stand {gaps} apart",
            Duty::Follow.near_enough()
        );
    }

    /// A companion's blow is paid for as the player's is, and refused on
    /// less. Offline it was free while the server billed it.
    #[test]
    fn a_guards_blow_costs_what_a_players_does() {
        use crate::actor::combat::SWING_COST;
        use crate::actor::vitals::{Energy, Hostile, Hurt};

        for (left, lands) in [(SWING_COST * 2, true), (SWING_COST - 1, false)] {
            let mut app = App::new();
            app.init_resource::<Time>()
                .add_message::<Hurt>()
                .add_message::<crate::actor::combat::Swung>()
                .add_systems(Update, defend);
            let guard = app
                .world_mut()
                .spawn((
                    Transform::default(),
                    Guards::default(),
                    Energy::new(SWING_COST * 2),
                ))
                .id();
            let spent = SWING_COST * 2 - left;
            app.world_mut()
                .get_mut::<Energy>(guard)
                .unwrap()
                .take(spent);
            app.world_mut()
                .spawn((Transform::from_xyz(GUARDS_TO / 2.0, 0.0, 0.0), Hostile));
            app.update();

            let thrown = app
                .world()
                .resource::<Messages<Hurt>>()
                .iter_current_update_messages()
                .count();
            let now = app.world().get::<Energy>(guard).unwrap().now();
            match lands {
                true => {
                    assert_eq!(thrown, 1, "no blow with breath to spare");
                    assert_eq!(now, left - SWING_COST, "the blow cost nothing");
                }
                false => {
                    assert_eq!(thrown, 0, "it struck on an empty pool");
                    assert_eq!(now, left, "a refused blow was charged");
                }
            }
        }
    }

    #[test]
    fn a_guard_swings_as_soon_as_something_comes_near() {
        assert!(Guards::default().blow.is_finished());
    }

    #[test]
    fn a_guard_reaches_no_further_than_the_line_it_stands_in() {
        assert!(
            GUARDS_TO < HEEL,
            "a companion reaches {GUARDS_TO}, which is further than the \
             line it stands in is deep"
        );
    }

    #[test]
    fn a_follower_goes_wherever_the_player_is() {
        let leader = Vec2::new(30.0, -12.0);
        assert_eq!(Duty::Follow.place(Some(leader)), Some(leader));
    }

    #[test]
    fn a_held_body_stays_put_whatever_the_player_does() {
        let spot = Vec2::new(-80.0, 40.0);
        assert_eq!(
            Duty::Hold(spot).place(Some(Vec2::new(900.0, 900.0))),
            Some(spot)
        );
        assert_eq!(
            Duty::Hold(spot).place(None),
            Some(spot),
            "a held body forgot where it was standing because the player left"
        );
    }

    #[test]
    fn a_follower_with_nobody_to_follow_has_nowhere_to_be() {
        assert_eq!(Duty::Follow.place(None), None);
    }

    #[test]
    fn a_way_round_is_kept_rather_than_chosen_again_every_frame() {
        // A boulder dead ahead: both deflections past it are equally good, and without the held
        // one a companion takes turns at them and flips on the spot instead of walking round.
        let solids = vec![(
            Vec2::new(24.0, 0.0),
            Blocking {
                half: Vec2::splat(12.0),
            },
        )];
        let solids = Solids::of(solids);
        let want = Vec2::new(60.0, 0.0);

        let mut veer = 0.0;
        let first = steer_velocity(Vec2::ZERO, want, &solids, &mut veer, false);
        assert_ne!(first, Vec2::ZERO, "nowhere to go at all");
        assert_ne!(veer, 0.0, "it walked into the boulder");

        // Standing in the same spot, no closer than it was: the way round has to be the same one.
        let again = steer_velocity(Vec2::ZERO, want, &solids, &mut veer, false);
        assert_eq!(first, again, "it changed its mind with nothing changed");

        // And from a step aside, where the straight line looks clear again but nothing was gained.
        let aside = Vec2::new(0.0, 18.0);
        let held = steer_velocity(aside, want, &solids, &mut veer, false);
        assert!(
            held.y * first.y >= 0.0,
            "it turned back across itself: {first} then {held}"
        );
    }

    #[test]
    fn a_clear_way_is_walked_straight() {
        let want = Vec2::new(40.0, 0.0);
        assert_eq!(
            steer_velocity(Vec2::ZERO, want, &Solids::default(), &mut 0.0, true),
            want
        );
    }

    #[test]
    fn a_companion_rounds_what_is_in_front_of_it() {
        let trunk = Blocking {
            half: Vec2::splat(8.0),
        };
        let solids = [(Vec2::new(14.0, 0.0), trunk)];
        let held = steer_velocity(
            Vec2::ZERO,
            Vec2::new(60.0, 0.0),
            &Solids::of(solids),
            &mut 0.0,
            true,
        );
        assert_ne!(held, Vec2::ZERO, "it walked into the trunk instead");
        assert!(
            (held.length() - 60.0).abs() < 1e-3,
            "turning aside slowed it down"
        );
    }
}
