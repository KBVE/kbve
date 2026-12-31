//! Work a companion takes on by itself, near home and one tile claimed at a
//! time.
//!
//! A slime within reach of its owner comes first, being the one creature that
//! gives chase. Work waits on a fight having been over a while -- see
//! [`Alert`] -- or the party walks to the trees and back between blows.

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use lightyear::prelude::{ControlledBy, LocalTimeline};
use mmorpg_net::dim2::{
    BETWEEN_SWINGS, Breath, Companion, Deed, Driven, Errand, Held, Position, Toiling, Velocity,
    WALK_SPEED, Wearing, blow_cost, breathe_at, pay, station, tick_of,
};
use mmorpg_net::{Energy, PlayerId};
use rareicon_world::chunk::{TILE_SIZE, world_to_tile};
use rareicon_world::props::{
    Felling, GROVE, blows_to_fell, grove_at, has_plant, helpers_fell, helpers_gather, roots_at,
    stage_of, standing, standing_at, stone_at, trunk_tile,
};

use crate::companions::{Leading, Veering};
use crate::conduct::{Acts, Can, Conduct, Goal, Side, Style};
use crate::ground::Ground;
use crate::route::Headway;
use crate::session::Fallen;
use mmorpg_net::dim2::Downed;

/// How far from its owner a companion will go for a job, in world pixels:
/// several times `companions::LEAVES_STATION`, work being worth breaking
/// formation for.
const FORAGES: f32 = TILE_SIZE as f32 * 8.0;

/// How far past [`FORAGES`] its owner may walk before it lets a job go, in
/// world pixels: without it a player at the edge has it picked up and dropped
/// every tick.
const LETS_GO: f32 = TILE_SIZE as f32 * 3.0;

use rareicon_world::stance::{Alert, Stance};

/// How often an idle companion looks for something to do, in seconds: a scan
/// reads a few hundred tiles out of the generator.
const LOOKS_EVERY: f32 = 0.5;

/// How fast a companion walks to a job: a walk, which costs nothing.
const AMBLE: f32 = WALK_SPEED;

/// How long a companion leaves alone a thing it could not get to, in seconds.
const SPURNS_FOR: f32 = 30.0;

/// What a companion gave up walking to, and until when it leaves it be.
#[derive(Component, Default, Debug)]
pub struct Spurned(Vec<(Shunned, f32)>);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Shunned {
    Tile(IVec2),
    Quarry(Entity),
}

impl Spurned {
    fn add(&mut self, what: Shunned, now: f32) {
        self.0.retain(|(_, until)| *until > now);
        self.0.push((what, now + SPURNS_FOR));
    }

    fn has(&self, what: Shunned, now: f32) -> bool {
        self.0
            .iter()
            .any(|(had, until)| *had == what && *until > now)
    }

    /// Whether it is leaving `quarry` be.
    pub(crate) fn shuns(&self, quarry: Entity, now: f32) -> bool {
        self.has(Shunned::Quarry(quarry), now)
    }

    /// Leaves `quarry` be for a while.
    pub(crate) fn spurn(&mut self, quarry: Entity, now: f32) {
        self.add(Shunned::Quarry(quarry), now);
    }

    fn tiles(&self, now: f32) -> impl Iterator<Item = IVec2> + '_ {
        self.0.iter().filter_map(move |(had, until)| match had {
            Shunned::Tile(tile) if *until > now => Some(*tile),
            _ => None,
        })
    }
}

/// What a body spends and gets back as it goes, by `walk`'s own rule.
pub(crate) type Wind = (Option<&'static mut Energy>, Option<&'static mut Breath>);

/// Pays for a tick of going, or gives it back, the way `walk` does for a body
/// that is driven.
pub(crate) fn catch_breath(
    (energy, breath): (Option<Mut<Energy>>, Option<Mut<Breath>>),
    velocity: Vec2,
    tick: u32,
    step: f32,
) {
    if let (Some(mut energy), Some(mut breath)) = (energy, breath) {
        let mut pool = *energy;
        breathe_at(&mut pool, &mut breath, velocity, tick, step);
        energy.set_if_neq(pool);
    }
}

/// A body of somebody's party with nothing to do.
type Idle = (
    Entity,
    &'static Companion,
    &'static Position,
    Option<&'static Wearing>,
    Option<&'static Alert>,
    Option<&'static mmorpg_net::dim2::Storey>,
    Option<&'static Conduct>,
);

/// And what "nothing to do" means: not being steered, not already on a job,
/// not already in a fight.
type AtALooseEnd = (
    Without<Driven>,
    Without<mmorpg_net::dim2::Soldier>,
    Without<Labouring>,
    Without<Fallen>,
    Without<Downed>,
);

/// Free to work: not steered, not dead or down.
type OnItsFeet = (
    Without<Driven>,
    Without<Fallen>,
    Without<Downed>,
    Without<mmorpg_net::dim2::Planted>,
);

/// What a companion is working on.
///
/// The tile rather than an entity, because there is no entity: a stone is a
/// fact about a coordinate until somebody breaks it.
#[derive(Component)]
#[require(Headway, Spurned, Veering, crate::navigate::Navigating)]
pub struct Labouring {
    /// The tile the thing stands on, which is how the overlay names it.
    tile: IVec2,
    /// Where it stands, in world pixels.
    at: Vec2,
    deed: Deed,
    /// Blows still to land.
    left: u32,
    /// Until the next one.
    next: Timer,
}

impl Labouring {
    /// The tile it is at: claimed, which nobody else should be set to.
    pub(crate) fn tile(&self) -> IVec2 {
        self.tile
    }
}

pub struct LabourPlugin;

impl Plugin for LabourPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<crate::tools::Struck>()
            .add_systems(
                FixedUpdate,
                // Giving up first, so a claim dropped this tick is free for
                // somebody else to take in the same one.
                (
                    keep_watch,
                    stand_to.before(crate::conduct::decide),
                    give_up.after(crate::conduct::decide),
                    look_for_work,
                    work,
                )
                    .chain()
                    .in_set(crate::navigate::NavSet::Decide),
            )
            .add_observer(errand_ends_with_the_job)
            .add_observer(arm_a_companion);
    }
}

/// However the job ended, so no removal site can leave the owner predicting a
/// stop at work that is no longer there.
fn errand_ends_with_the_job(ended: On<Remove<Labouring>>, mut commands: Commands) {
    if let Ok(mut body) = commands.get_entity(ended.entity) {
        body.remove::<Errand>();
    }
}

/// Where each owner's leader is standing.
fn leaders(who: &Query<Leading, With<Driven>>) -> HashMap<u64, Vec2> {
    who.iter()
        .filter_map(|(companion, id, at)| match (companion, id) {
            (Some(companion), _) => Some((companion.owner.0, at.0)),
            (None, Some(id)) => Some((id.0, at.0)),
            (None, None) => None,
        })
        .collect()
}

/// Who stands where aboard: a body aboard the airship, or whose owner is, has
/// nothing of the ground to work, however near under the hull it lies.
type Riding = (
    Option<&'static Companion>,
    Option<&'static PlayerId>,
    &'static mmorpg_net::dim2::Storey,
);

/// The owners aboard.
fn aboard(riders: &Query<Riding, With<Driven>>) -> HashSet<u64> {
    riders
        .iter()
        .filter(|(.., on)| **on == rareicon_world::structures::Storey::ABOARD)
        .filter_map(|(companion, id, _)| companion.map(|c| c.owner.0).or(id.map(|id| id.0)))
        .collect()
}

/// A companion's quiet, and whether it is in a fight now.
type Watch = (Entity, Option<&'static mut Alert>, Option<&'static Conduct>);

/// Counts a companion's quiet since its last fight, which is what lets it
/// work: see [`Alert`].
fn keep_watch(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut party: Query<Watch, With<Companion>>,
) {
    for (who, alert, conduct) in party.iter_mut() {
        let fighting = conduct.is_some_and(Conduct::engaged);
        let Some(mut alert) = alert else {
            commands.entity(who).insert(Alert::default());
            continue;
        };
        alert.calm(time.delta_secs());
        if fighting {
            alert.fought();
        }
    }
}

/// What a companion with an owner to stand by may take up: whoever of its
/// party is in a fight is helped in it, whichever its stance.
const STANDS_BY: Can = Can::FIGHT.union(Can::TEND).union(Can::ASSIST);

/// Every companion is raised ready to fight, holding its place in the line
/// until its owner sets it to chase.
fn arm_a_companion(added: On<Add<Companion>>, mut commands: Commands) {
    commands.entity(added.entity).insert((
        Acts,
        Conduct {
            can: STANDS_BY,
            goal: Goal::Idle,
            side: Side::Realm,
            style: Style::Hold,
            notice: f32::INFINITY,
            post: Vec2::ZERO,
            leash: rareicon_world::stance::party().joins_in,
            answers: rareicon_world::stance::party().answers_to,
            lets_go: rareicon_world::stance::party().lets_go,
            ward: None,
            helping: false,
            breather: 0.0,
            in_step: None,
        },
    ));
}

