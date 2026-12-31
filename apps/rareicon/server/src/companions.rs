//! The two who walk behind you, the server's because everybody sees them.
//!
//! Whoever is [`Driven`] leads, and the rest close up behind. Every body of a
//! party is predicted for its owner from when it is raised: moving prediction
//! at a swap would change the entity being rolled back under the camera and
//! the keys. The client puts those nobody drives on its interpolation
//! timeline itself -- see `net::party` -- as it cannot run `heel`.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lightyear::input::native::prelude::ActionState;
use lightyear::prelude::*;
use mmorpg_net::dim2::{
    Breath, Companion, Driven, FEET, HOLDS_STATION, LEAVES_STATION, OWN_BODY, PlayerInput,
    Position, RUN_SPEED, STILL_A_WALK, SetStance, Soldier, Stance, Storey, TakeOver, Velocity,
    WALK_SPEED, breathe_at, breathing, station, tick_of,
};
use mmorpg_net::{Energy, Health, PlayerId, PlayerName};

use crate::route::Headway;
use crate::session::Home;
use crate::sight::{Parish, Standing, cell_of};

/// Who walks behind you, as a slot in the line and the look they wear:
/// `actor::party::COMPANIONS`' Wren and Ash.
const PARTY: [(u8, u8); 2] = [(1, 1), (2, 4)];

/// What a companion may be called, drawn off the owner's own name.
const NAMES: [&str; 16] = [
    "Wren", "Ash", "Bryn", "Cass", "Dell", "Esk", "Fen", "Gale", "Hale", "Ivy", "Jory", "Kip",
    "Lark", "Mabon", "Nell", "Orin",
];

/// Which name the companion in `slot` of `owner`'s party goes by. Derived, so
/// a player who comes back finds the same two; consecutive, so no two of a
/// party share one.
fn named(owner: &str, slot: u8) -> &'static str {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x1000_0000_01b3;

    // FNV-1a, not `DefaultHasher`, for the reason `wardrobe_of` gives: its
    // output may change between std releases and would rename everybody's
    // party on a toolchain bump.
    let mut hash = OFFSET;
    for byte in owner.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    let start = (hash % NAMES.len() as u64) as usize;
    NAMES[(start + slot as usize) % NAMES.len()]
}

/// World pixels per second: above a run, so a companion closes the gap on an
/// owner sprinting.
const PACE: f32 = RUN_SPEED * 1.1;

/// How much of the gap to its place a follower closes in a second: at a flat
/// [`PACE`] it sprints onto its place, stops and sprints again.
const CLOSING: f32 = 4.0;

/// The slowest a follower goes while it is going at all, so the last few pixels
/// onto its place are a step rather than a creep.
const DAWDLE: f32 = WALK_SPEED * 0.5;

/// How much faster than its owner a follower may go to close a gap. Past
/// [`FALLEN_BEHIND`] it is let out towards flat out; short of it, a stone that held
/// it for a moment was a sprint to catch up, and a sprint behind a walk is a
/// run, a stop and a run again.
const CATCHES_UP: f32 = 1.15;

/// World pixels behind its place before a follower stops keeping its owner's
/// pace and starts to run.
const FALLEN_BEHIND: f32 = rareicon_world::TILE_SIZE as f32 * 3.0;

const _: () = assert!(STILL_A_WALK == WALK_SPEED * CATCHES_UP);

/// What a companion has to lose: the adventurer's, because offline a
/// companion is a player's body with someone else at the keys.
pub(crate) static COMPANION_HEALTH: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| {
    (rareicon_world::sheet::PLAYER.max_hp as u32 * rareicon_world::sheet::SCALE) as u16
});

/// No party is raised: a world for one body alone, as Adventure is.
#[derive(Resource, Debug)]
pub struct Unaccompanied;

pub struct CompanionPlugin;

impl Plugin for CompanionPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                enlist.run_if(not(resource_exists::<Unaccompanied>)),
                crown,
                hear_takeovers,
                hear_stances,
                homing,
                disband,
            )
                .chain(),
        )
        // With the rest of the walking, on the tick lightyear ships: a
        // position a client interpolates between has to change on the
        // clock it is interpolating against.
        .add_systems(FixedUpdate, heel.in_set(crate::navigate::NavSet::Decide));
    }
}

/// Gives a character its party the first time it is seen without one, counted
/// off the companions themselves.
pub(crate) fn enlist(
    mut commands: Commands,
    characters: Query<(
        &PlayerId,
        &PlayerName,
        &Position,
        &ControlledBy,
        &PredictionTarget,
    )>,
    already: Query<&Companion>,
    peers: Query<&RemoteId>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
) {
    let mut walking: HashMap<u64, Vec<u8>> = HashMap::default();
    for companion in already.iter() {
        walking
            .entry(companion.owner.0)
            .or_default()
            .push(companion.slot);
    }

    for (who, owner, at, control, predicted) in characters.iter() {
        // Whose screen this is predicted on. A character whose link has gone
        // is one `session` is about to take away; raising a party for it would
        // be two bodies nobody is coming back for.
        let Ok(RemoteId(peer)) = peers.get(control.owner) else {
            continue;
        };
        let peer = *peer;
        let theirs = walking.entry(who.0).or_default();
        for (slot, outfit) in PARTY {
            if theirs.contains(&slot) {
                continue;
            }
            theirs.push(slot);

            let place = station(at.0, slot);
            let cell = cell_of(place);
            let room = parish.room(cell, &mut allocator);
            commands.spawn((
                Companion { owner: *who, slot },
                // The server's number for what they look like, and its name
                // for who they are, so everybody sees the same person.
                mmorpg_net::Outfit(outfit),
                PlayerName(named(&owner.0, slot).to_string()),
                Position(place),
                (Velocity(Vec2::ZERO), Storey::GROUND),
                // Real bodies, which is what makes them worth defending and
                // possible to lose. `session::fall` and `rise` are written
                // against anything with health and a name, so a companion
                // falls and gets up by the same rule a player does.
                Health::full(*COMPANION_HEALTH),
                (
                    mmorpg_net::dim2::Stance::default(),
                    // From nought, so a client that sees it arrive plays every
                    // swing after rather than one it was never shown.
                    mmorpg_net::dim2::Gnashed::default(),
                ),
                Home(place),
                // Predicted by its owner and controlled by their link from the
                // moment it is raised, so taking it over later moves one
                // marker rather than re-pointing replication at a body the
                // client is already drawing.
                ActionState::<PlayerInput>::default(),
                *control,
                predicted.clone(),
                // Everybody, and then the rooms take most of them back out
                // again -- see `sight`.
                Replicate::to_clients(NetworkTarget::All),
                Standing(cell),
                Rooms::single(room),
                // Interpolated by everybody it is not predicted for. Both
                // at once is a body smoothed toward a position its own
                // prediction is already deciding.
                InterpolationTarget::to_clients(NetworkTarget::AllExceptSingle(peer)),
            ));
        }
    }
}

/// Whose party this body is in, and its own place in it.
///
/// A character answers for the slot it joined as; a companion for its own. A
/// body that is neither is not in anybody's line.
pub(crate) fn kin(companion: Option<&Companion>, id: Option<&PlayerId>) -> Option<(u64, u8)> {
    match (companion, id) {
        (Some(companion), _) => Some((companion.owner.0, companion.slot)),
        (None, Some(id)) => Some((id.0, OWN_BODY)),
        (None, None) => None,
    }
}

/// Gives a party somebody to be, when nobody in it is being driven: the
/// character a player joined as. A query, so a party that lost its driver
/// gets one back.
fn crown(
    mut commands: Commands,
    driving: Query<(Option<&Companion>, Option<&PlayerId>), With<Driven>>,
    characters: Query<(Entity, &PlayerId), Without<Driven>>,
) {
    let driven: Vec<u64> = driving
        .iter()
        .filter_map(|(companion, id)| kin(companion, id).map(|(owner, _)| owner))
        .collect();

    for (entity, who) in characters.iter() {
        if !driven.contains(&who.0) {
            commands.entity(entity).insert(Driven);
        }
    }
}

