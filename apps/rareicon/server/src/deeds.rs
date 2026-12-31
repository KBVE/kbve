//! Deed claims from clients: whether the player could reach it, and whether
//! the thing they claim to be working on is there at all.
//!
//! No outcome is applied yet. Felling a tree and breaking a stone are both a
//! dozen blows, and how many depends on the tree's age, which is read off the
//! drawing this process does not have.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{
    Companion, Deed, DeedRequest, Driven, HEEL, Held, Minion, Position, Toiling, Wearing,
    blow_cost, pay, station,
};
use mmorpg_net::{Energy, PlayerId};
use rareicon_world::chunk::world_to_tile;
use rareicon_world::fauna::creature_at;
use rareicon_world::gates;
use rareicon_world::props::{
    grove_at, has_plant, ripe_tree, roots_at, standing, stone_at, tree_at, trunk_tile,
};

use crate::ground::Ground;
use crate::minions::Summoner;

/// Every body a player steers or is followed by; `Without<Minion>` so it is
/// disjoint from [`Minions`], which also writes positions.
type Bodies<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static ControlledBy,
        Option<&'static Companion>,
        Option<&'static PlayerId>,
        Has<Driven>,
        &'static mut Position,
        Option<&'static Toiling>,
        Option<&'static Wearing>,
    ),
    Without<Minion>,
>;

type Minions<'w, 's> = Query<'w, 's, (&'static Summoner, &'static mut Position), With<Minion>>;

pub struct DeedPlugin;

impl Plugin for DeedPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<crate::tools::Struck>()
            .init_resource::<crate::casts::Casts>()
            .add_message::<crate::payout::Reaped>()
            .add_message::<crate::farm::Hand>()
            .add_observer(forget_link)
            .add_systems(Update, (hear_deeds, stop_toiling));
    }
}

fn forget_link(
    trigger: On<Remove<Connected>>,
    mut cracks: ResMut<crate::cracks::Cracks>,
    mut notches: ResMut<crate::notches::Notches>,
    mut casts: ResMut<crate::casts::Casts>,
) {
    cracks.left(trigger.entity);
    notches.left(trigger.entity);
    casts.forget(trigger.entity);
}