/// Each companion's place in the line, which a chaser's leash is measured
/// from, and its stance as a style: a defender holds the line, a chaser
/// leaves it.
fn stand_to(
    leading: Query<Leading, With<Driven>>,
    // A general stands where the war says, and fights as it says.
    mut party: Query<
        (&Companion, &mut Conduct, Option<&Stance>),
        Without<mmorpg_net::dim2::Soldier>,
    >,
) {
    let leading = leaders(&leading);
    for (companion, mut conduct, stance) in &mut party {
        // With its owner gone it has nobody's line to keep, nor to fight for.
        let Some(leader) = leading.get(&companion.owner.0) else {
            if !conduct.can.is_empty() {
                conduct.can = Can::empty();
            }
            continue;
        };
        if conduct.can.is_empty() {
            conduct.can = STANDS_BY;
        }
        let style = match stance.copied().unwrap_or_default().chases() {
            true => Style::Close,
            false => Style::Hold,
        };
        let post = station(*leader, companion.slot);
        if conduct.style != style || conduct.post != post {
            conduct.style = style;
            conduct.post = post;
        }
    }
}

/// A companion's claim, and what giving it up asks of it.
type Claiming = (
    Entity,
    &'static Companion,
    &'static Labouring,
    Option<&'static mmorpg_net::dim2::Storey>,
    Option<&'static Conduct>,
);

/// Drops a claim whose owner has walked off, or whose thing somebody else got
/// to first.
fn give_up(
    mut commands: Commands,
    ground: Res<Ground>,
    hours: Res<crate::hours::Hours>,
    leading: Query<Leading, With<Driven>>,
    riders: Query<Riding, With<Driven>>,
    working: Query<Claiming>,
) {
    let leading = leaders(&leading);
    let aboard = aboard(&riders);

    for (entity, companion, job, on, conduct) in working.iter() {
        // Off after something, it puts its work down.
        let chasing = conduct.is_some_and(Conduct::walks_itself);
        let gone = match leading.get(&companion.owner.0) {
            Some(leader) => leader.distance(job.at) > FORAGES + LETS_GO,
            None => true,
        } || aboard.contains(&companion.owner.0)
            || on == Some(&rareicon_world::structures::Storey::ABOARD);
        if gone || chasing || !standing(&ground, job.tile, hours.0) {
            commands
                .entity(entity)
                .remove::<Labouring>()
                .remove::<Toiling>();
        }
    }
}

/// Gives an idle companion the nearest unclaimed thing within reach of its
/// owner.
#[allow(clippy::too_many_arguments)]
pub(crate) fn look_for_work(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut since: Local<f32>,
    ground: Res<Ground>,
    hours: Res<crate::hours::Hours>,
    leading: Query<Leading, With<Driven>>,
    claimed: Query<&Labouring>,
    jobs: Query<&crate::job::Job>,
    spurned: Query<&Spurned>,
    idle: Query<Idle, AtALooseEnd>,
    riders: Query<Riding, With<Driven>>,
    ledger: Res<crate::payout::Ledger>,
) {
    *since += time.delta_secs();
    if *since < LOOKS_EVERY {
        return;
    }
    *since = 0.0;

    let leading = leaders(&leading);
    let aboard = aboard(&riders);
    // A villager's job is a claim too: a woodcutter and a companion both
    // swinging at one tree each saw the other's half of it go.
    let mut taken: HashSet<IVec2> = claimed
        .iter()
        .map(|job| job.tile)
        .chain(jobs.iter().flat_map(crate::job::Job::tiles))
        .collect();

    for (entity, companion, at, held, alert, on, conduct) in idle.iter() {
        if conduct.is_some_and(Conduct::walks_itself) {
            continue;
        }
        if alert.is_some_and(|alert| !alert.at_peace()) {
            continue;
        }
        let Some(leader) = leading.get(&companion.owner.0).copied() else {
            continue;
        };
        if aboard.contains(&companion.owner.0)
            || on == Some(&rareicon_world::structures::Storey::ABOARD)
        {
            continue;
        }
        // Somebody else's claim and what this one gave up on are both off
        // the list, but only the claim is off it for the rest of the party.
        let now = time.elapsed_secs();
        let mut avoid = taken.clone();
        if let Ok(shuns) = spurned.get(entity) {
            avoid.extend(shuns.tiles(now));
        }
        // Only what its owner could break themselves.
        let owner = companion.owner.0;
        let levels = crate::payout::Levels::of(&ledger, owner);
        let fit = |deed, tile| {
            crate::payout::node_of(deed, tile, &ground, hours.0).is_none_or(|node| levels.may(node))
        };
        let bite = crate::tools::bite(held);
        let held = crate::pack::hands(held);
        let Some((deed, tile, stands)) = nearest(at.0, leader, &ground, &avoid, hours.0, fit, held)
        else {
            continue;
        };
        // Claimed here rather than when the first blow lands, or the other
        // half of the party walks to the same flower and finds it gone.
        taken.insert(tile);
        commands.entity(entity).insert((
            Labouring {
                tile,
                at: stands,
                deed,
                left: blows_for(deed, tile, bite, hours.0, &ground),
                next: Timer::from_seconds(BETWEEN_SWINGS, TimerMode::Repeating),
            },
            Errand {
                at: stands,
                reach: deed.reach(),
            },
        ));
    }
}

/// How much work a thing is.
pub(crate) fn blows_for(
    deed: Deed,
    tile: IVec2,
    bite: u32,
    now: rareicon_world::WorldTime,
    ground: &Ground,
) -> u32 {
    match deed {
        Deed::Mine => crate::payout::blows_at(tile, bite),
        // Against what is standing there now, stump and all, so the price is
        // the one the client's own copy of the same rule shows.
        Deed::Chop => {
            // The overlay files a tree under its trunk, so both facts about it
            // are read with that tile and not with the cell.
            let cell = grove_at(middle_of(tile));
            let trunk = trunk_tile(cell);
            standing_at(cell, now, ground.removed_on(trunk), ground.grown(trunk))
                .map_or(1, blows_to_fell)
        }
        Deed::Fish => crate::casts::CASTS_TO_CATCH,
        // A flower comes away in one.
        _ => 1,
    }
}