/// A body of a party that could be taken over. Not a war's general, who is
/// stepped to and never into: nothing there is driven.
type Boardable = (
    Entity,
    &'static ControlledBy,
    Option<&'static Companion>,
    Option<&'static PlayerId>,
);

fn hear_takeovers(
    mut commands: Commands,
    mut links: Query<(Entity, &mut MessageReceiver<TakeOver>)>,
    party: Query<Boardable, Without<Soldier>>,
) {
    for (link, mut receiver) in links.iter_mut() {
        for asked in receiver.receive() {
            let theirs: Vec<(Entity, u8)> = party
                .iter()
                .filter(|(_, control, _, _)| control.owner == link)
                .filter_map(|(entity, _, companion, id)| {
                    kin(companion, id).map(|(_, slot)| (entity, slot))
                })
                .collect();

            let Some((wanted, _)) = theirs.iter().find(|(_, slot)| *slot == asked.slot) else {
                debug!(
                    "a take-over of slot {}, which is nobody of theirs",
                    asked.slot
                );
                continue;
            };
            // One at a time, and the rest put down: two driven bodies in one
            // party is two figures answering the same keys.
            for (entity, _) in &theirs {
                if entity == wanted {
                    // Its job is paused under the player's hands, so it is not
                    // drawn still swinging at it.
                    commands
                        .entity(*entity)
                        .insert(Driven)
                        .remove::<mmorpg_net::dim2::Toiling>();
                } else {
                    commands.entity(*entity).remove::<Driven>();
                }
            }
        }
    }
}

/// Sets how the asker's own companions fight, one or all of them. Refused for
/// a slot that names nobody of theirs, as a take-over is.
fn hear_stances(
    mut links: Query<(Entity, &mut MessageReceiver<SetStance>)>,
    mut party: Query<(&ControlledBy, &Companion, &mut Stance)>,
) {
    for (link, mut receiver) in links.iter_mut() {
        for asked in receiver.receive() {
            for (control, companion, mut stance) in party.iter_mut() {
                if control.owner != link {
                    continue;
                }
                if asked.slot.is_none_or(|slot| slot == companion.slot) {
                    stance.set_if_neq(asked.stance);
                }
            }
        }
    }
}

/// What a line needs of whoever is leading it: whose party, and where they are.
pub type Leading = (
    Option<&'static Companion>,
    Option<&'static PlayerId>,
    &'static Position,
);

/// [`Leading`], and the floor the leader is on.
type LeadingOn = (Leading, Option<&'static Storey>);

/// A body that is in the line rather than doing something of its own. One at
/// work or in a fight is not: `labour` is walking it, and the two systems
/// pulling one body two ways is a companion shivering between a slime and its
/// post.
type Loose = (
    Without<Driven>,
    Without<Soldier>,
    Without<crate::labour::Labouring>,
    Without<crate::session::Fallen>,
    Without<mmorpg_net::dim2::Downed>,
    Without<crate::bear::Bearing>,
    Without<mmorpg_net::dim2::Planted>,
);

/// The way round an obstacle a follower took last tick, and how far from its
/// place it was: without the gap [`rareicon_world::steer::around`] takes
/// turns at two ways and stays there.
#[derive(Component, Default)]
pub struct Veering {
    round: f32,
    was: f32,
}

impl Veering {
    /// `straight` turned round any stone or trunk in its way that is still
    /// standing, and round any cart. Boxed in, it is `straight` anyway.
    pub fn round_props(
        &mut self,
        at: Vec2,
        straight: Vec2,
        away: f32,
        footing: &crate::ground::Footing,
        nearby: &mut Vec<(Vec2, Vec2)>,
    ) -> Vec2 {
        let closer = away < self.was - STILL_CLOSING;
        self.was = away;
        rareicon_world::props::feet_near(
            at,
            rareicon_world::steer::LOOKS_AHEAD * straight.length() + FEET,
            footing,
            nearby,
        );
        // Blocked, not clear: `around` takes the question that way round, and
        // asked the other it found every heading in open ground shut and
        // fell back to the straight line, through the stone.
        let blocked = |ahead: Vec2| {
            nearby.iter().any(|(stands, half)| {
                rareicon_world::props::inside_foot(*half, ahead - *stands, FEET)
            }) || footing.in_goods(ahead, FEET)
        };
        match rareicon_world::steer::around(at, straight, &mut self.round, closer, blocked) {
            Vec2::ZERO => straight,
            went => went,
        }
    }
}

/// World units of ground a follower has to make up for a step to count as
/// progress. Small: it is there to ignore being settled against something
/// rather than to demand a stride.
const STILL_CLOSING: f32 = 0.05;

/// What walking a line needs of one body.
type Walker = (
    Entity,
    Option<&'static Companion>,
    Option<&'static PlayerId>,
    &'static Position,
    &'static mut Velocity,
    Option<&'static mut crate::navigate::Navigating>,
    Option<&'static mut Headway>,
    Option<&'static mut Energy>,
    Option<&'static mut Breath>,
    Option<&'static Storey>,
    Option<&'static crate::conduct::Conduct>,
    Option<&'static mut crate::passage::Passage>,
);

/// Walks everybody who is not being driven to their place in their own line.
///
/// Whoever is driven leads, so stepping into a companion puts the body you
/// left into the line rather than leaving it standing where you got out.
#[allow(clippy::too_many_arguments)]
pub(crate) fn heel(
    time: Res<Time<Fixed>>,
    timeline: Option<Res<LocalTimeline>>,
    now: Option<Res<mmorpg_net::dim2::Now>>,
    mut commands: Commands,
    leaders: Query<(LeadingOn, Option<&Velocity>), With<Driven>>,
    // A companion at work is not in the line. Without this the two systems
    // pull the same body two ways and it shivers between a stone and its post.
    mut followers: Query<Walker, Loose>,
) {
    let step = time.delta_secs();
    let tick = tick_of(timeline.as_deref(), &time);
    let now = now.map_or_else(rareicon_world::WorldTime::default, |now| now.0);
    let leading: HashMap<u64, (Vec2, Storey, f32)> = leaders
        .iter()
        .filter_map(|(((companion, id, at), on), going)| {
            let pace = going.map_or(0.0, |going| going.0.length());
            let on = on
                .copied()
                .unwrap_or_else(|| rareicon_world::structures::storey_at(at.0));
            kin(companion, id).map(|(owner, _)| (owner, (at.0, on, pace)))
        })
        .collect();

    // Who stands where, worked out before anything moves: a follower's place
    // depends on the others, so it cannot be decided one body at a time.
    let mut line: HashMap<u64, Vec<(u8, Entity)>> = HashMap::default();
    for (entity, companion, id, .., conduct, _) in followers.iter() {
        // One chasing something walks itself there.
        if conduct.is_some_and(crate::conduct::Conduct::walks_itself) {
            continue;
        }
        if let Some((owner, slot)) = kin(companion, id) {
            line.entry(owner).or_default().push((slot, entity));
        }
    }

    for (owner, mut behind) in line {
        // Slot order, so the line is the same from one tick to the next
        // whatever order the query happened to yield.
        behind.sort_unstable();
        for (place, (_, entity)) in behind.into_iter().enumerate() {
            let Ok((
                _,
                _,
                _,
                at,
                mut velocity,
                navigating,
                headway,
                energy,
                breath,
                storey,
                _,
                passage,
            )) = followers.get_mut(entity)
            else {
                continue;
            };
            // Lazily, the way `vitals::outfit` hands out a pool: a follower that
            // arrived by some other route than `enlist` cannot arrive without one.
            let (Some(mut navigating), Some(mut headway)) = (navigating, headway) else {
                commands.entity(entity).insert((
                    Veering::default(),
                    Headway::default(),
                    crate::navigate::Navigating::default(),
                ));
                continue;
            };
            let winded = !breathing(energy.as_deref());

            'step: {
                let on = storey
                    .copied()
                    .unwrap_or_else(|| rareicon_world::structures::storey_at(at.0));
                // Aboard, where the ship will have carried it by the time it is
                // walked, which is what its place is worked out from: the
                // walker carries it, standing at its place or not.
                let here = match on == Storey::ABOARD {
                    true => {
                        let then = rareicon_world::WorldTime {
                            elapsed: now.elapsed - f64::from(step),
                        };
                        rareicon_world::structures::ride(at.0, on, then, now)
                    }
                    false => at.0,
                };

                // Whoever they follow, if they are still here. `disband` takes
                // them away a moment later; until it does they stand rather than
                // drifting toward a body that is gone.
                let Some((leader, leads_on, leads_at)) = leading.get(&owner).copied() else {
                    velocity.set_if_neq(Velocity(Vec2::ZERO));
                    break 'step;
                };

                // Left behind by the leader's ship, to the tower and the next
                // one rather than after it over the ground.
                let (goal, beside, beside_on) = passage
                    .and_then(|mut passage| passage.way(here, on, place as u8 + 1, now))
                    .unwrap_or((station(leader, place as u8 + 1), leader, leads_on));
                // By the car when its owner has gone up the tower or come down
                // it, and by the stair when they have gone up a house's, and
                // over the gangway when they have gone aboard.
                let place_at =
                    rareicon_world::structures::way_to_on(here, on, goal, beside, beside_on, now);
                let toward = place_at - here;
                let away = toward.length();
                // Between the two marks it goes on doing whatever it was doing,
                // which is what stops a body on the threshold shuffling.
                let going = velocity.0 != Vec2::ZERO;
                // Not short of a corner on the way, though: stood within a
                // stride of the hatch's corner, a body still had the hatch
                // between it and the gangway and stayed aboard for good.
                let passing = place_at.distance(goal) > LEAVES_STATION;
                let should = match (passing, going) {
                    (true, _) => away > STILL_CLOSING,
                    (false, true) => away > HOLDS_STATION,
                    (false, false) => away > LEAVES_STATION,
                };
                if !should {
                    velocity.set_if_neq(Velocity(Vec2::ZERO));
                    headway.rest();
                    break 'step;
                }
                // A place it could not get to is stood short of until its
                // owner moves and the place with them: see `route`.
                if headway.given_up(place_at, now) {
                    velocity.set_if_neq(Velocity(Vec2::ZERO));
                    break 'step;
                }
                if navigating.stalled() {
                    velocity.set_if_neq(Velocity(Vec2::ZERO));
                    headway.give_up(place_at, now);
                    break 'step;
                }

                // Eased up past the mark: switched, it was one tick at a
                // sprint whenever a follower grazed the line.
                let mut most = ((leads_at * CATCHES_UP).max(WALK_SPEED)
                    + (away - FALLEN_BEHIND).max(0.0) * CLOSING)
                    .min(PACE);
                // Out of breath it walks, however far behind, by the floor its
                // owner's own legs answer to.
                if winded {
                    most = most.min(STILL_A_WALK);
                }
                let pace = (away * CLOSING).clamp(DAWDLE, most);
                // Stopping on its place rather than stepping past it and
                // turning round, round a stone in the way by its Veering, up a
                // cliff by the router, and off the car or the stair onto
                // whichever end it steps out at.
                navigating.close(place_at, pace, 0.0, tick);
            }

            // Off the velocity just settled, which is what the client has to
            // go on too -- so a follower pays for a run the way its owner does,
            // and the screen it is predicted on agrees what it has left.
            if let (Some(mut energy), Some(mut breath)) = (energy, breath) {
                let mut pool = *energy;
                breathe_at(&mut pool, &mut breath, velocity.0, tick, step);
                energy.set_if_neq(pool);
            }
        }
    }
}