/// Claims from a client with no body are drained and dropped, not held: they
/// never become true later.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hear_deeds(
    mut commands: Commands,
    time: Res<Time>,
    mut cracks: ResMut<crate::cracks::Cracks>,
    mut notches: ResMut<crate::notches::Notches>,
    mut casts: ResMut<crate::casts::Casts>,
    ledger: Res<crate::payout::Ledger>,
    ground: Res<Ground>,
    hours: Res<crate::hours::Hours>,
    mut links: Query<(Entity, &mut MessageReceiver<DeedRequest>)>,
    mut bodies: Bodies,
    mut minions: Minions,
    mut pools: Query<&mut Energy>,
    mut spoken: MessageWriter<crate::villagers::SpokenTo>,
    mut struck: MessageWriter<crate::tools::Struck>,
    // Paired: a system takes sixteen parameters at most.
    (mut reaped, mut hands, fields): (
        MessageWriter<crate::payout::Reaped>,
        MessageWriter<crate::farm::Hand>,
        Query<&rareicon_world::farming::Field>,
    ),
) {
    // One pass over bodies, not one per link, to avoid O(players^2) per frame.
    //
    // The driven one, not whichever the query yielded last: a reach is measured
    // from the body the player is steering, and a party's companions are
    // controlled by the same link.
    let standing: HashMap<Entity, (Entity, Vec2, Held)> = bodies
        .iter()
        .filter(|(_, _, _, _, driven, ..)| *driven)
        .map(|(body, owner, _, _, _, at, _, held)| {
            (owner.owner, (body, at.0, crate::pack::hands(held)))
        })
        .collect();

    // Whose experience a link's work is counted against: the character it
    // joined as, whichever body it is steering.
    let players: HashMap<Entity, u64> = bodies
        .iter()
        .filter_map(|(_, owner, _, id, ..)| Some((owner.owner, id?.0)))
        .collect();

    let mut travelling = Vec::new();
    let mut toiling = Vec::new();

    for (link, mut receiver) in links.iter_mut() {
        let standing = standing.get(&link).copied();

        for asked in receiver.receive() {
            let Some((body, standing, held)) = standing else {
                debug!("a deed arrived from a client with no body: {asked:?}");
                continue;
            };
            if !held.suits(asked.deed) {
                debug!(
                    "refused {:?} at {}: nothing in hand for it",
                    asked.deed, asked.at
                );
                continue;
            }
            if !asked.in_reach_from(standing, hours.0) {
                // Debug, not warn: a mispredicted client can send this honestly.
                debug!(
                    "refused {:?} at {} from {}: {} away",
                    asked.deed,
                    asked.at,
                    standing,
                    standing.distance(asked.at)
                );
                continue;
            }
            let tile = world_to_tile(asked.at);
            let on_a_field = matches!(asked.deed, Deed::Harvest | Deed::Till)
                && fields.iter().any(|field| field.holds(tile));
            if !on_a_field
                && against_generation(asked.deed)
                && prop_at(asked.deed, asked.at, &ground, hours.0).is_none()
            {
                debug!("refused {:?} at {}: nothing there", asked.deed, asked.at);
                continue;
            }
            if asked.deed == Deed::Fish && !rareicon_world::bridge::wet(world_to_tile(asked.at)) {
                debug!("refused a cast at {}: no water there", asked.at);
                continue;
            }
            // What stands above the player's level is not theirs to work,
            // however many times they swing at it. A field's own crop is not
            // the flower its tile would grow.
            let player = players.get(&link).copied();
            let aimed = prop_at(asked.deed, asked.at, &ground, hours.0).unwrap_or(tile);
            let node = (!on_a_field)
                .then(|| crate::payout::node_of(asked.deed, aimed, &ground, hours.0))
                .flatten();
            if node.is_some_and(|node| !crate::payout::may_work(&ledger, player, node)) {
                debug!("refused {:?} at {}: not levelled", asked.deed, asked.at);
                continue;
            }
            // Only a swing that counts is charged: the press that starts the
            // work arrives with the first swing.
            let now = time.elapsed_secs();
            let counts = match asked.deed {
                Deed::Mine => cracks.due(link, tile, now),
                Deed::Chop => notches.due(link, tile, now),
                Deed::Fish => casts.due(link, now),
                _ => true,
            };
            if counts {
                if let Some(cost) = blow_cost(asked.deed)
                    && !pay(pools.get_mut(body).ok().as_deref_mut(), cost)
                {
                    debug!("refused {:?} at {}: out of breath", asked.deed, asked.at);
                    continue;
                }
                match asked.deed {
                    Deed::Mine => {
                        cracks.swing(link, tile, now);
                    }
                    Deed::Chop => {
                        notches.swing(link, tile, now);
                    }
                    Deed::Fish if casts.cast(link, now) => {
                        reaped.write(crate::payout::Reaped {
                            link,
                            earned: crate::payout::Earned::Node(crate::payout::FISHING),
                            tile,
                            at: asked.at,
                        });
                    }
                    Deed::Harvest | Deed::Till if on_a_field => {
                        hands.write(crate::farm::Hand {
                            link,
                            deed: asked.deed,
                            tile,
                            at: asked.at,
                        });
                    }
                    _ => {}
                }
                let care = node.map_or(0.0, |node| crate::payout::care_of(&ledger, player, node));
                struck.write_batch(crate::tools::Struck::careful(body, asked.deed, care));
            }
            if works(asked.deed) {
                // Where it is aimed, so the body is turned to it: a blow is
                // reported from wherever the player happens to be stood, and
                // the rig turns a figure only while it is walking.
                toiling.push((link, asked.deed, asked.at));
            }
            if asked.deed == Deed::Talk {
                spoken.write(crate::villagers::SpokenTo {
                    link,
                    by: standing,
                    at: asked.at,
                });
            }
            if asked.deed == Deed::Enter {
                // The gate the player is standing at, not the one they named:
                // `at` is a claim, and a client that named the far post would
                // otherwise step through it from across the world.
                let Some(which) = gates::within(standing, Deed::Enter.reach()) else {
                    debug!("refused a gate at {}: none within reach", asked.at);
                    continue;
                };
                travelling.push((link, gates::goes_to(which)));
            }
            trace!("{:?} at {}", asked.deed, asked.at);
        }
    }

    for (link, landing) in travelling {
        travel(link, landing, &mut bodies, &mut minions);
    }
    for (link, deed, at) in toiling {
        swing(&mut commands, link, deed, at, &bodies);
    }
}