/// The middle of a tile, in world pixels.
fn middle_of(tile: IVec2) -> Vec2 {
    (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32
}

/// The nearest thing worth doing, or nothing.
///
/// Nearest to the companion but bounded by the owner, so a body that has
/// wandered a little does not drag the whole party after it.
fn nearest(
    from: Vec2,
    leader: Vec2,
    ground: &Ground,
    taken: &HashSet<IVec2>,
    now: rareicon_world::WorldTime,
    fit: impl Fn(Deed, IVec2) -> bool,
    held: Held,
) -> Option<(Deed, IVec2, Vec2)> {
    let reach = (FORAGES / TILE_SIZE as f32).ceil() as i32;
    let middle = world_to_tile(leader);
    let mut best: Option<(f32, Deed, IVec2, Vec2)> = None;

    let mut offer = |deed: Deed, tile: IVec2, at: Vec2| {
        // Only what it has the tool in hand for, as offline.
        if !held.suits(deed)
            || taken.contains(&tile)
            || !standing(ground, tile, now)
            || leader.distance(at) > FORAGES
            // A town is worked by its own people, not a party passing through.
            || !helpers_gather(tile)
            // Last: it asks what stands there.
            || !fit(deed, tile)
        {
            return;
        }
        let away = from.distance(at);
        if best.is_none_or(|(best, ..)| away < best) {
            best = Some((away, deed, tile, at));
        }
    };

    for y in -reach..=reach {
        for x in -reach..=reach {
            let tile = middle + IVec2::new(x, y);
            if has_plant(tile) {
                offer(Deed::Harvest, tile, middle_of(tile));
            } else if stone_at(tile).is_some() {
                offer(Deed::Mine, tile, middle_of(tile));
            }
        }
    }

    let cells = reach / GROVE + 1;
    let home = grove_at(leader);
    for y in -cells..=cells {
        for x in -cells..=cells {
            let cell = home + IVec2::new(x, y);
            let tile = trunk_tile(cell);
            // What is standing there today, not what generation says could be:
            // a stump is nothing to fell, and a companion that cleared the
            // seedlings would undo the only thing that puts young trees back.
            let Some(drawing) = standing_at(cell, now, ground.removed_on(tile), ground.grown(tile))
            else {
                continue;
            };
            if !helpers_fell(Felling {
                stage: stage_of(drawing),
                // Somebody's orchard is somebody's, whoever the helper belongs
                // to. The overlay knows what was put there and by whom.
                planted: ground.standing(tile).is_some(),
            }) {
                continue;
            }
            offer(Deed::Chop, tile, roots_at(cell));
        }
    }

    best.map(|(_, deed, tile, at)| (deed, tile, at))
}

/// A companion at a job, and what walking to it spends.
type Worker = (
    Entity,
    &'static mut Labouring,
    &'static Position,
    &'static mut Velocity,
    Option<&'static Toiling>,
    &'static mut Headway,
    &'static mut Spurned,
    &'static mut crate::navigate::Navigating,
    Option<&'static ControlledBy>,
    Wind,
    Option<&'static Alert>,
    Option<&'static mmorpg_net::dim2::Wearing>,
    Option<&'static Companion>,
);

/// Walks a companion to its job and works it.
#[allow(clippy::too_many_arguments)]
fn work(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    timeline: Option<Res<LocalTimeline>>,
    mut ground: ResMut<Ground>,
    hours: Res<crate::hours::Hours>,
    mut notches: ResMut<crate::notches::Notches>,
    mut cracks: ResMut<crate::cracks::Cracks>,
    mut reaped: MessageWriter<crate::payout::Reaped>,
    mut struck: MessageWriter<crate::tools::Struck>,
    ledger: Res<crate::payout::Ledger>,
    // Paused, not dropped, while its player has the keys: they are the ones
    // moving it, and it picks the job back up when they hand them back.
    mut working: Query<Worker, OnItsFeet>,
) {
    let step = time.delta_secs();
    let tick = tick_of(timeline.as_deref(), &time);
    let now = time.elapsed_secs();

    for (
        entity,
        mut job,
        at,
        mut velocity,
        toiling,
        mut headway,
        mut spurned,
        mut navigating,
        owner,
        (mut energy, breath),
        alert,
        wearing,
        companion,
    ) in working.iter_mut()
    {
        let toward = job.at - at.0;
        let errand = Errand {
            at: job.at,
            reach: job.deed.reach(),
        };

        // Out of arm's reach: walk, and do not swing at the air on the way.
        if !errand.arrived(at.0) {
            // A job it cannot get to is dropped rather than walked at, and the
            // thing left for somebody who can: told by the walker that its last
            // step at it got nowhere.
            if navigating.stalled() {
                velocity.set_if_neq(Velocity(Vec2::ZERO));
                spurned.add(Shunned::Tile(job.tile), now);
                commands
                    .entity(entity)
                    .remove::<Labouring>()
                    .remove::<Toiling>();
                catch_breath((energy, breath), velocity.0, tick, step);
                continue;
            }
            // Stopping at arm's reach, as the errand on the wire has its owner
            // carry it forward, round whatever is between by the router.
            navigating.close(job.at, AMBLE, errand.reach, tick);
            catch_breath((energy, breath), velocity.0, tick, step);
            job.next.reset();
            // Walking to the work is not doing it, and a figure that kept the
            // component would chop the air the whole way there.
            if toiling.is_some() {
                commands.entity(entity).remove::<Toiling>();
            }
            continue;
        }

        headway.rest();
        if velocity.0 != Vec2::ZERO {
            crate::walk::head(&mut velocity, Vec2::ZERO);
        }
        // Put down while it is on its guard and taken up again after, rather
        // than swung at between the blows it is trading.
        if alert.is_some_and(|alert| !alert.at_peace()) {
            job.next.reset();
            if toiling.is_some() {
                commands.entity(entity).remove::<Toiling>();
            }
            catch_breath((energy, breath), velocity.0, tick, step);
            continue;
        }
        job.next.tick(time.delta());
        // A blow costs a companion what it costs its owner. Short of it, it
        // stands and gets its breath back rather than swinging for nothing.
        let blow = job.next.just_finished()
            && blow_cost(job.deed).is_none_or(|cost| pay(energy.as_deref_mut(), cost));
        catch_breath((energy, breath), velocity.0, tick, step);
        if !blow {
            continue;
        }
        // Its tool broke at the last blow: the work is put down, as its
        // owner's swing would be refused.
        if wearing.is_some_and(|wearing| !crate::tools::holds_tool(wearing, job.deed)) {
            commands
                .entity(entity)
                .remove::<Labouring>()
                .remove::<Toiling>();
            continue;
        }
        let care =
            crate::payout::node_of(job.deed, job.tile, &ground, hours.0).map_or(0.0, |node| {
                crate::payout::care_of(&ledger, companion.map(|companion| companion.owner.0), node)
            });
        struck.write_batch(crate::tools::Struck::careful(entity, job.deed, care));

        // A tree's blows are shared with whoever else is at it, so the work
        // left is what the shared count leaves.
        job.left = job.left.saturating_sub(1);
        if job.deed == Deed::Chop && rareicon_world::props::trunk_cell(job.tile).is_some() {
            let needed = blows_for(job.deed, job.tile, 0, hours.0, &ground);
            job.left = job
                .left
                .min(needed.saturating_sub(notches.strike(job.tile)));
        }
        // And a stone's, for the same reason, with whoever is swinging at it.
        if job.deed == Deed::Mine {
            let needed = crate::payout::blows_at(job.tile, crate::tools::bite(wearing));
            job.left = job.left.min(needed.saturating_sub(cracks.strike(job.tile)));
        }
        // Every blow, so the clip starts again rather than running once and
        // leaving the figure standing through the rest of the felling.
        commands.entity(entity).insert(Toiling {
            deed: job.deed,
            toward,
            blow: toiling.map_or(0, |toiling| toiling.blow.wrapping_add(1)),
        });
        if job.left > 0 {
            continue;
        }

        // A companion's work pays whoever it follows, as their own would --
        // asked before the ground forgets what stood there.
        if let Some(owner) = owner
            && let Some(earned) =
                crate::payout::earned_by(job.deed, job.tile, job.at, &ground, hours.0, None)
        {
            reaped.write(crate::payout::Reaped {
                link: owner.owner,
                earned,
                tile: job.tile,
                at: job.at,
            });
        }
        ground.remove(job.tile, hours.0.day());
        cracks.broken(job.tile);
        commands
            .entity(entity)
            .remove::<Labouring>()
            .remove::<Toiling>();
    }
}

#[cfg(test)]
mod tests {
    use mmorpg_net::PlayerId;
    use rareicon_world::props::BLOWS_TO_BREAK;

    use super::*;
    use mmorpg_net::dim2::FEET;

    /// A world with the labour rules and nothing else.
    fn arena() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Ground>()
            .init_resource::<crate::hours::Hours>()
            .init_resource::<crate::notches::Notches>()
            .init_resource::<crate::cracks::Cracks>()
            .add_message::<crate::payout::Reaped>()
            .add_message::<crate::tools::Struck>()
            .init_resource::<crate::payout::Ledger>()
            .init_resource::<crate::route::Routes>()
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(
                FixedUpdate,
                (give_up, look_for_work, work)
                    .chain()
                    .in_set(crate::navigate::NavSet::Decide),
            );
        app
    }

    /// `run_schedule` does not advance `Time<Fixed>`, and a step of nothing is
    /// a companion that sets a velocity and never arrives.
    fn tick(app: &mut App) {
        app.world_mut().resource_mut::<Time<Fixed>>().advance_by(
            std::time::Duration::from_secs_f32(1.0 / f32::from(mmorpg_net::TICK_HZ)),
        );
        app.world_mut().run_schedule(FixedUpdate);
        app.world_mut().flush();
    }

    /// A tile with a flower on it and nothing else to pick or break round
    /// it, and the world position of its middle. Alone, so the flower is the
    /// nearest work for a body set down beside it, wherever in the world the
    /// first one happens to grow.
    fn a_flower() -> (IVec2, Vec2) {
        let alone = |tile: IVec2| {
            (-4..=4).all(|y| {
                (-4..=4).all(|x| {
                    let near = tile + IVec2::new(x, y);
                    near == tile || (!has_plant(near) && stone_at(near).is_none())
                })
            })
        };
        // In a meadow: more flowers a little way off for a second body to go
        // to, as there were before the ground was the drainage's.
        let meadow = |tile: IVec2| {
            (-7..=7)
                .flat_map(|y| (-7..=7).map(move |x| tile + IVec2::new(x, y)))
                .filter(|near| has_plant(*near) && helpers_gather(*near))
                .count()
                >= 3
        };
        let tile = (-200..200)
            .flat_map(|y| (-200..200).map(move |x| IVec2::new(x, y)))
            .find(|tile| has_plant(*tile) && alone(*tile) && meadow(*tile))
            .expect("no flower alone in a hundred and sixty thousand tiles");
        (tile, middle_of(tile))
    }

    fn party(app: &mut App, leader: Vec2, followers: &[Vec2]) -> Vec<Entity> {
        // Seasoned, so any flower in a meadow is theirs to pick.
        app.world_mut()
            .resource_mut::<crate::payout::Ledger>()
            .credit(1, "foraging", 1_000_000);
        app.world_mut()
            .spawn((PlayerId(1), Position(leader), Velocity(Vec2::ZERO), Driven));
        followers
            .iter()
            .enumerate()
            .map(|(i, at)| {
                app.world_mut()
                    .spawn((
                        Companion {
                            owner: PlayerId(1),
                            slot: i as u8 + 1,
                        },
                        Position(*at),
                        Velocity(Vec2::ZERO),
                    ))
                    .id()
            })
            .collect()
    }

    /// Stood at a job with `left` energy, what it has after working up to the
    /// moment it would start getting its breath back, and how many blows it
    /// landed.
    fn a_second_at(deed: Deed, left: u16) -> (u16, u32) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Ground>()
            .init_resource::<crate::hours::Hours>()
            .init_resource::<crate::notches::Notches>()
            .init_resource::<crate::cracks::Cracks>()
            .add_message::<crate::payout::Reaped>()
            .add_message::<crate::tools::Struck>()
            .init_resource::<crate::payout::Ledger>()
            .init_resource::<crate::route::Routes>()
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(FixedUpdate, work.in_set(crate::navigate::NavSet::Decide));
        let here = Vec2::new(300.0, 300.0);
        let who = app
            .world_mut()
            .spawn((
                Labouring {
                    tile: world_to_tile(here),
                    at: here,
                    deed,
                    left: 99,
                    next: Timer::from_seconds(BETWEEN_SWINGS, TimerMode::Repeating),
                },
                Position(here),
                Velocity(Vec2::ZERO),
                Energy {
                    current: left,
                    max: 1200,
                },
                Breath::default(),
            ))
            .id();
        let short_of_rest = mmorpg_net::dim2::CATCH_BREATH * f32::from(mmorpg_net::TICK_HZ);
        for _ in 0..short_of_rest as usize - 1 {
            tick(&mut app);
        }
        let world = app.world();
        (
            world.get::<Energy>(who).unwrap().current,
            99 - world.get::<Labouring>(who).unwrap().left,
        )
    }

    /// Taking over a companion mid-job pauses the job rather than fighting the
    /// player for the body, and handing it back picks the job up again.
    #[test]
    fn a_job_waits_while_its_body_is_being_steered() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Ground>()
            .init_resource::<crate::hours::Hours>()
            .init_resource::<crate::notches::Notches>()
            .init_resource::<crate::cracks::Cracks>()
            .add_message::<crate::payout::Reaped>()
            .add_message::<crate::tools::Struck>()
            .init_resource::<crate::payout::Ledger>()
            .init_resource::<crate::route::Routes>()
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(FixedUpdate, work.in_set(crate::navigate::NavSet::Decide));
        let here = Vec2::new(300.0, 300.0);
        let job = here + Vec2::new(200.0, 0.0);
        let who = app
            .world_mut()
            .spawn((
                Labouring {
                    tile: world_to_tile(job),
                    at: job,
                    deed: Deed::Harvest,
                    left: 1,
                    next: Timer::from_seconds(BETWEEN_SWINGS, TimerMode::Repeating),
                },
                Position(here),
                Velocity(Vec2::ZERO),
                Driven,
            ))
            .id();
        for _ in 0..30 {
            tick(&mut app);
        }
        assert_eq!(
            app.world().get::<Position>(who).unwrap().0,
            here,
            "the job pulled the body out from under its player"
        );
        assert!(
            app.world().get::<Labouring>(who).is_some(),
            "the job was dropped, not paused"
        );

        app.world_mut().entity_mut(who).remove::<Driven>();
        for _ in 0..30 {
            tick(&mut app);
        }
        assert!(
            app.world().get::<Position>(who).unwrap().0.distance(job) < here.distance(job),
            "handed back, it never went back to work"
        );
    }

    /// A tree a player is most of the way through takes a companion one blow,
    /// not the whole felling again.
    #[test]
    fn a_companion_carries_on_from_somebody_elses_notch() {
        let cell = (-40..40)
            .flat_map(|y| (-40..40).map(move |x| IVec2::new(x, y)))
            .find(|cell| rareicon_world::props::tree_at(*cell).is_some())
            .expect("no tree in six thousand cells");
        let tile = trunk_tile(cell);
        let here = roots_at(cell);

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Ground>()
            .init_resource::<crate::hours::Hours>()
            .init_resource::<crate::notches::Notches>()
            .init_resource::<crate::cracks::Cracks>()
            .add_message::<crate::payout::Reaped>()
            .add_message::<crate::tools::Struck>()
            .init_resource::<crate::payout::Ledger>()
            .init_resource::<crate::route::Routes>()
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(FixedUpdate, work.in_set(crate::navigate::NavSet::Decide));
        let needed = blows_for(Deed::Chop, tile, 0, Default::default(), &Ground::default());
        {
            let mut notches = app.world_mut().resource_mut::<crate::notches::Notches>();
            for _ in 1..needed {
                notches.strike(tile);
            }
        }
        app.world_mut().spawn((
            Labouring {
                tile,
                at: here,
                deed: Deed::Chop,
                left: needed,
                next: Timer::from_seconds(BETWEEN_SWINGS, TimerMode::Repeating),
            },
            Position(here),
            Velocity(Vec2::ZERO),
            Energy {
                current: 120,
                max: 1200,
            },
            Breath::default(),
        ));
        for _ in 0..(BETWEEN_SWINGS * f32::from(mmorpg_net::TICK_HZ) * 2.0) as usize {
            tick(&mut app);
        }
        assert!(
            app.world().resource::<Ground>().removed(tile),
            "the companion started the felling over"
        );
    }

    /// An axe costs a companion what it costs its owner, blow for blow, and a
    /// pick and a flower cost nobody anything.
    #[test]
    fn a_companion_pays_for_the_axe_and_nothing_else() {
        let (after, blows) = a_second_at(Deed::Chop, 1200);
        assert!(blows > 0, "no blow landed");
        assert_eq!(after, 1200 - blows as u16 * mmorpg_net::dim2::AXE_COST);

        let (after, blows) = a_second_at(Deed::Mine, 1200);
        assert!(blows > 0);
        assert_eq!(after, 1200, "a pick cost breath");
    }

    /// Short of a blow, it does not throw one.
    #[test]
    fn a_winded_companion_does_not_swing_the_axe() {
        let short = mmorpg_net::dim2::AXE_COST - 1;
        let (_, blows) = a_second_at(Deed::Chop, short);
        assert_eq!(blows, 0, "it felled on an empty pool");
    }

    /// The foot of a cliff and a spot on the plateau above it, back from the
    /// edge far enough that nothing is in reach from below -- the wall
    /// `rareicon_world::route`'s own test climbs.
    fn below_and_above() -> (Vec2, Vec2) {
        let wall = Vec2::new(-2776.0, 6392.0);
        let below = Vec2::new(wall.x, wall.y - 7.0 * TILE_SIZE as f32);
        let above = Vec2::new(wall.x, wall.y + 5.0 * TILE_SIZE as f32);
        assert!(rareicon_world::walkable(world_to_tile(above)));
        assert_ne!(
            rareicon_world::height(world_to_tile(below)),
            rareicon_world::height(world_to_tile(above)),
            "the two are on one level, so there is no cliff between them"
        );
        (below, above)
    }

    /// The most ticks in a row a walker spent with a velocity and no nearer
    /// `goal` than it had already been, which the client draws as running on
    /// the spot. Nearness rather than movement: a body stepping into a wall
    /// and being brought back out of it moves every tick.
    fn ran_on_the_spot(app: &mut App, who: Entity, goal: Vec2, ticks: u32) -> u32 {
        let (mut worst, mut run) = (0, 0);
        let mut best = f32::INFINITY;
        for _ in 0..ticks {
            app.world_mut().run_schedule(FixedFirst);
            tick(app);
            let away = app.world().get::<Position>(who).unwrap().0.distance(goal);
            let going = app.world().get::<Velocity>(who).unwrap().0 != Vec2::ZERO;
            run = match going && away >= best - 0.05 {
                true => run + 1,
                false => 0,
            };
            best = best.min(away);
            worst = worst.max(run);
        }
        worst
    }

    /// A job on the plateau above a companion. With nothing but the straight
    /// line it walked into the cliff, `movement` brought it back down, and it
    /// ran at the foot of the rock for as long as the job was there.
    #[test]
    fn a_job_up_a_cliff_is_not_run_at_on_the_spot() {
        let (below, above) = below_and_above();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Ground>()
            .init_resource::<crate::hours::Hours>()
            .init_resource::<crate::notches::Notches>()
            .init_resource::<crate::cracks::Cracks>()
            .add_message::<crate::payout::Reaped>()
            .add_message::<crate::tools::Struck>()
            .init_resource::<crate::payout::Ledger>()
            .add_plugins((crate::route::RoutePlugin, crate::navigate::NavPlugin))
            .add_systems(
                FixedUpdate,
                (work, crate::movement::come_down_walls)
                    .chain()
                    .in_set(crate::navigate::NavSet::Decide),
            );
        let who = app
            .world_mut()
            .spawn((
                Labouring {
                    tile: world_to_tile(above),
                    at: above,
                    deed: Deed::Harvest,
                    left: 1,
                    next: Timer::from_seconds(BETWEEN_SWINGS, TimerMode::Repeating),
                },
                Position(below),
                Velocity(Vec2::ZERO),
            ))
            .id();

        let worst = ran_on_the_spot(&mut app, who, above, 20 * u32::from(mmorpg_net::TICK_HZ));
        assert!(
            worst <= crate::route::STALLS_AFTER + 1,
            "ran on the spot for {worst} ticks"
        );
        // And not by giving up: there is a way up, and it was walked.
        assert!(
            app.world()
                .resource::<Ground>()
                .removed(world_to_tile(above)),
            "the job on the plateau was never reached"
        );
    }

    /// Held where it stands -- boxed in, or up against a wall with no way
    /// round -- a companion lets the job go within a second or so of each try,
    /// stands, and does not walk straight back at the same thing.
    #[test]
    fn a_job_that_cannot_be_reached_is_let_go_and_left_alone() {
        let (_, at) = a_flower();
        let mut app = arena();
        let who = party(&mut app, at, &[at + Vec2::new(40.0, 0.0)])[0];

        let taken = |app: &App| {
            app.world()
                .get::<Labouring>(who)
                .map(|job| (job.tile, job.at))
        };
        for _ in 0..u32::from(mmorpg_net::TICK_HZ) {
            tick(&mut app);
            if taken(&app).is_some() {
                break;
            }
        }
        let (tile, stands) = taken(&app).expect("it never took anything on");
        // Out of reach of it, and kept there.
        let start = stands + Vec2::new(80.0, 0.0);
        let taken = |app: &App| taken(app).map(|(tile, _)| tile);

        let mut dropped = None;
        // A stall, and another once the route has been tried again.
        let lets_go = 2 * crate::route::STALLS_AFTER + 1;
        for tick_at in 0..2 * lets_go {
            app.world_mut().get_mut::<Position>(who).unwrap().0 = start;
            tick(&mut app);
            if taken(&app) != Some(tile) {
                dropped = Some(tick_at);
                break;
            }
        }
        let dropped = dropped.expect("it went on walking at a job it could not reach");
        assert!(dropped <= lets_go);
        assert_eq!(
            app.world().get::<Velocity>(who).unwrap().0,
            Vec2::ZERO,
            "let go, but still running"
        );

        for _ in 0..3 * u32::from(mmorpg_net::TICK_HZ) {
            app.world_mut().get_mut::<Position>(who).unwrap().0 = start;
            tick(&mut app);
            assert_ne!(taken(&app), Some(tile), "straight back at the same flower");
        }
        assert!(
            !app.world().resource::<Ground>().removed(tile),
            "the flower it could not reach was picked anyway"
        );
    }

    /// A flower a villager's job is set to is left to them.
    #[test]
    fn a_companion_leaves_a_villagers_work_to_them() {
        let (tile, at) = a_flower();
        let mut app = arena();
        app.world_mut().spawn(crate::job::Job::new(
            crate::job::JobKind::Sow { field: tile },
            Deed::Harvest,
            vec![(tile, at)],
            1,
            40.0,
        ));
        let who = party(&mut app, at, &[at + Vec2::new(40.0, 0.0)])[0];
        for _ in 0..2 * u32::from(mmorpg_net::TICK_HZ) {
            tick(&mut app);
            assert_ne!(
                app.world().get::<Labouring>(who).map(Labouring::tile),
                Some(tile),
                "it took the villager's flower"
            );
        }
    }

    /// A companion's stone pays whoever it follows, as their own swing would,
    /// and leaves no count behind it.
    #[test]
    fn a_companions_stone_pays_its_owner() {
        let tile = (-200..200)
            .flat_map(|y| (-200..200).map(move |x| IVec2::new(x, y)))
            .find(|tile| rareicon_world::props::stone_node(*tile) == Some("boulder"))
            .expect("no boulder");
        let job = middle_of(tile);

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Ground>()
            .init_resource::<crate::hours::Hours>()
            .init_resource::<crate::notches::Notches>()
            .init_resource::<crate::cracks::Cracks>()
            .add_message::<crate::payout::Reaped>()
            .add_message::<crate::tools::Struck>()
            .init_resource::<crate::payout::Ledger>()
            .init_resource::<crate::route::Routes>()
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(FixedUpdate, work.in_set(crate::navigate::NavSet::Decide));
        let link = app.world_mut().spawn_empty().id();
        app.world_mut().spawn((
            ControlledBy {
                owner: link,
                lifetime: default(),
            },
            Position(job + Vec2::new(Deed::Mine.reach(), 0.0)),
            Velocity(Vec2::ZERO),
            Labouring {
                tile,
                at: job,
                deed: Deed::Mine,
                left: BLOWS_TO_BREAK,
                next: Timer::from_seconds(BETWEEN_SWINGS, TimerMode::Repeating),
            },
        ));

        for _ in 0..(BETWEEN_SWINGS * (BLOWS_TO_BREAK + 1) as f32 * 30.0) as usize {
            tick(&mut app);
        }

        assert!(
            app.world().resource::<Ground>().removed(tile),
            "the stone stands"
        );
        let messages = app.world().resource::<Messages<crate::payout::Reaped>>();
        let paid: Vec<_> = messages.get_cursor().read(messages).cloned().collect();
        assert_eq!(paid.len(), 1, "paid {paid:?}");
        assert_eq!(
            (paid[0].link, &paid[0].earned),
            (link, &crate::payout::Earned::Node("boulder"))
        );
        assert_eq!(
            app.world().resource::<crate::cracks::Cracks>().struck(tile),
            0
        );
    }

    /// The whole point: a companion walks to a flower and the world loses it.
    #[test]
    fn a_companion_picks_what_its_owner_walked_past() {
        let (tile, at) = a_flower();
        let mut app = arena();
        let who = party(&mut app, at, &[at + Vec2::new(40.0, 0.0)])[0];

        // Long enough to look, walk a few tiles and swing once.
        for _ in 0..200 {
            tick(&mut app);
            if app.world().resource::<Ground>().removed(tile) {
                break;
            }
        }

        assert!(
            app.world().resource::<Ground>().removed(tile),
            "the flower is still there"
        );
        assert!(
            app.world().get::<Labouring>(who).is_none(),
            "still working on a thing that is gone"
        );
    }

    /// The owner predicts the walk to the job and has to stop it where this
    /// end does, so where that is goes out with the job and comes off with it.
    #[test]
    fn a_job_is_walked_to_by_an_errand_its_owner_can_see() {
        let (_, at) = a_flower();
        let mut app = arena();
        app.add_observer(errand_ends_with_the_job);
        let who = party(&mut app, at, &[at + Vec2::new(40.0, 0.0)])[0];

        let mut took = None;
        for _ in 0..200 {
            tick(&mut app);
            if let (Some(job), Some(errand)) = (
                app.world().get::<Labouring>(who),
                app.world().get::<Errand>(who),
            ) {
                took = Some((job.tile, job.at, job.deed.reach(), *errand));
            }
            if took.is_some_and(|(tile, ..)| app.world().resource::<Ground>().removed(tile)) {
                break;
            }
        }

        let (_, stands, reach, errand) = took.expect("it never took a job on");
        assert_eq!(
            errand,
            Errand { at: stands, reach },
            "the walk to the job went out without where it stops"
        );
        assert!(
            app.world().get::<Errand>(who).is_none(),
            "an errand outlived the job it was for"
        );
    }

    /// The owner carries a companion forward clear of every stone, so this end
    /// walking it through one was the two parting company for the whole walk.
    #[test]
    fn a_companion_does_not_walk_through_a_stone_to_its_job() {
        use rareicon_world::props::{inside_foot, stone_feet_near, stone_foot};

        let mut alone = None;
        let mut nearby = Vec::new();
        'look: for y in -60..60 {
            for x in -60..60 {
                let Some((stands, half)) = stone_foot(IVec2::new(x, y)) else {
                    continue;
                };
                stone_feet_near(stands, 80.0, &mut nearby);
                if nearby.len() == 1 {
                    alone = Some((stands, half));
                    break 'look;
                }
            }
        }
        let (stands, half) = alone.expect("no lone stone in four thousand tiles");

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Ground>()
            .init_resource::<crate::hours::Hours>()
            .init_resource::<crate::notches::Notches>()
            .init_resource::<crate::cracks::Cracks>()
            .add_message::<crate::payout::Reaped>()
            .add_message::<crate::tools::Struck>()
            .init_resource::<crate::payout::Ledger>()
            .init_resource::<crate::route::Routes>()
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(FixedUpdate, work.in_set(crate::navigate::NavSet::Decide));
        // West of the stone, with its work east of it: the line runs through.
        let job = stands + Vec2::new(70.0, 0.0);
        let who = app
            .world_mut()
            .spawn((
                Position(stands - Vec2::new(60.0, 0.0)),
                Velocity(Vec2::ZERO),
                Labouring {
                    tile: world_to_tile(job),
                    at: job,
                    deed: Deed::Harvest,
                    left: 1,
                    next: Timer::from_seconds(BETWEEN_SWINGS, TimerMode::Repeating),
                },
            ))
            .id();

        for _ in 0..300 {
            tick(&mut app);
            let Some(at) = app.world().get::<Position>(who).map(|at| at.0) else {
                break;
            };
            // A hair inside FEET: `clear_of_stone` leaves a body exactly on the
            // edge, and exactly is not a float.
            assert!(
                !inside_foot(half, at - stands, FEET - 0.01),
                "walked into the stone at {stands}, standing at {at}"
            );
            if app.world().get::<Labouring>(who).is_none() {
                break;
            }
        }
        // Kept out of the stone and not round it, it presses on the near side
        // until it gives the job up.
        assert!(
            app.world().resource::<Ground>().removed(world_to_tile(job)),
            "it was kept out of the stone and never got round it"
        );
    }

    /// Two bodies converging on one flower is the bug the claim exists for:
    /// both would walk there and one would find nothing.
    #[test]
    fn two_companions_do_not_take_the_same_thing() {
        let (_, at) = a_flower();
        let mut app = arena();
        let both = party(
            &mut app,
            at,
            &[at + Vec2::new(40.0, 0.0), at + Vec2::new(-40.0, 0.0)],
        );
        for _ in 0..20 {
            tick(&mut app);
        }

        let claims: Vec<IVec2> = both
            .iter()
            .filter_map(|who| app.world().get::<Labouring>(*who).map(|job| job.tile))
            .collect();
        assert_eq!(claims.len(), 2, "somebody found nothing to do in a meadow");
        assert_ne!(claims[0], claims[1], "both claimed one tile");
    }

    /// A party that chased every stone it passed would string out across the
    /// map, so a job is dropped when its owner walks off.
    #[test]
    fn a_companion_comes_back_when_its_owner_goes() {
        let (_, at) = a_flower();
        let mut app = arena();
        let who = party(&mut app, at, &[at + Vec2::new(40.0, 0.0)])[0];
        // An idle body looks every LOOKS_EVERY rather than every tick.
        for _ in 0..20 {
            tick(&mut app);
        }
        assert!(app.world().get::<Labouring>(who).is_some(), "found no work");

        let leader = app
            .world_mut()
            .query_filtered::<Entity, With<Driven>>()
            .iter(app.world())
            .next()
            .unwrap();
        app.world_mut().get_mut::<Position>(leader).unwrap().0 = at + Vec2::splat(4000.0);
        tick(&mut app);

        assert!(
            app.world().get::<Labouring>(who).is_none(),
            "still working a field its owner has left"
        );
    }

    /// An old tree is most of a minute's work and a flower is one pull. Pacing
    /// them the same would have a party strip a wood in seconds.
    #[test]
    fn a_tree_is_more_work_than_a_flower() {
        use rareicon_world::props::Stage;

        let now = rareicon_world::WorldTime::default();
        let ground = Ground::default();
        // A grown one: a seedling comes up in one pull, like a flower.
        let cell = (-40..40)
            .flat_map(|y| (-40..40).map(move |x| IVec2::new(x, y)))
            .find(|cell| {
                let trunk = trunk_tile(*cell);
                standing_at(*cell, now, ground.removed_on(trunk), ground.grown(trunk))
                    .is_some_and(|drawing| stage_of(drawing) == Stage::Mature)
            })
            .expect("no grown tree in six thousand cells");
        let trunk = world_to_tile(roots_at(cell));
        assert!(
            blows_for(Deed::Chop, trunk, 0, now, &ground)
                > blows_for(Deed::Harvest, trunk, 0, now, &ground)
        );
        assert!(
            blows_for(Deed::Mine, trunk, 0, now, &ground)
                > blows_for(Deed::Harvest, trunk, 0, now, &ground)
        );
    }

    /// Feeding a tree is the server moving it along its own curve, so the work
    /// it takes has to move with it. A client that drew a fed tree the server
    /// still priced as a sapling would be two ends looking at two trees.
    #[test]
    fn a_fed_tree_is_more_work_than_it_was() {
        // A young one, so there is room above it to grow into.
        let now = rareicon_world::WorldTime::default();
        let mut ground = Ground::default();
        let cell = (-40..40)
            .flat_map(|y| (-40..40).map(move |x| IVec2::new(x, y)))
            .find(|cell| {
                rareicon_world::props::standing_at(*cell, now, None, 0.0).is_some_and(|drawing| {
                    rareicon_world::props::stage_of(drawing) < rareicon_world::props::Stage::Young
                })
            })
            .expect("no young tree in six thousand cells");
        let trunk = world_to_tile(roots_at(cell));

        let before = blows_for(Deed::Chop, trunk, 0, now, &ground);
        crate::ground::feed(&mut ground, trunk, 40.0);
        let after = blows_for(Deed::Chop, trunk, 0, now, &ground);
        assert!(
            after > before,
            "fed, it went from {before} blows to {after}"
        );

        // And the bonus is let go of once it can do nothing more.
        ground.sweep_fed(|tile, days, went| {
            rareicon_world::props::done_growing(tile, now, days, went)
        });
        assert_eq!(ground.grown(trunk), 0.0, "a spent feeding was kept");
    }
}