/// Keeps a companion's home wherever its owner is, since `session::rise` puts
/// a body back at its [`Home`].
fn homing(leaders: Query<LeadingOn, With<Driven>>, mut party: Query<(&Companion, &mut Home)>) {
    // Not while they are aboard: risen under a ship in the air, a follower
    // would stand in a field a province from either tower.
    let leading: HashMap<u64, Vec2> = leaders
        .iter()
        .filter(|(_, on)| on.is_none_or(|on| *on != Storey::ABOARD))
        .filter_map(|((companion, id, at), _)| kin(companion, id).map(|(owner, _)| (owner, at.0)))
        .collect();

    for (companion, mut home) in party.iter_mut() {
        if let Some(leader) = leading.get(&companion.owner.0).copied() {
            home.0 = station(leader, companion.slot);
        }
    }
}

/// Takes a party away when the player it belongs to has gone.
pub(crate) fn disband(
    mut commands: Commands,
    characters: Query<&PlayerId>,
    party: Query<(Entity, &Companion)>,
) {
    let here: Vec<u64> = characters.iter().map(|who| who.0).collect();
    for (entity, companion) in party.iter() {
        if !here.contains(&companion.owner.0) {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world with the party rules and nothing else.
    fn arena() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<crate::hours::Hours>()
            .init_resource::<crate::route::Routes>()
            .init_resource::<crate::passage::Rides>()
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(
                FixedUpdate,
                (crate::passage::book, heel)
                    .chain()
                    .in_set(crate::navigate::NavSet::Decide),
            );
        app
    }

    fn companion(app: &mut App, owner: u64, slot: u8, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                Companion {
                    owner: PlayerId(owner),
                    slot,
                },
                Position(at),
                Velocity(Vec2::ZERO),
            ))
            .id()
    }

    /// One tick of the fixed schedule, with its clock moved on by hand.
    ///
    /// `run_schedule` does not advance `Time<Fixed>`, and a step of nothing is
    /// a companion that sets its velocity and never arrives.
    fn tick(app: &mut App) {
        app.world_mut().resource_mut::<Time<Fixed>>().advance_by(
            std::time::Duration::from_secs_f32(1.0 / f32::from(mmorpg_net::TICK_HZ)),
        );
        app.world_mut().run_schedule(FixedUpdate);
        app.world_mut().flush();
    }

    #[test]
    fn a_party_keeps_its_names_and_they_differ_from_each_other() {
        // Derived rather than rolled, so coming back finds the same two people.
        for slot in [1, 2] {
            assert_eq!(named("guest-4f2a91", slot), named("guest-4f2a91", slot));
        }
        assert_ne!(
            named("guest-4f2a91", 1),
            named("guest-4f2a91", 2),
            "both companions answer to one name"
        );
    }

    #[test]
    fn two_players_do_not_get_the_same_party() {
        // Not guaranteed for any pair -- sixteen names and a hash collide --
        // but two given names must not map to one party, or the table is
        // being ignored.
        let mine = [named("guest-4f2a91", 1), named("guest-4f2a91", 2)];
        let theirs = [named("guest-000000", 1), named("guest-000000", 2)];
        assert_ne!(mine, theirs);
    }

    /// Behind an owner at a walk a follower walks too, all the way. On open
    /// ground: a stone that holds it is [`FALLEN_BEHIND`]'s.
    #[test]
    fn a_companion_keeps_step_with_a_walking_owner() {
        let mut app = arena();
        let mut nearby = Vec::new();
        let open = (0..400)
            .map(|row| Vec2::new(0.0, row as f32 * 64.0))
            .find(|start| {
                (0..=24).all(|along| {
                    let at = *start + Vec2::new(along as f32 * 16.0, -16.0);
                    rareicon_world::props::stone_feet_near(at, 64.0, &mut nearby);
                    // Nor a tower: one stands by the spawn, and is as solid.
                    let built = (-4..=4).any(|y| {
                        rareicon_world::structures::covers(rareicon_world::world_to_tile(
                            at + Vec2::new(0.0, y as f32 * 16.0),
                        ))
                    });
                    nearby.is_empty() && !built
                })
            })
            .expect("no open lane in four hundred rows");
        let mut leader = open;
        let owner = app
            .world_mut()
            .spawn((
                PlayerId(1),
                Position(leader),
                Velocity(Vec2::new(WALK_SPEED, 0.0)),
                Driven,
            ))
            .id();
        let who = companion(&mut app, 1, 1, station(leader, 1));
        app.world_mut()
            .entity_mut(who)
            .insert((Energy::full(1200), Breath::default()));

        let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
        let settle = 2 * usize::from(mmorpg_net::TICK_HZ);
        let mut stopped = 0;
        let mut fastest: f32 = 0.0;
        for tick_at in 0..settle * 3 {
            leader.x += WALK_SPEED * step;
            app.world_mut().get_mut::<Position>(owner).unwrap().0 = leader;
            tick(&mut app);
            if tick_at < settle {
                continue;
            }
            let pace = app.world().get::<Velocity>(who).unwrap().0.length();
            if pace == 0.0 {
                stopped += 1;
            }
            fastest = fastest.max(pace);
        }
        assert_eq!(stopped, 0, "it stopped {stopped} times behind a walker");
        assert!(
            fastest < (WALK_SPEED + RUN_SPEED) / 2.0,
            "it went at {fastest} behind a walk, which is a run"
        );
        assert_eq!(
            app.world().get::<Energy>(who).unwrap().current,
            1200,
            "keeping step at a walk cost it breath"
        );
    }

    /// Running after its owner costs a follower what running costs anybody.
    /// Without a pool it ran for nothing.
    #[test]
    fn a_follower_pays_for_running() {
        let mut app = arena();
        app.world_mut()
            .spawn((PlayerId(1), Position(Vec2::new(400.0, 0.0)), Driven));
        let who = companion(&mut app, 1, 1, Vec2::ZERO);
        app.world_mut()
            .entity_mut(who)
            .insert((Energy::full(1200), Breath::default()));

        for _ in 0..mmorpg_net::TICK_HZ {
            tick(&mut app);
        }
        assert!(
            app.world().get::<Energy>(who).unwrap().current < 1200,
            "a second of running cost nothing"
        );
    }

    /// Out of breath it walks, however far behind it has fallen.
    #[test]
    fn a_winded_follower_walks() {
        let mut app = arena();
        app.world_mut()
            .spawn((PlayerId(1), Position(Vec2::new(400.0, 0.0)), Driven));
        let who = companion(&mut app, 1, 1, Vec2::ZERO);
        app.world_mut().entity_mut(who).insert((
            Energy {
                current: mmorpg_net::dim2::SPRINT_FLOOR - 1,
                max: 1200,
            },
            Breath::default(),
        ));

        for _ in 0..4 {
            tick(&mut app);
        }
        let pace = app.world().get::<Velocity>(who).unwrap().0.length();
        assert!(pace > 0.0, "it stopped rather than walking");
        assert!(
            pace <= STILL_A_WALK + 0.01,
            "it ran at {pace} with nothing left"
        );
    }

    /// An owner up on a plateau and a follower at the foot of the cliff. It
    /// walked the straight line into the rock, `movement` brought it back
    /// down, and it ran on the spot below its owner for as long as they stood
    /// there. It climbs the way up instead, or at worst stands.
    #[test]
    fn a_follower_below_a_cliff_climbs_it_rather_than_running_at_it() {
        let wall = Vec2::new(904.0, -3720.0);
        let below = Vec2::new(wall.x, wall.y - 7.0 * rareicon_world::TILE_SIZE as f32);
        let above = Vec2::new(wall.x, wall.y + 5.0 * rareicon_world::TILE_SIZE as f32);

        let mut app = arena();
        app.add_plugins(crate::route::RoutePlugin).add_systems(
            FixedUpdate,
            crate::movement::come_down_walls.after(crate::navigate::NavSet::Walk),
        );
        app.world_mut()
            .spawn((PlayerId(1), Position(above), Driven));
        let who = companion(&mut app, 1, 1, below);
        let place = station(above, 1);

        let (mut worst, mut run, mut best) = (0, 0, f32::INFINITY);
        for _ in 0..20 * u32::from(mmorpg_net::TICK_HZ) {
            app.world_mut().run_schedule(FixedFirst);
            tick(&mut app);
            let away = app.world().get::<Position>(who).unwrap().0.distance(place);
            let going = app.world().get::<Velocity>(who).unwrap().0 != Vec2::ZERO;
            run = match going && away >= best - 0.05 {
                true => run + 1,
                false => 0,
            };
            best = best.min(away);
            worst = worst.max(run);
        }
        assert!(
            worst <= crate::route::STALLS_AFTER + 1,
            "ran on the spot for {worst} ticks"
        );
        assert!(
            best <= LEAVES_STATION,
            "never came up the cliff to its place: closest was {best}"
        );
    }

    /// Its owner gone up a house's stair, a companion in the field follows:
    /// in at the door, up the stair, onto the owner's floor and to their side.
    #[test]
    fn a_companion_follows_its_owner_upstairs() {
        let house = rareicon_world::structures::houses()
            .find(|house| house.plan.storeys() > 1)
            .expect("a house with an upstairs");
        let tile = rareicon_world::TILE_SIZE as f32;
        let at = |x: f32, y: f32| house.origin() + Vec2::new(x, y) * tile;
        let upstairs = at(1.5, 1.5);

        let mut app = arena();
        app.add_plugins(crate::route::RoutePlugin);
        app.world_mut()
            .spawn((PlayerId(1), Position(upstairs), Storey(1), Driven));
        let who = companion(&mut app, 1, 1, at(1.5, -3.0));
        app.world_mut().entity_mut(who).insert(Storey::GROUND);

        let mut best = f32::INFINITY;
        for _ in 0..30 * u32::from(mmorpg_net::TICK_HZ) {
            app.world_mut().run_schedule(FixedFirst);
            tick(&mut app);
            let stood = app.world().get::<Position>(who).unwrap().0;
            if *app.world().get::<Storey>(who).unwrap() == Storey(1) {
                best = best.min(stood.distance(upstairs));
            }
        }
        assert!(
            best <= 2.0 * tile,
            "never came up to its owner: closest upstairs was {best}"
        );
    }

    /// Its owner at the door of a house whose stair comes down beside a
    /// bench, a companion upstairs comes down and to its owner's side from
    /// every room up there: off the stair's foot by the bench, round it.
    #[test]
    fn a_companion_comes_down_past_the_bench_at_the_stair_foot() {
        let benched: Vec<_> = rareicon_world::structures::houses()
            .filter(|house| house.plan.storeys() > 1)
            .filter(|house| {
                house.plan.stairs.iter().any(|stair| {
                    house.plan.furnish.iter().any(|piece| {
                        piece.storey == stair.from
                            && piece.piece.starts_with("bench")
                            && (piece.tile - stair.foot).abs().max_element() <= 1
                    })
                })
            })
            .collect();
        assert!(
            !benched.is_empty(),
            "a house with a bench at its stair's foot"
        );
        // One of each plan as turned: the same plan facing the same way comes
        // down the same stair past the same bench.
        let mut seen = std::collections::HashSet::new();
        for house in benched {
            if !seen.insert(house.plan as *const _ as usize) {
                continue;
            }
            comes_down_past_the_bench(&house);
        }
    }

    fn comes_down_past_the_bench(house: &rareicon_world::structures::House) {
        use rareicon_world::structures::Gap;
        let tile = rareicon_world::TILE_SIZE as f32;
        let middle = |at: IVec2| house.origin() + (at.as_vec2() + Vec2::splat(0.5)) * tile;
        let door = house
            .plan
            .openings
            .iter()
            .find(|opening| opening.storey == 0 && opening.gap == Gap::Door)
            .expect("a door");
        let owner = middle(door.tile);
        let rooms: Vec<IVec2> = house
            .plan
            .rooms
            .iter()
            .filter(|room| room.storey == 1)
            .map(|room| room.low + room.size / 2)
            .collect();
        for room in rooms {
            let mut app = arena();
            app.add_plugins(crate::route::RoutePlugin);
            app.world_mut()
                .spawn((PlayerId(1), Position(owner), Storey::GROUND, Driven));
            let who = companion(&mut app, 1, 1, middle(room));
            app.world_mut().entity_mut(who).insert(Storey(1));
            let mut best = f32::INFINITY;
            for _ in 0..40 * u32::from(mmorpg_net::TICK_HZ) {
                app.world_mut().run_schedule(FixedFirst);
                tick(&mut app);
                let stood = app.world().get::<Position>(who).unwrap().0;
                if *app.world().get::<Storey>(who).unwrap() == Storey::GROUND {
                    best = best.min(stood.distance(owner));
                }
            }
            assert!(
                best <= 3.0 * tile,
                "house {} from upstairs {room}: closest to its owner below was {best}",
                house.id
            );
        }
    }

    /// Its owner up on a dock tower's deck, a companion on the ground
    /// follows: to the foot of the lift, into the car once it is down, up with
    /// it, and off onto the deck to its owner's side.
    #[test]
    fn a_companion_rides_the_lift_up_to_its_owner() {
        let tower = rareicon_world::structures::all().next().expect("a tower");
        let tile = rareicon_world::TILE_SIZE as f32;
        let deck = tower.stands;

        let mut app = arena();
        app.add_plugins(crate::route::RoutePlugin)
            .insert_resource(mmorpg_net::dim2::Now(rareicon_world::WorldTime::default()));
        app.world_mut()
            .spawn((PlayerId(1), Position(deck), Storey::DECK, Driven));
        let who = companion(&mut app, 1, 1, tower.boarding() - Vec2::Y * 6.0 * tile);
        app.world_mut().entity_mut(who).insert(Storey::GROUND);

        let seconds = 1.0 / f64::from(mmorpg_net::TICK_HZ);
        let mut best = f32::INFINITY;
        for _ in 0..180 * u32::from(mmorpg_net::TICK_HZ) {
            app.world_mut()
                .resource_mut::<mmorpg_net::dim2::Now>()
                .0
                .advance(seconds);
            app.world_mut().run_schedule(FixedFirst);
            tick(&mut app);
            let stood = app.world().get::<Position>(who).unwrap().0;
            if *app.world().get::<Storey>(who).unwrap() == Storey::DECK {
                best = best.min(stood.distance(deck));
            }
        }
        assert!(
            best <= 3.0 * tile,
            "never came up onto the deck to its owner: closest there was {best}"
        );
    }

    /// Its owner standing on the ground at the second car's mouth, a
    /// companion stands by them: its place never falls in a shaft, so it
    /// neither boards a car nor presses at a shaft's wall until it gives up.
    #[test]
    fn a_companion_beside_the_lift_stays_out_of_it() {
        let tower = rareicon_world::structures::all().next().expect("a tower");
        let tile = rareicon_world::TILE_SIZE as f32;
        let owner = tower.boarding_of(1);
        let (low, high) = tower.shafts();
        let in_a_shaft = |at: Vec2| at.cmpge(low).all() && at.cmplt(high).all();

        let mut app = arena();
        app.add_plugins(crate::route::RoutePlugin)
            .insert_resource(mmorpg_net::dim2::Now(rareicon_world::WorldTime::default()));
        app.world_mut()
            .spawn((PlayerId(1), Position(owner), Storey::GROUND, Driven));
        let who = companion(&mut app, 1, 1, owner + Vec2::Y * 4.0 * tile);
        app.world_mut().entity_mut(who).insert(Storey::GROUND);

        let seconds = 1.0 / f64::from(mmorpg_net::TICK_HZ);
        for tick_n in 0..60 * u32::from(mmorpg_net::TICK_HZ) {
            app.world_mut()
                .resource_mut::<mmorpg_net::dim2::Now>()
                .0
                .advance(seconds);
            app.world_mut().run_schedule(FixedFirst);
            tick(&mut app);
            let stood = app.world().get::<Position>(who).unwrap().0;
            assert!(!in_a_shaft(stood), "in a shaft at {stood} on tick {tick_n}");
            let gave_up = app
                .world()
                .get::<crate::route::Headway>(who)
                .unwrap()
                .gave_up_on();
            assert_eq!(gave_up, None, "gave up on tick {tick_n}");
        }
        let stood = app.world().get::<Position>(who).unwrap().0;
        assert!(stood.distance(owner) < 3.0 * tile, "stood off at {stood}");
    }

    /// The same up a generated town's tower, whose door is one tile wide. The
    /// router sent a body at the tile edge north into the door's frame, where
    /// it stood until it gave up, and a party never got up any tower but the
    /// two hand-made ones.
    #[test]
    fn a_companion_climbs_a_generated_tower_to_its_owner() {
        towns_laid_out();
        let tile = rareicon_world::TILE_SIZE as f32;
        let tower = rareicon_world::structures::all()
            .skip(rareicon_world::structures::baked().count())
            .find(|tower| {
                rareicon_world::height::walkable(rareicon_world::world_to_tile(
                    tower.boarding() - Vec2::Y * 6.0 * tile,
                ))
            })
            .expect("a generated tower with open ground at its foot");
        let deck = tower.stands;

        let mut app = arena();
        app.add_plugins(crate::route::RoutePlugin)
            .insert_resource(mmorpg_net::dim2::Now(rareicon_world::WorldTime::default()));
        app.world_mut()
            .spawn((PlayerId(1), Position(deck), Storey::DECK, Driven));
        let who = companion(&mut app, 1, 1, tower.boarding() - Vec2::Y * 6.0 * tile);
        app.world_mut().entity_mut(who).insert(Storey::GROUND);

        let seconds = 1.0 / f64::from(mmorpg_net::TICK_HZ);
        let mut best = f32::INFINITY;
        for _ in 0..120 * u32::from(mmorpg_net::TICK_HZ) {
            app.world_mut()
                .resource_mut::<mmorpg_net::dim2::Now>()
                .0
                .advance(seconds);
            app.world_mut().run_schedule(FixedFirst);
            tick(&mut app);
            let stood = app.world().get::<Position>(who).unwrap().0;
            if *app.world().get::<Storey>(who).unwrap() == Storey::DECK {
                best = best.min(stood.distance(deck));
            }
        }
        assert!(
            best <= 3.0 * tile,
            "never came up onto the deck at {}: closest there was {best}",
            tower.stands
        );
    }

    /// And down: its owner gone back to the ground, a companion left on the
    /// deck takes the car down after them rather than standing at the rail.
    #[test]
    fn a_companion_rides_the_lift_down_after_its_owner() {
        let tower = rareicon_world::structures::all().next().expect("a tower");
        let tile = rareicon_world::TILE_SIZE as f32;
        let below = tower.boarding() - Vec2::Y * 6.0 * tile;

        let mut app = arena();
        app.add_plugins(crate::route::RoutePlugin)
            .insert_resource(mmorpg_net::dim2::Now(rareicon_world::WorldTime::default()));
        app.world_mut()
            .spawn((PlayerId(1), Position(below), Storey::GROUND, Driven));
        let who = companion(&mut app, 1, 1, tower.stands);
        app.world_mut().entity_mut(who).insert(Storey::DECK);

        let seconds = 1.0 / f64::from(mmorpg_net::TICK_HZ);
        let mut best = f32::INFINITY;
        for _ in 0..180 * u32::from(mmorpg_net::TICK_HZ) {
            app.world_mut()
                .resource_mut::<mmorpg_net::dim2::Now>()
                .0
                .advance(seconds);
            app.world_mut().run_schedule(FixedFirst);
            tick(&mut app);
            let stood = app.world().get::<Position>(who).unwrap().0;
            if *app.world().get::<Storey>(who).unwrap() == Storey::GROUND {
                best = best.min(stood.distance(below));
            }
        }
        assert!(
            best <= 3.0 * tile,
            "never came down to its owner: closest on the ground was {best}"
        );
    }

    /// The first ship of the first route, tied up at its first stop with the
    /// whole hold ahead of it.
    fn a_ship_tied_up() -> (
        rareicon_world::transport::airship::Ship,
        usize,
        rareicon_world::WorldTime,
    ) {
        use rareicon_world::transport::airship;
        let ship = airship::Ship { route: 0, nth: 0 };
        let mut time = rareicon_world::WorldTime { elapsed: 0.0 };
        loop {
            if let Some(dock) = airship::course(ship, time).docked {
                let call = airship::call(ship, dock, time).expect("it calls where it is");
                return (ship, dock, call.ties);
            }
            time.elapsed += 1.0;
        }
    }

    /// The clock and every body aboard moved on a tick, as `hours` and the
    /// walk rule move them.
    fn sail(app: &mut App, riders: &[Entity]) {
        let step = 1.0 / f64::from(mmorpg_net::TICK_HZ);
        let then = app.world().resource::<mmorpg_net::dim2::Now>().0;
        let now = rareicon_world::WorldTime {
            elapsed: then.elapsed + step,
        };
        app.world_mut().resource_mut::<mmorpg_net::dim2::Now>().0 = now;
        for who in riders {
            let on = *app.world().get::<Storey>(*who).unwrap();
            let at = app.world().get::<Position>(*who).unwrap().0;
            let (to, on) = rareicon_world::structures::step_on(
                rareicon_world::structures::ride(at, on, then, now),
                rareicon_world::structures::ride(at, on, then, now),
                on,
                FEET,
                now,
            );
            app.world_mut().get_mut::<Position>(*who).unwrap().0 = to;
            *app.world_mut().get_mut::<Storey>(*who).unwrap() = on;
        }
        app.world_mut().run_schedule(FixedFirst);
        tick(app);
    }

    /// Standing aboard beside its owner the whole way to the next tower, and
    /// standing still on the planks while it stands. The rock under the hull
    /// was a wall to come down to `come_down_walls`, which dragged a follower
    /// standing aboard across the deck toward the ground below.
    #[test]
    fn a_companion_aboard_stays_aboard_for_the_whole_flight() {
        use rareicon_world::transport::airship;
        let (ship, dock, ties) = a_ship_tied_up();
        let mut app = arena();
        app.add_plugins(crate::route::RoutePlugin)
            .insert_resource(mmorpg_net::dim2::Now(ties))
            .add_systems(
                FixedUpdate,
                crate::movement::come_down_walls.after(crate::navigate::NavSet::Walk),
            );
        let deck = airship::deck(ship, ties);
        let leader = app
            .world_mut()
            .spawn((PlayerId(1), Position(deck.middle), Storey::ABOARD, Driven))
            .id();
        let who = companion(&mut app, 1, 1, deck.keep(station(deck.middle, 1), FEET));
        app.world_mut().entity_mut(who).insert(Storey::ABOARD);

        let call = airship::call(ship, dock, ties).unwrap();
        let on_deck = |at: Vec2, now| {
            let deck = airship::deck(ship, now);
            let off = at - deck.middle;
            Vec2::new(off.dot(deck.along), off.dot(deck.along.perp()))
        };
        let mut flying = 0;
        let mut was: Option<Vec2> = None;
        loop {
            sail(&mut app, &[leader]);
            let now = app.world().resource::<mmorpg_net::dim2::Now>().0;
            let course = airship::course(ship, now);
            if course.docked.is_none() {
                flying += 1;
            } else if flying > 0 {
                break;
            }
            let at = app.world().get::<Position>(who).unwrap().0;
            let standing = app.world().get::<Velocity>(who).unwrap().0 == Vec2::ZERO;
            let here = on_deck(at, now);
            if let (true, Some(was)) = (standing, was) {
                assert!(
                    here.distance(was) < 0.5,
                    "standing still, it slid from {was} to {here} on the deck"
                );
            }
            was = standing.then_some(here);
            assert_eq!(
                airship::nearest(at, now),
                Some(ship),
                "{}s out from the tower it was left at {at}, off the ship",
                now.elapsed - call.casts_off.elapsed
            );
            assert_eq!(*app.world().get::<Storey>(who).unwrap(), Storey::ABOARD);
        }
        assert!(flying > 0);
    }

    /// Its owner gone aboard as the ship ties up, a companion at the foot of
    /// the tower rides the lift, crosses the gangway and is aboard when the
    /// ship casts off.
    #[test]
    fn a_companion_boards_with_its_owner() {
        use rareicon_world::transport::airship;
        let (ship, dock, ties) = a_ship_tied_up();
        let tower = rareicon_world::structures::all().nth(dock).unwrap();
        let tile = rareicon_world::TILE_SIZE as f32;
        towns_laid_out();
        let mut app = arena();
        app.add_plugins(crate::route::RoutePlugin)
            .insert_resource(mmorpg_net::dim2::Now(ties));
        let deck = airship::deck(ship, ties);
        let leader = app
            .world_mut()
            .spawn((PlayerId(1), Position(deck.middle), Storey::ABOARD, Driven))
            .id();
        let who = companion(&mut app, 1, 1, tower.boarding() - Vec2::Y * 6.0 * tile);
        app.world_mut().entity_mut(who).insert(Storey::GROUND);

        let call = airship::call(ship, dock, ties).unwrap();
        let mut up = false;
        loop {
            sail(&mut app, &[leader]);
            let now = app.world().resource::<mmorpg_net::dim2::Now>().0;
            let on = *app.world().get::<Storey>(who).unwrap();
            let at = app.world().get::<Position>(who).unwrap().0;
            assert!(
                !(up && on == Storey::GROUND),
                "fell to the ground at {at}, {}s in",
                now.elapsed - ties.elapsed
            );
            up |= on != Storey::GROUND;
            if now.elapsed > call.casts_off.elapsed + 5.0 {
                break;
            }
        }
        let now = app.world().resource::<mmorpg_net::dim2::Now>().0;
        let at = app.world().get::<Position>(who).unwrap().0;
        assert_eq!(
            (
                airship::aboard(at, now),
                *app.world().get::<Storey>(who).unwrap()
            ),
            (Some(ship), Storey::ABOARD),
            "left behind at {at}"
        );
    }

    /// Every town with a dock laid out, as the server streams in the places
    /// round its players: a tower whose town nobody has come near has no
    /// house to stand on, deck and all.
    fn towns_laid_out() {
        for dock in rareicon_world::transport::stations::placed() {
            rareicon_world::generated::place(dock.town);
        }
    }

    /// A route, a tower it calls at, a time one of its ships ties up there,
    /// and the next of its ships to call after that one casts off: the pair
    /// nearest together of all of them, so a body that misses one is not kept
    /// waiting longer than a test can afford.
    fn a_quick_turnaround() -> (
        rareicon_world::transport::airship::Ship,
        usize,
        rareicon_world::WorldTime,
        rareicon_world::transport::airship::Call,
    ) {
        use rareicon_world::transport::airship;
        towns_laid_out();
        use rareicon_world::transport::passage::{Leg, next_ship};
        let mut best = None;
        for ship in airship::ships().filter(|ship| ship.nth == 0) {
            let mut time = rareicon_world::WorldTime { elapsed: 0.0 };
            let mut calls = 0;
            while calls < 4 && time.elapsed < 4.0 * 3600.0 {
                let Some(dock) = airship::course(ship, time).docked else {
                    time.elapsed += 1.0;
                    continue;
                };
                calls += 1;
                let call = airship::call(ship, dock, time).unwrap();
                let leg = Leg {
                    from: Some(dock),
                    to: None,
                    route: ship.route,
                };
                let mut on = call.casts_off;
                let following = loop {
                    on.elapsed += 1.0;
                    if let Some(there) = airship::course(ship, on).docked {
                        break there;
                    }
                };
                // Both towers with a deck to stand on: one stands on no house
                // at all, which is the world's fault and not this test's.
                let decked = |dock: usize| {
                    rareicon_world::structures::all()
                        .nth(dock)
                        .is_some_and(|tower| {
                            rareicon_world::structures::stands_on(tower.stands, Storey::DECK)
                                == Storey::DECK
                        })
                };
                if decked(dock)
                    && decked(following)
                    && let Some((_, next)) = next_ship(leg, dock, call.casts_off)
                {
                    let wait = next.ties.elapsed - call.casts_off.elapsed;
                    if best.as_ref().is_none_or(|(_, _, _, _, was)| wait < *was) {
                        best = Some((ship, dock, call.ties, next, wait));
                    }
                }
                time = call.casts_off;
                time.elapsed += 1.0;
            }
        }
        let (ship, dock, ties, next, _) = best.expect("a route that calls twice");
        (ship, dock, ties, next)
    }

    /// Its owner aboard and the ship gone before it could follow -- down,
    /// at the foot of the tower, for the whole stay -- a companion goes up to
    /// the deck and waits there for the next ship of that route, not after
    /// the one in the air over the ground; then it rides that one.
    #[test]
    fn a_companion_that_misses_the_ship_waits_for_the_next() {
        use rareicon_world::transport::airship;
        let (ship, dock, ties, next) = a_quick_turnaround();
        let call = airship::call(ship, dock, ties).unwrap();
        let tower = rareicon_world::structures::all().nth(dock).unwrap();
        let tile = rareicon_world::TILE_SIZE as f32;
        towns_laid_out();
        let mut app = arena();
        app.add_plugins(crate::route::RoutePlugin)
            .insert_resource(mmorpg_net::dim2::Now(ties));
        let deck = airship::deck(ship, ties);
        let leader = app
            .world_mut()
            .spawn((PlayerId(1), Position(deck.middle), Storey::ABOARD, Driven))
            .id();
        let who = companion(&mut app, 1, 1, tower.boarding() - Vec2::Y * 6.0 * tile);
        app.world_mut()
            .entity_mut(who)
            .insert((Storey::GROUND, crate::session::Fallen::now()));

        let mut furthest: f32 = 0.0;
        let mut boarded = None;
        let mut made_the_first = false;
        loop {
            sail(&mut app, &[leader]);
            let now = app.world().resource::<mmorpg_net::dim2::Now>().0;
            if now.elapsed > call.casts_off.elapsed
                && app.world().get::<crate::session::Fallen>(who).is_some()
            {
                app.world_mut()
                    .entity_mut(who)
                    .remove::<crate::session::Fallen>();
            }
            if now.elapsed > next.casts_off.elapsed + 5.0 {
                break;
            }
            let at = app.world().get::<Position>(who).unwrap().0;
            let on = *app.world().get::<Storey>(who).unwrap();
            if on == Storey::ABOARD
                && let Some(riding) = airship::aboard(at, now)
            {
                boarded = Some(riding);
                made_the_first |= now.elapsed <= call.casts_off.elapsed;
            } else if now.elapsed > call.casts_off.elapsed {
                furthest = furthest.max(at.distance(tower.stands));
            }
        }
        assert!(
            furthest < 16.0 * tile,
            "it went {furthest} from the tower while it waited"
        );
        let now = app.world().resource::<mmorpg_net::dim2::Now>().0;
        let at = app.world().get::<Position>(who).unwrap().0;
        assert_eq!(
            airship::aboard(at, now).map(|ship| ship.route),
            Some(ship.route),
            "not aboard the next ship of the route at {at}, having boarded {boarded:?}"
        );
        // The same ship a lap on, where a route flies only the one: what it
        // must not have done is make the call it was down for.
        assert!(
            !made_the_first,
            "it was aboard before the ship it missed cast off"
        );
    }

    /// And off where its owner got off, a stop on, and back at their side on
    /// that tower's deck.
    #[test]
    fn a_companion_that_misses_the_ship_rejoins_its_owner_where_they_got_off() {
        use rareicon_world::transport::airship;
        let (ship, dock, ties, next) = a_quick_turnaround();
        let call = airship::call(ship, dock, ties).unwrap();
        let tower = rareicon_world::structures::all().nth(dock).unwrap();
        let tile = rareicon_world::TILE_SIZE as f32;
        towns_laid_out();
        let mut app = arena();
        app.add_plugins(crate::route::RoutePlugin)
            .insert_resource(mmorpg_net::dim2::Now(ties));
        let deck = airship::deck(ship, ties);
        let leader = app
            .world_mut()
            .spawn((PlayerId(1), Position(deck.middle), Storey::ABOARD, Driven))
            .id();
        let who = companion(&mut app, 1, 1, tower.boarding() - Vec2::Y * 6.0 * tile);
        app.world_mut()
            .entity_mut(who)
            .insert((Storey::GROUND, crate::session::Fallen::now()));

        let mut off_at: Option<usize> = None;
        let mut beside = None;
        loop {
            sail(&mut app, &[leader]);
            let now = app.world().resource::<mmorpg_net::dim2::Now>().0;
            if now.elapsed > call.casts_off.elapsed
                && app.world().get::<crate::session::Fallen>(who).is_some()
            {
                app.world_mut()
                    .entity_mut(who)
                    .remove::<crate::session::Fallen>();
            }
            // The owner walks off at the next stop and stands on its deck.
            if off_at.is_none()
                && let Some(there) = airship::course(ship, now).docked
                && there != dock
            {
                let stands = rareicon_world::structures::all().nth(there).unwrap().stands;
                app.world_mut()
                    .entity_mut(leader)
                    .insert((Position(stands), Storey::DECK));
                off_at = Some(there);
            }
            let at = app.world().get::<Position>(who).unwrap().0;
            let on = *app.world().get::<Storey>(who).unwrap();
            if let Some(there) = off_at {
                let stands = rareicon_world::structures::all().nth(there).unwrap().stands;
                if on == Storey::DECK && at.distance(stands) <= 3.0 * tile {
                    beside = Some(now);
                    break;
                }
            }
            if now.elapsed > next.casts_off.elapsed + 900.0 {
                break;
            }
        }
        let at = app.world().get::<Position>(who).unwrap().0;
        assert!(
            beside.is_some(),
            "never came back to its owner at {:?}: it is at {at} on {:?}",
            off_at,
            app.world().get::<Storey>(who).unwrap()
        );
    }

    #[test]
    fn a_companion_walks_to_its_place_and_stops() {
        let mut app = arena();
        let leader = Vec2::new(-400.0, 0.0);
        app.world_mut()
            .spawn((PlayerId(1), Position(leader), Driven));
        let who = companion(&mut app, 1, 1, Vec2::ZERO);

        for _ in 0..600 {
            tick(&mut app);
        }
        let at = app.world().get::<Position>(who).unwrap().0;
        let place = station(leader, 1);
        assert!(
            at.distance(place) <= LEAVES_STATION,
            "it stopped at {at}, which is not {place}"
        );
        assert_eq!(
            app.world().get::<Velocity>(who).unwrap().0,
            Vec2::ZERO,
            "it arrived and went on walking"
        );
    }

    #[test]
    fn a_fallen_companion_does_not_follow() {
        let mut app = arena();
        app.world_mut()
            .spawn((PlayerId(1), Position(Vec2::new(-400.0, 0.0)), Driven));
        let who = companion(&mut app, 1, 1, Vec2::ZERO);
        app.world_mut()
            .entity_mut(who)
            .insert(crate::session::Fallen::now());

        for _ in 0..60 {
            tick(&mut app);
        }
        assert_eq!(app.world().get::<Position>(who).unwrap().0, Vec2::ZERO);
    }

    /// The stone in the line to a station was the client's alone, so a follower
    /// pressed into a boulder the server had never heard of for as long as its
    /// owner stood still.
    #[test]
    fn a_companion_walks_round_a_stone() {
        use rareicon_world::props::{inside_foot, stone_feet_near, stone_foot};

        // A lone blocking stone, so what the follower goes round is the one
        // being asserted about rather than whatever else the world put nearby.
        let mut alone = None;
        let mut nearby = Vec::new();
        for y in -60..60 {
            for x in -60..60 {
                let tile = IVec2::new(x, y);
                let Some((stands, half)) = stone_foot(tile) else {
                    continue;
                };
                // On dry ground the whole way across: a follower wading a pond
                // is slow to arrive, which is not what this asks about.
                if (-8..=8).any(|dx| rareicon_world::terrain::is_water(tile + IVec2::new(dx, 0))) {
                    continue;
                }
                stone_feet_near(stands, 80.0, &mut nearby);
                if nearby.len() == 1 {
                    alone = Some((stands, half));
                    break;
                }
            }
            if alone.is_some() {
                break;
            }
        }
        let (stands, half) = alone.expect("no lone stone in four thousand tiles");

        // The follower starts west of the stone and its place is east of it, so
        // the shortest line runs through the foot.
        let mut app = arena();
        let leader = stands + Vec2::new(90.0, 0.0);
        app.world_mut()
            .spawn((PlayerId(1), Position(leader), Driven));
        let who = companion(&mut app, 1, 1, stands - Vec2::new(90.0, 0.0));

        let mut pressed = None;
        for _ in 0..600 {
            tick(&mut app);
            let at = app.world().get::<Position>(who).unwrap().0;
            // A hair inside FEET, the way the gate's test is: `clear_of_stone`
            // puts a body exactly on the edge and exactly is not a float.
            if inside_foot(half, at - stands, FEET - 0.01) {
                pressed = Some(at);
                break;
            }
        }
        assert_eq!(
            pressed, None,
            "it stood inside the stone at {stands} rather than going round"
        );

        let at = app.world().get::<Position>(who).unwrap().0;
        let place = station(leader, 1);
        assert!(
            at.distance(place) <= LEAVES_STATION,
            "it went round to {at} and never reached {place}"
        );
    }

    /// The rock around a gate was known only to the client that draws it, so
    /// a follower taking the shortest line to its place walked straight
    /// through the mound.
    #[test]
    fn a_companion_does_not_walk_through_a_gate() {
        use rareicon_world::gates::{MOUND, POSTS};

        let post = POSTS[0].stands;
        let mut app = arena();
        // The leader stands south of the gate and the follower starts north of
        // it, so the line between them runs through the rock.
        app.world_mut()
            .spawn((PlayerId(1), Position(post + Vec2::new(0.0, -220.0)), Driven));
        let who = companion(&mut app, 1, 1, post + Vec2::new(-4.0, 200.0));

        for _ in 0..600 {
            tick(&mut app);
            let at = app.world().get::<Position>(who).unwrap().0;
            let view = rareicon_world::view::DRAWN;
            let in_rock = POSTS.iter().any(|post| {
                MOUND.iter().any(|footing| {
                    let half = footing.half(view) + Vec2::splat(FEET - 0.01);
                    let off = at - (post.stands + footing.centre(view));
                    (footing.across(off, view) / half).length() < 1.0
                })
            });
            assert!(!in_rock, "a companion walked into the gate's rock, at {at}");
        }
    }

    #[test]
    fn two_companions_do_not_stand_in_one_spot() {
        // The whole reason a slot travels with the body: a party that all
        // walked at the same point is a party in a heap.
        let mut app = arena();
        let leader = Vec2::ZERO;
        app.world_mut()
            .spawn((PlayerId(1), Position(leader), Driven));
        let wren = companion(&mut app, 1, 1, Vec2::new(200.0, 200.0));
        let ash = companion(&mut app, 1, 2, Vec2::new(-200.0, 200.0));

        for _ in 0..600 {
            tick(&mut app);
        }
        let one = app.world().get::<Position>(wren).unwrap().0;
        let two = app.world().get::<Position>(ash).unwrap().0;
        assert!(
            one.distance(two) > HOLDS_STATION,
            "{one} and {two} are one heap"
        );
    }

    #[test]
    fn a_companion_with_nobody_to_follow_stands_still() {
        let mut app = arena();
        let who = companion(&mut app, 9, 1, Vec2::new(100.0, 0.0));
        tick(&mut app);
        assert_eq!(app.world().get::<Velocity>(who).unwrap().0, Vec2::ZERO);
        assert_eq!(
            app.world().get::<Position>(who).unwrap().0,
            Vec2::new(100.0, 0.0),
            "it set off after a body that is not here"
        );
    }

    #[test]
    fn a_party_with_nobody_driving_gets_its_own_body_back() {
        let mut app = App::new();
        app.add_systems(Update, crown);
        let who = app
            .world_mut()
            .spawn((PlayerId(1), Position(Vec2::ZERO)))
            .id();
        app.update();
        assert!(
            app.world().get::<Driven>(who).is_some(),
            "a party was left with nobody at the front"
        );
    }

    #[test]
    fn a_driven_companion_keeps_the_keys() {
        // The character is not crowned back while one of its own is driven,
        // or stepping into a companion would be undone on the next tick.
        let mut app = App::new();
        app.add_systems(Update, crown);
        let character = app
            .world_mut()
            .spawn((PlayerId(1), Position(Vec2::ZERO)))
            .id();
        app.world_mut().spawn((
            Companion {
                owner: PlayerId(1),
                slot: 1,
            },
            Position(Vec2::ZERO),
            Driven,
        ));
        app.update();
        assert!(
            app.world().get::<Driven>(character).is_none(),
            "the character took the keys back off its own companion"
        );
    }

    #[test]
    fn the_body_you_step_out_of_joins_the_line() {
        // The point of a roster rather than two followers: whoever is driven
        // leads, so a character nobody is driving walks the formation like
        // anybody else.
        let mut app = arena();
        let away = Vec2::new(-600.0, 0.0);
        let character = app
            .world_mut()
            .spawn((PlayerId(1), Position(away), Velocity(Vec2::ZERO)))
            .id();
        app.world_mut().spawn((
            Companion {
                owner: PlayerId(1),
                slot: 1,
            },
            Position(Vec2::ZERO),
            Velocity(Vec2::ZERO),
            Driven,
        ));

        for _ in 0..600 {
            tick(&mut app);
        }
        let at = app.world().get::<Position>(character).unwrap().0;
        assert!(
            at.distance(Vec2::ZERO) < away.distance(Vec2::ZERO),
            "the body left behind stood where it was let go of"
        );
        assert!(
            at.distance(station(Vec2::ZERO, 1)) <= LEAVES_STATION,
            "it walked somewhere other than the line, to {at}"
        );
    }

    #[test]
    fn a_party_goes_when_its_player_does() {
        let mut app = App::new();
        app.add_systems(Update, disband);
        let who = companion(&mut app, 1, 1, Vec2::ZERO);
        // While the player is here it stays.
        let player = app
            .world_mut()
            .spawn((PlayerId(1), Position(Vec2::ZERO)))
            .id();
        app.update();
        assert!(app.world().get_entity(who).is_ok());

        app.world_mut().entity_mut(player).despawn();
        app.update();
        assert!(
            app.world().get_entity(who).is_err(),
            "a party was left standing in a field"
        );
    }
}