/// Whether a deed is a thing a body is drawn doing, as against one it simply
/// is granted, as stepping through a gate and speaking to somebody are.
fn works(deed: Deed) -> bool {
    !matches!(deed, Deed::Enter | Deed::Talk)
}

/// How long a body goes on being drawn at work after its last blow.
///
/// Long enough to cover the gap between two swings of a felling and short
/// enough that letting go stops the figure rather than leaving it chopping at
/// nothing. A blow is reported per swing -- see `rareicon`'s `net::toil` -- so
/// this is only ever reached when the player stopped.
const BLOW_LAPSES: f32 = 1.0;

/// Set on a body the server is drawing at work, and ticked down by
/// [`stop_toiling`]. Not on a companion: `labour` knows when its own job ends
/// and takes [`Toiling`] off itself.
#[derive(Component)]
struct Blown(Timer);

/// Puts a player's body at work, for everybody else to see.
fn swing(commands: &mut Commands, link: Entity, deed: Deed, at: Vec2, bodies: &Bodies) {
    for (entity, owner, _, _, driven, standing, toiling, _) in bodies.iter() {
        if owner.owner != link || !driven {
            continue;
        }
        commands.entity(entity).insert((
            Toiling {
                deed,
                toward: at - standing.0,
                // Every blow is its own swing; see the client's `net::toil`,
                // which is what reports them one at a time.
                blow: toiling.map_or(0, |toiling| toiling.blow.wrapping_add(1)),
            },
            Blown(Timer::from_seconds(BLOW_LAPSES, TimerMode::Once)),
        ));
    }
}

/// Takes a body out of its work once the blows stop arriving.
fn stop_toiling(mut commands: Commands, time: Res<Time>, mut working: Query<(Entity, &mut Blown)>) {
    for (entity, mut blown) in working.iter_mut() {
        if blown.0.tick(time.delta()).is_finished() {
            commands
                .entity(entity)
                .remove::<Toiling>()
                .remove::<Blown>();
        }
    }
}

/// Puts a player's whole line down at the far gate.
///
/// The line and not just the player, because nothing about following knows a
/// gate exists: `companions::heel` and `minions::follow` would each set off
/// walking the distance between the two posts, through the water and
/// everything else in between, for as long as that took.
fn travel(link: Entity, landing: Vec2, bodies: &mut Bodies, minions: &mut Minions) {
    let mut landed = HashMap::new();
    for (body, owner, companion, _, driven, mut at, ..) in bodies.iter_mut() {
        if owner.owner != link {
            continue;
        }
        at.0 = match companion {
            // Its own place in the formation, so a party arrives stood the way
            // it walked in rather than heaped on one tile.
            Some(companion) if !driven => station(landing, companion.slot),
            _ => landing,
        };
        landed.insert(body, at.0);
    }

    // A minion is nobody's companion and has no slot, so it is not in the loop
    // above. It goes with the body that raised it, wherever in the line that
    // body came out.
    for (summoner, mut at) in minions.iter_mut() {
        if let Some(beside) = landed.get(&summoner.0) {
            at.0 = *beside - Vec2::new(0.0, HEEL);
        }
    }
}