#[cfg(test)]
mod fights {
    use super::*;
    use crate::combat::Landed;
    use crate::conduct::act::blow_of;
    use mmorpg_net::Health;
    use mmorpg_net::dim2::{Beast, Creature, Gnashed, RUN_SPEED, SWING_COST};
    use rareicon_world::items::{Garb, Wardrobe};
    use rareicon_world::sheet::{GUARD_EVERY, GUARD_REACH};

    /// Long enough for a body to ask who is near, hear, and act on it.
    fn heed(app: &mut App) {
        for _ in 0..3 {
            tick(app);
        }
    }

    /// Whether `who` is set on a fight.
    fn fighting(app: &App, who: Entity) -> bool {
        app.world()
            .get::<Conduct>(who)
            .is_some_and(|conduct| matches!(conduct.goal, Goal::Fight(_)))
    }

    fn arena() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Ground>()
            .init_resource::<crate::hours::Hours>()
            .init_resource::<crate::notches::Notches>()
            .init_resource::<crate::cracks::Cracks>()
            .add_message::<crate::payout::Reaped>()
            .add_message::<crate::tools::Struck>()
            .init_resource::<crate::payout::Ledger>()
            .init_resource::<crate::route::Routes>()
            .add_message::<Landed>()
            .add_systems(
                FixedUpdate,
                (
                    mmorpg_net::dim2::unplant,
                    keep_watch,
                    stand_to,
                    crate::conduct::menaces,
                    crate::conduct::decide,
                    crate::conduct::act::act,
                    crate::combat::recover,
                    crate::combat::land,
                )
                    .chain()
                    .after(crate::near::NearSet)
                    .in_set(crate::navigate::NavSet::Decide),
            )
            .add_plugins((crate::near::NearPlugin, crate::navigate::NavPlugin))
            .init_resource::<crate::conduct::Menaces>()
            .add_observer(arm_a_companion)
            .add_observer(mmorpg_net::dim2::mark_beast);
        app.world_mut().resource_mut::<crate::near::Near>().waits = true;
        app
    }

    /// The fight and the work together, as the plugin runs them.
    fn whole() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Ground>()
            .init_resource::<crate::hours::Hours>()
            .init_resource::<crate::notches::Notches>()
            .init_resource::<crate::cracks::Cracks>()
            .add_message::<crate::payout::Reaped>()
            .add_message::<crate::tools::Struck>()
            .init_resource::<crate::payout::Ledger>()
            .init_resource::<crate::route::Routes>()
            .add_message::<Landed>()
            .add_systems(
                FixedUpdate,
                (
                    mmorpg_net::dim2::unplant,
                    keep_watch,
                    stand_to,
                    crate::conduct::menaces,
                    crate::conduct::decide,
                    crate::conduct::act::act,
                    give_up,
                    look_for_work,
                    work,
                    crate::combat::recover,
                    crate::combat::land,
                )
                    .chain()
                    .after(crate::near::NearSet)
                    .in_set(crate::navigate::NavSet::Decide),
            )
            .add_plugins((crate::near::NearPlugin, crate::navigate::NavPlugin))
            .init_resource::<crate::conduct::Menaces>()
            .add_observer(arm_a_companion)
            .add_observer(mmorpg_net::dim2::mark_beast);
        app.world_mut().resource_mut::<crate::near::Near>().waits = true;
        app
    }

    /// A job stood at, so `work` swings at it the moment it may.
    fn at_work(app: &mut App, who: Entity) {
        let at = app.world().get::<Position>(who).unwrap().0;
        app.world_mut().entity_mut(who).insert(Labouring {
            tile: world_to_tile(at),
            at,
            deed: Deed::Harvest,
            left: 99,
            next: Timer::from_seconds(BETWEEN_SWINGS, TimerMode::Repeating),
        });
    }

    fn tick(app: &mut App) {
        app.world_mut().resource_mut::<Time<Fixed>>().advance_by(
            std::time::Duration::from_secs_f32(1.0 / f32::from(mmorpg_net::TICK_HZ)),
        );
        app.world_mut().run_schedule(FixedUpdate);
        app.world_mut().flush();
    }

    fn beast(app: &mut App, kind: Creature, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                Beast::grown(kind, 0, world_to_tile(at), 0),
                Position(at),
                Health::full(240),
            ))
            .id()
    }

    /// An aggressive companion, which is the one that goes after a fight.
    fn party(app: &mut App, leader: Vec2, follower: Vec2) -> Entity {
        let who = defender(app, leader, follower);
        app.world_mut().entity_mut(who).insert(Stance::Aggressive);
        who
    }

    fn defender(app: &mut App, leader: Vec2, follower: Vec2) -> Entity {
        app.world_mut().spawn((
            mmorpg_net::PlayerId(1),
            Position(leader),
            Velocity(Vec2::ZERO),
            Driven,
        ));
        app.world_mut()
            .spawn((
                Companion {
                    owner: mmorpg_net::PlayerId(1),
                    slot: 1,
                },
                Position(follower),
                Velocity(Vec2::ZERO),
                Stance::Defensive,
            ))
            .id()
    }

    /// One aboard a ship never goes for a slime on the ground beside the
    /// ship, however near; on the ground it would.
    #[test]
    fn nobody_aboard_picks_a_fight_with_the_ground() {
        for (on, fights) in [
            (rareicon_world::structures::Storey::ABOARD, false),
            (rareicon_world::structures::Storey::GROUND, true),
        ] {
            let mut app = arena();
            let here = Vec2::new(200.0, 200.0);
            beast(
                &mut app,
                Creature::Slime,
                here + Vec2::new(GUARD_REACH * 2.0, 0.0),
            );
            let who = defender(&mut app, here, here);
            app.world_mut()
                .entity_mut(who)
                .insert((Stance::Aggressive, on));
            for _ in 0..u32::from(mmorpg_net::TICK_HZ) {
                tick(&mut app);
            }
            let fought = fighting(&app, who) || app.world().get::<Position>(who).unwrap().0 != here;
            assert_eq!(fought, fights, "{on:?}");
        }
    }

    /// A defender strikes what comes within arm's reach, from where it
    /// stands, and leaves what is further off alone.
    #[test]
    fn a_defender_holds_its_place_and_strikes_what_comes_close() {
        for (off, struck) in [(GUARD_REACH / 2.0, true), (GUARD_REACH * 3.0, false)] {
            let mut app = arena();
            let here = Vec2::new(200.0, 200.0);
            let slime = beast(&mut app, Creature::Slime, here + Vec2::new(off, 0.0));
            let who = defender(&mut app, here, here);
            for _ in 0..u32::from(mmorpg_net::TICK_HZ) {
                tick(&mut app);
            }
            let hurt = app.world().get::<Health>(slime).unwrap().current < 240;
            assert_eq!(hurt, struck, "a slime {off} off");
            assert_eq!(
                app.world().get::<Position>(who).unwrap().0,
                here,
                "it left its place"
            );
        }
    }

    /// A charge is a run and costs what a run costs; with nothing left the
    /// companion walks in rather than sprinting on an empty pool.
    #[test]
    fn a_charge_is_paid_for_and_a_winded_one_is_a_walk() {
        for (left, runs) in [(1200, true), (mmorpg_net::dim2::SPRINT_FLOOR - 1, false)] {
            let mut app = arena();
            let here = Vec2::new(200.0, 200.0);
            beast(&mut app, Creature::Slime, here + Vec2::new(70.0, 0.0));
            let who = party(&mut app, here, here);
            app.world_mut().entity_mut(who).insert((
                Energy {
                    current: left,
                    max: 1200,
                },
                Breath::default(),
            ));

            for _ in 0..8 {
                tick(&mut app);
            }
            let pace = app.world().get::<Velocity>(who).unwrap().0.length();
            let now = app.world().get::<Energy>(who).unwrap().current;
            if runs {
                assert_eq!(pace, RUN_SPEED, "a charge with breath to spare");
                assert!(now < left, "the charge cost nothing");
            } else {
                assert_eq!(pace, WALK_SPEED, "it ran on an empty pool");
            }
        }
    }

    /// A companion's blow costs what a player's does, and is not thrown on
    /// less, at both ends.
    #[test]
    fn a_companions_swing_is_paid_for() {
        for (left, lands) in [(1200, true), (SWING_COST - 1, false)] {
            let mut app = arena();
            let here = Vec2::new(200.0, 200.0);
            let slime = beast(&mut app, Creature::Slime, here + Vec2::new(10.0, 0.0));
            let who = party(&mut app, here, here);
            app.world_mut().entity_mut(who).insert((
                Energy {
                    current: left,
                    // A pool that is short even when full: breath comes back
                    // well before a blow is due.
                    max: if lands { 1200 } else { left },
                },
                Breath::default(),
            ));

            // Up to the first blow and short of a second, read on the tick it
            // lands: standing still gives breath back straight after.
            let ticks = (GUARD_EVERY * 1.5 * f32::from(mmorpg_net::TICK_HZ)) as usize;
            let hurt = |app: &App| 240 - app.world().get::<Health>(slime).unwrap().current;
            for _ in 0..ticks {
                tick(&mut app);
                if hurt(&app) > 0 {
                    break;
                }
            }
            let hurt = hurt(&app);
            let now = app.world().get::<Energy>(who).unwrap().current;
            if lands {
                let slimy = *app.world().get::<Beast>(slime).unwrap();
                let blow = crate::combat::taken(blow_of(None, None), Some(&slimy));
                assert_eq!(hurt, blow, "one blow with breath to spare");
                // Less the tick of standing recovery that follows it.
                let breath = (mmorpg_net::dim2::STANDING_RECOVERY * 1200.0
                    / f32::from(mmorpg_net::TICK_HZ))
                .ceil() as u16;
                assert!(now + SWING_COST <= left + breath, "the blow cost nothing");
            } else {
                assert_eq!(hurt, 0, "it struck on an empty pool");
            }
        }
    }

    /// One body's first blow, as it lands on a slime with nothing in the way.
    fn first_blow(kit: Vec<Garb>, edge: Option<crate::combat::Sharpened>) -> u16 {
        let mut app = arena();
        let here = Vec2::new(200.0, 200.0);
        let slime = beast(&mut app, Creature::Slime, here + Vec2::new(10.0, 0.0));
        let who = party(&mut app, here, here);
        app.world_mut()
            .entity_mut(who)
            .insert(Wearing(Wardrobe::of(kit)));
        if let Some(edge) = edge {
            app.world_mut().entity_mut(who).insert(edge);
        }
        let ticks = (GUARD_EVERY * 1.5 * f32::from(mmorpg_net::TICK_HZ)) as usize;
        for _ in 0..ticks {
            tick(&mut app);
            let left = app.world().get::<Health>(slime).unwrap().current;
            if left < 240 {
                return 240 - left;
            }
        }
        panic!("the blow never landed");
    }

    /// A blade and a draught's edge do on a companion nobody steers exactly
    /// what they do on a player's swing.
    #[test]
    fn a_body_nobody_steers_lands_what_a_player_does_in_that_kit() {
        use mmorpg_net::Strike;
        use mmorpg_net::dim2::swing_damage_with;
        use rareicon_world::items::{Slot, garb_of, item};

        let iron = garb_of(item::IRON_SWORD).expect("worn");
        let wooden = garb_of(item::TRAINING_SWORD).expect("worn");
        let edged = Garb {
            mark: item::SIGIL_OF_THE_EDGE.0,
            ..iron
        };
        let draught = crate::combat::Sharpened {
            points: 2,
            lasts: 60.0,
        };
        let slimy = Beast::grown(Creature::Slime, 0, IVec2::ZERO, 0);
        let players = |armed, attack| {
            let strike = Strike {
                slot: 0,
                target: None,
                armed,
                toward: [0, 0],
            };
            crate::combat::taken(swing_damage_with(strike, attack), Some(&slimy))
        };
        assert_eq!(iron.slot, Slot::Sword);
        for (kit, edge, armed, attack) in [
            (vec![], None, false, 0),
            (vec![wooden], None, true, wooden.attack()),
            (vec![iron], None, true, iron.attack()),
            (vec![edged], None, true, edged.attack()),
            (vec![iron], Some(draught), true, iron.attack() + 2),
            // A fist has no edge to put on.
            (vec![], Some(draught), false, 0),
        ] {
            assert_eq!(
                first_blow(kit.clone(), edge),
                players(armed, attack),
                "{kit:?}"
            );
        }
        assert!(edged.attack() > iron.attack(), "an Edge that adds nothing");
        assert!(players(true, iron.attack()) > players(false, 0));
    }

    /// The whole point of the fauna moving to this end: a party can fight what
    /// the world grows, and everybody sees the same thing die.
    #[test]
    fn a_companion_kills_the_slime_its_owner_walked_into() {
        let mut app = arena();
        // Somewhere the walk in is not into a cliff, which a chase rightly
        // gives up on.
        let here = (0..64)
            .map(|row| Vec2::new(200.0, 200.0 + row as f32 * 16.0))
            .find(|here| {
                !rareicon_world::route::blocked(
                    *here,
                    *here + Vec2::new(60.0, 0.0),
                    &rareicon_world::route::Unknown,
                )
            })
            .expect("no open ground to fight on");
        let slime = beast(&mut app, Creature::Slime, here + Vec2::new(60.0, 0.0));
        party(&mut app, here, here + Vec2::new(30.0, 0.0));

        for _ in 0..400 {
            tick(&mut app);
            if app.world().get::<Health>(slime).unwrap().current == 0 {
                break;
            }
        }
        assert_eq!(
            app.world().get::<Health>(slime).unwrap().current,
            0,
            "the slime is still standing"
        );
    }

    /// Only the one that fights back. A party set on a sitting turtle is a
    /// party that never stops killing the scenery.
    #[test]
    fn nothing_that_sits_still_is_picked_on() {
        for kind in [Creature::Turtle, Creature::Bird, Creature::Worm] {
            let mut app = arena();
            let here = Vec2::new(200.0, 200.0);
            beast(&mut app, kind, here + Vec2::new(60.0, 0.0));
            let who = party(&mut app, here, here + Vec2::new(30.0, 0.0));

            for _ in 0..20 {
                tick(&mut app);
            }
            assert!(!fighting(&app, who), "a companion went for a {kind:?}");
        }
    }

    /// A slime on a companion out at its work is fought, however far that
    /// work is from the line.
    #[test]
    fn a_slime_on_a_companion_at_work_is_fought_there() {
        let mut app = whole();
        let here = Vec2::new(200.0, 200.0);
        let out = here + Vec2::new(rareicon_world::stance::party().joins_in + 60.0, 0.0);
        let who = party(&mut app, here, out);
        at_work(&mut app, who);
        let slime = beast(&mut app, Creature::Slime, out + Vec2::new(10.0, 0.0));
        // Set on it, as a slime that strikes first is the moment it sees it:
        // a body with health to lose.
        app.world_mut()
            .entity_mut(who)
            .insert(mmorpg_net::Health::full(100));
        let fighter = rareicon_world::sheet::NpcId::of(rareicon_world::sheet::SLIMES[0])
            .fighter()
            .unwrap();
        let home = app.world().get::<Position>(slime).unwrap().0;
        app.world_mut().entity_mut(slime).insert(Conduct {
            goal: Goal::Fight(who),
            ..Conduct::wild(&fighter, home)
        });

        heed(&mut app);
        assert!(fighting(&app, who), "it worked on with a slime on it");
        assert!(app.world().get::<Labouring>(who).is_none());
        for _ in 0..u32::from(mmorpg_net::TICK_HZ) {
            tick(&mut app);
        }
        assert!(
            app.world().get::<Health>(slime).unwrap().current < 240,
            "it never struck"
        );
    }

    /// Work waits on the fight having been over a while, so a foe that steps
    /// past the leash and back is fought from the line rather than from a walk
    /// between it and a flower.
    #[test]
    fn work_is_taken_up_again_only_once_the_fight_has_been_over_a_while() {
        let mut app = whole();
        let here = (-200..200)
            .flat_map(|y| (-200..200).map(move |x| IVec2::new(x, y)))
            .find(|tile| has_plant(*tile))
            .map(middle_of)
            .expect("no plant in a hundred and sixty thousand tiles");
        let who = party(&mut app, here, here);
        let slime = beast(&mut app, Creature::Slime, here + Vec2::new(10.0, 0.0));
        heed(&mut app);
        assert!(fighting(&app, who), "found no fight");

        app.world_mut().get_mut::<Position>(slime).unwrap().0 = here + Vec2::splat(4000.0);
        tick(&mut app);
        assert!(!fighting(&app, who), "still fighting");
        let ticks = |seconds: f32| (seconds * f32::from(mmorpg_net::TICK_HZ)) as usize;
        for _ in 0..ticks(rareicon_world::stance::party().stands_down * 0.8) {
            tick(&mut app);
            assert!(
                app.world().get::<Labouring>(who).is_none(),
                "back at work the moment the fight ended"
            );
        }
        for _ in 0..ticks(rareicon_world::stance::party().stands_down) {
            tick(&mut app);
        }
        assert!(
            app.world().get::<Labouring>(who).is_some(),
            "it never went back to work"
        );
    }

    /// A defender at work puts the work down for as long as something is on
    /// it.
    #[test]
    fn a_defender_at_work_stops_working_to_strike() {
        let mut app = whole();
        let here = Vec2::new(200.0, 200.0);
        let who = defender(&mut app, here, here);
        at_work(&mut app, who);
        let slime = beast(&mut app, Creature::Slime, here + Vec2::new(10.0, 0.0));

        for _ in 0..u32::from(mmorpg_net::TICK_HZ) * 2 {
            tick(&mut app);
            assert!(
                app.world().get::<Toiling>(who).is_none(),
                "it went on working with a slime on it"
            );
        }
        assert_eq!(app.world().get::<Labouring>(who).unwrap().left, 99);
        assert!(app.world().get::<Health>(slime).unwrap().current < 240);
    }

    /// Every blow a companion throws is counted where a client can see it,
    /// whichever way it fights. A blow was a `Landed` and nothing else, so it
    /// took health off a slime on every screen while the body stood still.
    #[test]
    fn a_companions_blow_is_counted_for_every_screen() {
        for stance in [Stance::Aggressive, Stance::Defensive] {
            let mut app = arena();
            let here = Vec2::new(200.0, 200.0);
            let slime = beast(&mut app, Creature::Slime, here + Vec2::new(10.0, 0.0));
            let who = defender(&mut app, here, here);
            app.world_mut()
                .entity_mut(who)
                .insert((stance, Gnashed::default()));

            let ticks = (GUARD_EVERY * 2.5 * f32::from(mmorpg_net::TICK_HZ)) as usize;
            for _ in 0..ticks {
                tick(&mut app);
            }
            assert!(
                app.world().get::<Health>(slime).unwrap().current < 240,
                "{stance:?}: nothing landed"
            );
            let gnashed = *app.world().get::<Gnashed>(who).unwrap();
            assert!(gnashed.count >= 2, "{stance:?}: a blow nobody was shown");
            let toward = (app.world().get::<Position>(slime).unwrap().0
                - app.world().get::<Position>(who).unwrap().0)
                .normalize();
            assert!(
                gnashed.toward.dot(toward) > 0.9,
                "{stance:?}: swung {:?} at a slime {toward:?} of it",
                gnashed.toward
            );
        }
    }

    /// A fight is given up when its owner leaves, or a party strings out
    /// across the map after whatever it last saw.
    #[test]
    fn a_fight_is_dropped_when_its_owner_goes() {
        let mut app = arena();
        let here = Vec2::new(200.0, 200.0);
        beast(&mut app, Creature::Slime, here + Vec2::new(60.0, 0.0));
        let who = party(&mut app, here, here + Vec2::new(30.0, 0.0));
        heed(&mut app);
        assert!(fighting(&app, who), "found no fight");

        let leader = app
            .world_mut()
            .query_filtered::<Entity, With<Driven>>()
            .iter(app.world())
            .next()
            .unwrap();
        app.world_mut().get_mut::<Position>(leader).unwrap().0 = here + Vec2::splat(4000.0);
        tick(&mut app);
        assert!(!fighting(&app, who), "still fighting");
    }
}