/// The tile of the generated prop this deed is against, if one is still there.
///
/// A tree by the tile its trunk stands on rather than by its lattice cell: the
/// overlay buckets by chunk, and a cell means a different chunk than the tile
/// of the same name. Nothing can share a tile with a trunk -- `props` has a
/// test -- so one tile-keyed set answers for all three.
///
/// `None` for a deed generation knows nothing about, so a caller that means to
/// take something away cannot be handed a tile that stands for "not asked".
pub fn prop_at(
    deed: Deed,
    at: Vec2,
    ground: &Ground,
    now: rareicon_world::WorldTime,
) -> Option<IVec2> {
    let tile = match deed {
        Deed::Chop => {
            let cell = grove_at(at);
            tree_at(cell)?;
            world_to_tile(roots_at(cell))
        }
        Deed::Mine => {
            let tile = world_to_tile(at);
            stone_at(tile)?;
            tile
        }
        Deed::Harvest => {
            let tile = world_to_tile(at);
            if !has_plant(tile) {
                let trunk = trunk_tile(grove_at(at));
                return ripe_tree(ground, trunk, now).map(|_| trunk);
            }
            tile
        }
        Deed::Collect => {
            // Where it was born, not where it fell: a creature wanders off its
            // tile the moment it is spawned, so the client sends the one the
            // world generated it on.
            let tile = world_to_tile(at);
            creature_at(tile).then_some(tile)?
        }
        Deed::Till | Deed::Enter | Deed::Talk | Deed::Fish => return None,
    };
    standing(ground, tile, now).then_some(tile)
}

/// Whether generation has anything to say about this deed at all.
///
/// A gate is a placed thing and the rest are what a dead creature left, so
/// refusing them for not being in the noise would refuse every door in the
/// world.
fn against_generation(deed: Deed) -> bool {
    matches!(
        deed,
        Deed::Chop | Deed::Mine | Deed::Harvest | Deed::Collect
    )
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use mmorpg_net::dim2::REACH_SLACK;
    use rareicon_world::gates::POSTS;

    use super::*;

    /// `due` at the moment of a swing is false only while its pace is kept.
    #[test]
    fn a_link_that_leaves_is_forgotten_by_every_pace() {
        let mut app = App::new();
        app.init_resource::<crate::cracks::Cracks>()
            .init_resource::<crate::notches::Notches>()
            .add_plugins(DeedPlugin);
        let tile = IVec2::new(3, 4);
        let [dropped, despawned, stays] = [5, 6, 7].map(|peer| {
            app.world_mut()
                .spawn((RemoteId(PeerId::Netcode(peer)), Connected))
                .id()
        });
        for link in [dropped, despawned, stays] {
            let world = app.world_mut();
            world.resource_mut::<crate::casts::Casts>().cast(link, 0.0);
            world
                .resource_mut::<crate::cracks::Cracks>()
                .swing(link, tile, 0.0);
            world
                .resource_mut::<crate::notches::Notches>()
                .swing(link, tile, 0.0);
        }
        let due = |app: &App, link| {
            let world = app.world();
            [
                world.resource::<crate::casts::Casts>().due(link, 0.0),
                world
                    .resource::<crate::cracks::Cracks>()
                    .due(link, tile, 0.0),
                world
                    .resource::<crate::notches::Notches>()
                    .due(link, tile, 0.0),
            ]
        };
        for link in [dropped, despawned, stays] {
            assert_eq!(due(&app, link), [false; 3], "no pace was kept to forget");
        }

        app.world_mut().entity_mut(dropped).remove::<Connected>();
        app.world_mut().despawn(despawned);
        app.world_mut().flush();

        assert_eq!(due(&app, dropped), [true; 3], "casts, cracks, notches");
        assert_eq!(due(&app, despawned), [true; 3], "casts, cracks, notches");
        assert_eq!(
            due(&app, stays),
            [false; 3],
            "a link still here was forgotten"
        );
    }

    /// Everybody else's screen is the only place a player's swing can be seen
    /// from.
    #[test]
    fn a_blow_puts_a_player_at_work_for_everyone_else() {
        let mut world = World::new();
        let link = world.spawn_empty().id();
        let owned = ControlledBy {
            owner: link,
            lifetime: default(),
        };
        let swinging = world
            .spawn((owned, PlayerId(7), Driven, Position(Vec2::ZERO)))
            .id();
        let at = Vec2::new(0.0, 40.0);

        world
            .run_system_once(move |mut commands: Commands, bodies: Bodies| {
                swing(&mut commands, link, Deed::Chop, at, &bodies);
            })
            .expect("the swing ran");

        let toiling = world
            .get::<Toiling>(swinging)
            .expect("it is not drawn working");
        assert_eq!(toiling.deed, Deed::Chop);
        assert_eq!(toiling.toward, at, "the figure swings over its shoulder");

        // The second blow is its own swing, or the clip never starts again and
        // the felling is drawn as one chop.
        world
            .run_system_once(move |mut commands: Commands, bodies: Bodies| {
                swing(&mut commands, link, Deed::Chop, at, &bodies);
            })
            .expect("the second swing ran");
        assert_eq!(world.get::<Toiling>(swinging).unwrap().blow, 1);
    }

    /// Letting go has to stop the figure: no blow arrives to say so, which is
    /// why it lapses rather than being cleared.
    #[test]
    fn work_lapses_once_the_blows_stop() {
        let mut app = App::new();
        app.add_systems(Update, stop_toiling);
        app.init_resource::<Time>();
        let who = app
            .world_mut()
            .spawn((
                Toiling {
                    deed: Deed::Chop,
                    toward: Vec2::Y,
                    blow: 3,
                },
                Blown(Timer::from_seconds(BLOW_LAPSES, TimerMode::Once)),
            ))
            .id();

        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(BLOW_LAPSES + 0.1));
        app.update();
        assert!(
            app.world().get::<Toiling>(who).is_none(),
            "it is still chopping at nothing"
        );
    }

    /// Nothing about following knows a gate exists, so a party left at the near
    /// post sets off walking the distance between the two -- across the water
    /// and everything else -- and arrives minutes later, if at all.
    #[test]
    fn a_whole_line_goes_through_the_gate_together() {
        let mut world = World::new();
        let link = world.spawn_empty().id();
        let landing = gates::goes_to(0);

        let owned = ControlledBy {
            owner: link,
            lifetime: default(),
        };
        let leader = world
            .spawn((owned, PlayerId(7), Driven, Position(POSTS[0].stands)))
            .id();
        let follower = world
            .spawn((
                owned,
                Companion {
                    owner: PlayerId(7),
                    slot: 1,
                },
                Position(POSTS[0].stands),
            ))
            .id();
        let risen = world
            .spawn((
                Minion {
                    ground: rareicon_world::terrain::Footing::Grass,
                    owner: PlayerId(7),
                    risen: false,
                },
                Summoner(leader),
                Position(POSTS[0].stands),
            ))
            .id();
        // Somebody else's, stood at the same post: a gate moves the line that
        // stepped through it and nobody else's.
        let theirs = world.spawn_empty().id();
        let stranger = world
            .spawn((
                ControlledBy {
                    owner: theirs,
                    lifetime: default(),
                },
                PlayerId(8),
                Driven,
                Position(POSTS[0].stands),
            ))
            .id();

        world
            .run_system_once(move |mut bodies: Bodies, mut minions: Minions| {
                travel(link, landing, &mut bodies, &mut minions);
            })
            .expect("the travel ran");

        assert_eq!(world.get::<Position>(leader).unwrap().0, landing);
        assert_eq!(
            world.get::<Position>(follower).unwrap().0,
            station(landing, 1),
            "the companion was left at the near post"
        );
        assert_eq!(
            world.get::<Position>(risen).unwrap().0,
            landing - Vec2::new(0.0, HEEL),
            "the minion was left at the near post"
        );
        assert_eq!(
            world.get::<Position>(stranger).unwrap().0,
            POSTS[0].stands,
            "somebody else was dragged through"
        );
    }

    /// A minion goes with whoever raised it, which need not be whoever is
    /// leading: it comes out beside that body's place in the line.
    #[test]
    fn a_minion_comes_through_beside_the_body_that_raised_it() {
        let mut world = World::new();
        let link = world.spawn_empty().id();
        let landing = gates::goes_to(0);

        let owned = ControlledBy {
            owner: link,
            lifetime: default(),
        };
        world.spawn((owned, PlayerId(7), Driven, Position(POSTS[0].stands)));
        let caster = world
            .spawn((
                owned,
                Companion {
                    owner: PlayerId(7),
                    slot: 1,
                },
                Position(POSTS[0].stands),
            ))
            .id();
        let risen = world
            .spawn((
                Minion {
                    ground: rareicon_world::terrain::Footing::Grass,
                    owner: PlayerId(7),
                    risen: false,
                },
                Summoner(caster),
                Position(POSTS[0].stands),
            ))
            .id();

        world
            .run_system_once(move |mut bodies: Bodies, mut minions: Minions| {
                travel(link, landing, &mut bodies, &mut minions);
            })
            .expect("the travel ran");

        assert_eq!(
            world.get::<Position>(risen).unwrap().0,
            station(landing, 1) - Vec2::new(0.0, HEEL),
            "the minion did not come out beside whoever raised it"
        );
    }

    fn asked(deed: Deed, at: Vec2) -> DeedRequest {
        DeedRequest { deed, at }
    }

    #[test]
    fn a_deed_from_across_the_map_is_refused() {
        let far = asked(Deed::Harvest, Vec2::new(4000.0, 0.0));
        assert!(!far.in_reach_from(Vec2::ZERO, Default::default()));
    }

    #[test]
    fn a_deed_within_arm_is_allowed() {
        for deed in [Deed::Harvest, Deed::Chop, Deed::Mine, Deed::Enter] {
            let at = Vec2::new(deed.reach() - 1.0, 0.0);
            assert!(
                asked(deed, at).in_reach_from(Vec2::ZERO, Default::default()),
                "{deed:?} was refused at {at}"
            );
        }
    }

    #[test]
    fn the_slack_forgives_prediction_and_not_much_else() {
        let deed = Deed::Mine;
        let inside = Vec2::new(deed.reach() + REACH_SLACK - 1.0, 0.0);
        let outside = Vec2::new(deed.reach() + REACH_SLACK + 1.0, 0.0);
        assert!(asked(deed, inside).in_reach_from(Vec2::ZERO, Default::default()));
        assert!(!asked(deed, outside).in_reach_from(Vec2::ZERO, Default::default()));
        assert!(REACH_SLACK < deed.reach());
    }

    /// Measured with height, as a blow is: a tree beside a tower is out of
    /// reach of the body standing on its deck over it.
    #[test]
    fn a_deed_from_a_deck_to_the_ground_is_refused() {
        let tower = rareicon_world::structures::all().next().expect("a tower");
        // Just in from the deck's west edge: the shaft is on the east.
        let edge = Vec2::new(tower.bounds().0.x + 0.1 * 16.0, tower.stands.y);
        let tree = edge + Vec2::new(-Deed::Chop.reach() / 2.0, 0.0);
        let now = rareicon_world::WorldTime::default();
        assert!(!asked(Deed::Chop, tree).in_reach_from(edge, now));
        let below = tree - Vec2::X * 24.0;
        assert!(asked(Deed::Chop, tree).in_reach_from(below, now));
    }

    #[test]
    fn a_tree_is_reached_from_further_than_a_stone() {
        assert!(Deed::Chop.reach() > Deed::Harvest.reach());
        assert!(Deed::Mine.reach() < Deed::Harvest.reach());
    }

    /// The claim the server could not answer before: a client naming a tree
    /// where the world grew none.
    #[test]
    fn a_deed_against_nothing_is_refused() {
        let bare = Ground::default();
        for deed in [Deed::Chop, Deed::Mine, Deed::Harvest] {
            assert!(
                prop_at(deed, Vec2::new(7.0, 11.0), &bare, Default::default()).is_none(),
                "{deed:?}"
            );
        }
    }

    /// And the one it must still allow: every tree the world does grow.
    #[test]
    fn a_tree_the_world_grew_may_be_chopped() {
        let bare = Ground::default();
        let mut found = 0;
        for y in -20..20 {
            for x in -20..20 {
                let cell = IVec2::new(x, y);
                if tree_at(cell).is_none() {
                    continue;
                }
                found += 1;
                let trunk = roots_at(cell);
                assert!(
                    prop_at(Deed::Chop, trunk, &bare, Default::default()).is_some(),
                    "refused the tree at {cell}"
                );
            }
        }
        assert!(found > 0, "no tree in sixteen hundred cells");
    }

    /// The record of a felling outlives the stump, and what grows up on it is a
    /// tree like any other.
    #[test]
    fn a_stump_is_refused_and_the_seedling_on_it_is_not() {
        let cell = (-40..40)
            .flat_map(|y| (-40..40).map(move |x| IVec2::new(x, y)))
            .find(|cell| tree_at(*cell).is_some())
            .expect("no tree in six thousand cells");
        let trunk = roots_at(cell);
        let on = |day: u32| rareicon_world::WorldTime::from_days(day as f64);
        let mut ground = Ground::default();
        ground.remove(world_to_tile(trunk), 3);

        assert!(
            prop_at(Deed::Chop, trunk, &ground, on(3)).is_none(),
            "a stump was felled"
        );
        let sprouted = on(3 + rareicon_world::props::STUMP_DAYS);
        assert!(
            prop_at(Deed::Chop, trunk, &ground, sprouted).is_some(),
            "the seedling could not be felled"
        );
    }

    /// A flower picked twice would be an item duplicated, which is the whole
    /// reason the overlay is the server's and not each client's.
    #[test]
    fn a_flower_is_picked_once() {
        let mut ground = Ground::default();
        let tile = (-200..200)
            .flat_map(|y| (-200..200).map(move |x| IVec2::new(x, y)))
            .find(|tile| has_plant(*tile))
            .expect("no plant in a hundred and sixty thousand tiles");
        let at = tile.as_vec2() * rareicon_world::TILE_SIZE as f32;

        let what =
            prop_at(Deed::Harvest, at, &ground, Default::default()).expect("the plant was refused");
        ground.remove(what, 0);
        assert!(
            prop_at(Deed::Harvest, at, &ground, Default::default()).is_none(),
            "a flower picked twice"
        );
    }

    #[test]
    fn an_apple_tree_is_picked_once_a_season_and_left_standing() {
        use rareicon_world::props::{FRUITING, fruits};
        let now = rareicon_world::WorldTime::on_day(FRUITING.start, 0.5);
        let mut ground = Ground::default();
        let cell = (-60..60)
            .flat_map(|y| (-60..60).map(move |x| IVec2::new(x, y)))
            .filter(|cell| fruits(*cell))
            .find(|cell| ripe_tree(&ground, trunk_tile(*cell), now).is_some())
            .expect("no grown apple tree near the origin");
        let at = roots_at(cell);

        let what = prop_at(Deed::Harvest, at, &ground, now).expect("the ripe tree was refused");
        assert_eq!(what, trunk_tile(cell));
        assert!(
            crate::payout::node_of(Deed::Harvest, what, &ground, now).is_none(),
            "an apple tree priced as a flower"
        );
        assert_eq!(
            crate::payout::earned_by(Deed::Harvest, what, at, &ground, now, None),
            Some(crate::payout::Earned::Items(
                rareicon_world::yields::apples(cell).to_vec()
            ))
        );

        ground.pick(what, now.day());
        assert!(
            prop_at(Deed::Harvest, at, &ground, now).is_none(),
            "a tree picked twice in a season"
        );
        assert_eq!(
            prop_at(Deed::Chop, at, &ground, now),
            Some(what),
            "a picked tree could not be felled"
        );
    }

    /// A gate is not generated, so refusing one for not being in the noise
    /// would refuse every door in the world.
    #[test]
    fn what_generation_does_not_know_about_is_left_alone() {
        for deed in [Deed::Enter, Deed::Till] {
            assert!(!against_generation(deed), "{deed:?}");
        }
    }
}
