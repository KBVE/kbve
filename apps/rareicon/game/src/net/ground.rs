//! What the world no longer agrees with generation about, as [`Patch`]es,
//! each taken apart into the sets the offline game already has
//! ([`Harvested`], [`Mined`], [`Felled`]) so both go down one path. [`Fed`]
//! is filled from here alone.
//!
//! The server keys everything taken by its tile; nothing shares a tile with a
//! trunk, so asking generation what was there says which set it is.
//!
//! [`Took`] goes back, and is applied here at once. A refusal is not undone:
//! a player who swung at a tree already felled keeps the stump, and no second
//! tree.

use bevy::ecs::system::SystemParam;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::{Deed, Notch, Notched, Patch, Took};
use rareicon_world::chunk::{ChunkCoord, TILE_SIZE, world_to_tile};
use rareicon_world::fauna::creature_at;
use rareicon_world::props::{Stones, Taken, grove_at, has_plant, roots_at, stone_at, tree_at};

use crate::GameSet;
use crate::actor::fauna::Gone;
use crate::actor::fauna::bird::Collected;
use crate::actor::fauna::turtle::Carved;
use crate::actor::fauna::worm::Turned;
use crate::scenery::chop::{Falling, Struck, Toppled};
use crate::scenery::flora::Harvested;
use crate::scenery::harvest::Harvest;
use crate::scenery::mine::{Broke, Mined};
use crate::scenery::tree::{Cut, Cuts, Fed, Felled, Rooted};
use crate::world::scatter::Restream;

/// What the server has said was felled and mined, so the predicted walk stops
/// where the server's does.
#[derive(SystemParam)]
pub struct Footing<'w, 's> {
    mined: Res<'w, Mined>,
    felled: Res<'w, Felled>,
    fed: Res<'w, Fed>,
    clock: Res<'w, crate::world::clock::Clock>,
    stones: Local<'s, std::cell::RefCell<Stones>>,
}

impl Taken for Footing<'_, '_> {
    fn stone_feet(&self, at: Vec2, reach: f32, out: &mut Vec<(IVec2, Vec2, Vec2)>) {
        self.stones.borrow_mut().near(at, reach, out);
    }

    fn mined(&self, tile: IVec2) -> bool {
        self.mined.0.contains_key(&tile)
    }

    fn trunk(&self, cell: IVec2, tree: u32) -> Option<u32> {
        rareicon_world::props::standing_grown(
            tree,
            cell,
            self.clock.0,
            self.felled.0.get(&cell).copied(),
            self.fed.0.get(&cell).copied().unwrap_or_default(),
        )
    }
}

pub struct GroundPlugin;

impl Plugin for GroundPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pending>()
            .init_resource::<Heard>()
            .add_systems(
                Update,
                (
                    hear_patches,
                    give_up_waiting,
                    send_took,
                    hear_notched,
                    send_notches,
                )
                    .chain()
                    .in_set(GameSet::Simulate),
            );
    }
}

/// What generation put on a tile, so a patch naming it knows which set to
/// write to.
enum Was {
    Plant,
    Stone,
    /// The lattice cell, which is how the game names a tree.
    Tree(IVec2),
    /// Something that was alive. No cell of its own: a creature is named by
    /// the tile it was born on and that is the tile the patch carries.
    Creature,
}

/// What stood on a tile, if anything generation made did.
fn stood_on(tile: IVec2) -> Option<Was> {
    if has_plant(tile) {
        return Some(Was::Plant);
    }
    if stone_at(tile).is_some() {
        return Some(Was::Stone);
    }
    // A trunk is the only one addressed by something other than its tile, so
    // the cell has to be found before it can be believed: a cell whose tree
    // roots elsewhere is a different tree that happens to be nearby.
    let cell = grove_at(tile.as_vec2() * rareicon_world::TILE_SIZE as f32);
    if tree_at(cell).is_some() && world_to_tile(roots_at(cell)) == tile {
        return Some(Was::Tree(cell));
    }
    // Asked last: a creature stands on ground that may also grow something,
    // and the thing rooted there is the more specific answer.
    creature_at(tile).then_some(Was::Creature)
}

/// Tiles this client has taken and the server has not yet echoed, so a patch
/// that crosses the [`Took`] in flight does not put them back.
#[derive(Resource, Default)]
struct Pending(HashMap<IVec2, f64>);

/// Every tile the server's last word on its chunk said was taken.
#[derive(Resource, Default)]
struct Heard(HashSet<IVec2>);

/// Seconds a take waits for its echo before it is taken as refused.
const PATIENCE: f64 = 5.0;

fn hear_patches(
    mut patches: Query<&mut MessageReceiver<Patch>>,
    mut harvested: ResMut<Harvested>,
    mut mined: ResMut<Mined>,
    mut felled: ResMut<Felled>,
    mut fed: ResMut<Fed>,
    mut gone: ResMut<Gone>,
    mut pending: ResMut<Pending>,
    mut heard: ResMut<Heard>,
    mut restream: MessageWriter<Restream>,
) {
    for mut receiver in patches.iter_mut() {
        for patch in receiver.receive() {
            // Replaced, a whole chunk's worth at once: a spent feeding is
            // dropped from the bucket. Keyed by cell here, as everything the
            // game says about a tree is.
            let chunk = ChunkCoord(patch.chunk);
            fed.0
                .retain(|cell, _| ChunkCoord::from_world(roots_at(*cell)) != chunk);
            for (tile, days) in &patch.bucket.grown {
                match stood_on(*tile) {
                    Some(Was::Tree(cell)) => {
                        fed.0.insert(cell, *days);
                    }
                    // Nothing else grows on a curve yet. A crop will, and this
                    // is where it is taken apart.
                    _ => warn!("a patch fed nothing at {tile}"),
                }
            }

            // What the server has let grow back is dropped here too, or this
            // client keeps a hole the server has filled.
            heard.0.retain(|tile| ChunkCoord::from_tile(*tile) != chunk);
            for tile in patch.bucket.removed.keys() {
                pending.0.remove(tile);
                heard.0.insert(*tile);
            }
            let still = |tile: IVec2| heard.0.contains(&tile) || pending.0.contains_key(&tile);
            if let_go(
                chunk,
                still,
                harvested.bypass_change_detection(),
                mined.bypass_change_detection(),
                felled.bypass_change_detection(),
                gone.bypass_change_detection(),
            ) {
                harvested.set_changed();
                mined.set_changed();
                felled.set_changed();
                gone.set_changed();
                restream.write(Restream(chunk));
            }

            // Only a tree counts the day: a stump's regrowth is timed from it.
            for (tile, went) in patch.bucket.removed {
                match stood_on(tile) {
                    Some(Was::Plant) => {
                        harvested.0.insert(tile, went);
                    }
                    Some(Was::Stone) => {
                        mined.0.insert(tile, went);
                    }
                    Some(Was::Tree(cell)) => {
                        felled.0.insert(cell, went);
                    }
                    Some(Was::Creature) => {
                        gone.0.insert(tile);
                    }
                    // A tile the server says is empty and generation says was
                    // never filled. Two ends computing different worlds would
                    // show up here first.
                    None => warn!("a patch took away nothing at {tile}"),
                }
            }
        }
    }
}

/// A take the server never echoed was refused -- somebody else got there
/// first -- so what this client removed for it is put back.
fn give_up_waiting(
    time: Res<Time>,
    mut pending: ResMut<Pending>,
    heard: Res<Heard>,
    mut harvested: ResMut<Harvested>,
    mut mined: ResMut<Mined>,
    mut felled: ResMut<Felled>,
    mut gone: ResMut<Gone>,
    mut restream: MessageWriter<Restream>,
) {
    let now = time.elapsed_secs_f64();
    let mut refused = HashSet::new();
    pending.0.retain(|tile, sent| {
        let waiting = now - *sent < PATIENCE;
        if !waiting {
            refused.insert(ChunkCoord::from_tile(*tile));
        }
        waiting
    });
    for chunk in refused {
        let still = |tile: IVec2| heard.0.contains(&tile) || pending.0.contains_key(&tile);
        if let_go(
            chunk,
            still,
            harvested.bypass_change_detection(),
            mined.bypass_change_detection(),
            felled.bypass_change_detection(),
            gone.bypass_change_detection(),
        ) {
            harvested.set_changed();
            mined.set_changed();
            felled.set_changed();
            gone.set_changed();
            restream.write(Restream(chunk));
        }
    }
}

/// Drops every entry in `chunk` that is not `still` taken; true if any went.
fn let_go(
    chunk: ChunkCoord,
    still: impl Fn(IVec2) -> bool,
    harvested: &mut Harvested,
    mined: &mut Mined,
    felled: &mut Felled,
    gone: &mut Gone,
) -> bool {
    let kept = |tile: IVec2| ChunkCoord::from_tile(tile) != chunk || still(tile);
    let count = |h: &Harvested, m: &Mined, f: &Felled, g: &Gone| {
        h.0.len() + m.0.len() + f.0.len() + g.0.len()
    };
    let before = count(harvested, mined, felled, gone);
    harvested.0.retain(|tile, _| kept(*tile));
    mined.0.retain(|tile, _| kept(*tile));
    gone.0.retain(|tile| kept(*tile));
    felled
        .0
        .retain(|cell, _| kept(world_to_tile(roots_at(*cell))));
    count(harvested, mined, felled, gone) < before
}

/// Tells the server how far into a tree this client's axe is.
fn send_notches(
    mut struck: MessageReader<Struck>,
    mut sender: Query<&mut MessageSender<Notch>, With<Connected>>,
) {
    let notches: Vec<Notch> = struck
        .read()
        .map(|blow| Notch {
            at: roots_at(blow.cell),
            blows: blow.blows,
        })
        .collect();
    let Ok(mut sender) = sender.single_mut() else {
        return;
    };
    for notch in notches {
        sender.send::<GameChannel>(notch);
    }
}

/// Carries on from a notch somebody else cut. Only ever forward: this
/// client's own blows come back as the same count, a round trip late.
fn hear_notched(
    mut commands: Commands,
    mut receivers: Query<&mut MessageReceiver<Notched>>,
    mut cuts: ResMut<Cuts>,
    standing: Query<(Entity, &Rooted), Without<Falling>>,
) {
    for mut receiver in receivers.iter_mut() {
        for notched in receiver.receive() {
            let Some(Was::Tree(cell)) = stood_on(notched.tile) else {
                continue;
            };
            let tree = standing.iter().find(|(_, rooted)| rooted.cell == cell);
            let drawn = tree.map(|(_, rooted)| rooted.drawing);
            let Some(cut) = carry_on(notched.blows, cuts.0.get(&cell).copied(), drawn) else {
                continue;
            };
            cuts.0.insert(cell, cut);
            if let Some((entity, _)) = tree {
                commands.entity(entity).insert(cut);
            }
        }
    }
}

/// The cut a notch of `blows` leaves, if it is further than the one `held`.
/// Priced at the drawing the first blow landed on, as a local felling is.
fn carry_on(blows: u32, held: Option<Cut>, drawn: Option<u32>) -> Option<Cut> {
    if held.is_some_and(|cut| cut.blows >= blows) {
        return None;
    }
    Some(Cut {
        blows,
        side: held.map(|cut| cut.side).unwrap_or_default(),
        drawing: held.map(|cut| cut.drawing).or(drawn)?,
    })
}

/// The middle of a tile, in world pixels, which is what the server turns back
/// into a tile.
fn middle_of(tile: IVec2) -> Vec2 {
    (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32
}

/// Tells the server what this client's work finished off.
fn send_took(
    time: Res<Time>,
    mut pending: ResMut<Pending>,
    mut toppled: MessageReader<Toppled>,
    mut broke: MessageReader<Broke>,
    mut picked: MessageReader<Harvest>,
    mut collected: MessageReader<Collected>,
    mut carved: MessageReader<Carved>,
    mut turned: MessageReader<Turned>,
    mut sender: Query<&mut MessageSender<Took>, With<Connected>>,
) {
    // Read to the end whether or not there is a server, or the next frame
    // reports work that is already done.
    let took: Vec<Took> = toppled
        .read()
        .map(|tree| Took {
            deed: Deed::Chop,
            // The trunk, not the cell: the wire speaks in world pixels, and
            // the server finds the cell back from the position.
            at: roots_at(tree.cell),
        })
        .chain(broke.read().map(|stone| Took {
            deed: Deed::Mine,
            at: middle_of(stone.tile),
        }))
        .chain(picked.read().map(|plant| Took {
            deed: Deed::Harvest,
            at: middle_of(plant.tile),
        }))
        .chain(collected.read().map(|bird| Took {
            deed: Deed::Collect,
            // Where it was born rather than where it was caught: the server
            // has no copy of the flight in between.
            at: middle_of(bird.born),
        }))
        .chain(carved.read().map(|shell| Took {
            deed: Deed::Collect,
            at: middle_of(shell.born),
        }))
        // Where the hole is rather than where the worm was born: the hoe is
        // swung at the hole, and it is the hole the server looks for.
        .chain(turned.read().map(|run| Took {
            deed: Deed::Till,
            at: run.at,
        }))
        .collect();

    let Ok(mut sender) = sender.single_mut() else {
        // Offline or not yet connected; the work still happened locally.
        return;
    };
    for took in took {
        pending
            .0
            .insert(world_to_tile(took.at), time.elapsed_secs_f64());
        sender.send::<GameChannel>(took);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(what: impl Fn(IVec2) -> bool) -> IVec2 {
        (-200..200)
            .flat_map(|y| (-200..200).map(move |x| IVec2::new(x, y)))
            .find(|tile| what(*tile))
            .expect("nothing of the kind in a hundred and sixty thousand tiles")
    }

    /// The three are told apart by asking generation, so each has to answer
    /// for its own kind and for no other.
    #[test]
    fn a_tile_is_sorted_into_the_set_it_belongs_to() {
        assert!(matches!(stood_on(first(has_plant)), Some(Was::Plant)));
        assert!(matches!(
            stood_on(first(|tile| stone_at(tile).is_some())),
            Some(Was::Stone)
        ));

        let cell = (-40..40)
            .flat_map(|y| (-40..40).map(move |x| IVec2::new(x, y)))
            .find(|cell| tree_at(*cell).is_some())
            .expect("no tree in six thousand cells");
        let trunk = world_to_tile(roots_at(cell));
        assert!(matches!(stood_on(trunk), Some(Was::Tree(found)) if found == cell));
    }

    /// The server turns a position back into a tile, so the middle of one has
    /// to land in the tile it names -- the edge would round either way.
    #[test]
    fn the_middle_of_a_tile_is_in_that_tile() {
        for tile in [
            IVec2::new(0, 0),
            IVec2::new(-1, 4),
            IVec2::new(37, -19),
            IVec2::new(-70, -70),
        ] {
            assert_eq!(world_to_tile(middle_of(tile)), tile);
        }
    }

    /// A creature is named by the tile it was born on, and the patch that
    /// takes it away carries that tile -- so the sorter has to recognise one.
    #[test]
    fn a_tile_a_creature_came_from_is_sorted_as_one() {
        let tile = first(creature_at);
        assert!(matches!(stood_on(tile), Some(Was::Creature)));
    }

    /// Asked after the rooted things, so a bird standing where a flower grows
    /// does not make picking the flower take the bird away instead.
    #[test]
    fn what_is_rooted_answers_before_what_walks() {
        let both = (-400..400)
            .flat_map(|y| (-400..400).map(move |x| IVec2::new(x, y)))
            .find(|tile| creature_at(*tile) && has_plant(*tile));
        if let Some(tile) = both {
            assert!(matches!(stood_on(tile), Some(Was::Plant)));
        }
    }

    /// A tile beside a trunk is not the trunk. Without the check the patch
    /// would fell a tree a tile away from the one that was cut.
    #[test]
    fn a_tile_next_to_a_trunk_is_not_the_trunk() {
        let cell = (-40..40)
            .flat_map(|y| (-40..40).map(move |x| IVec2::new(x, y)))
            .find(|cell| tree_at(*cell).is_some())
            .expect("no tree in six thousand cells");
        let trunk = world_to_tile(roots_at(cell));

        for step in [IVec2::X, IVec2::Y, -IVec2::X, -IVec2::Y] {
            assert!(
                !matches!(stood_on(trunk + step), Some(Was::Tree(_))),
                "the tile {step} from the trunk answered as the trunk"
            );
        }
    }

    #[test]
    fn what_the_server_let_grow_back_grows_back_here() {
        let flower = first(has_plant);
        let chunk = ChunkCoord::from_tile(flower);
        let picked_here =
            first(|tile| has_plant(tile) && tile != flower && ChunkCoord::from_tile(tile) == chunk);
        let elsewhere = first(|tile| has_plant(tile) && ChunkCoord::from_tile(tile) != chunk);

        let mut harvested = Harvested::default();
        harvested
            .0
            .extend([(flower, 0), (picked_here, 0), (elsewhere, 0)]);
        let went = let_go(
            chunk,
            |tile| tile == picked_here,
            &mut harvested,
            &mut Mined::default(),
            &mut Felled::default(),
            &mut Gone::default(),
        );

        assert!(went);
        assert!(
            !harvested.0.contains_key(&flower),
            "a regrown flower stayed picked"
        );
        assert!(
            harvested.0.contains_key(&picked_here),
            "a pick not yet echoed was undone"
        );
        assert!(
            harvested.0.contains_key(&elsewhere),
            "a patch reached outside its chunk"
        );
    }

    #[test]
    fn a_patch_that_changes_nothing_restreams_nothing() {
        let flower = first(has_plant);
        let mut harvested = Harvested::default();
        harvested.0.insert(flower, 0);
        assert!(!let_go(
            ChunkCoord::from_tile(flower),
            |tile| tile == flower,
            &mut harvested,
            &mut Mined::default(),
            &mut Felled::default(),
            &mut Gone::default(),
        ));
    }

    fn waiting_on(flower: IVec2, heard: bool) -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .insert_resource(Pending(HashMap::from_iter([(flower, 0.0)])))
            .insert_resource(Heard(match heard {
                true => HashSet::from_iter([flower]),
                false => HashSet::default(),
            }))
            .insert_resource(Harvested(HashMap::from_iter([(flower, 0)])))
            .init_resource::<Mined>()
            .init_resource::<Felled>()
            .init_resource::<Gone>()
            .add_message::<Restream>()
            .add_systems(Update, give_up_waiting);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f64(PATIENCE + 1.0));
        app.update();
        app
    }

    #[test]
    fn a_take_the_server_never_echoed_is_put_back() {
        let flower = first(has_plant);
        let app = waiting_on(flower, false);
        assert!(!app.world().resource::<Harvested>().0.contains_key(&flower));
        assert!(
            app.world().resource::<Pending>().0.is_empty(),
            "a refusal was waited on forever"
        );
    }

    #[test]
    fn a_take_the_server_agreed_with_stays_taken() {
        let flower = first(has_plant);
        let app = waiting_on(flower, true);
        assert!(app.world().resource::<Harvested>().0.contains_key(&flower));
    }

    #[test]
    fn a_notch_only_ever_carries_a_felling_forward() {
        let held = Cut {
            blows: 4,
            side: crate::scenery::tree::Side::East,
            drawing: 2,
        };
        assert!(
            carry_on(4, Some(held), Some(9)).is_none(),
            "an echo moved the notch"
        );
        assert!(
            carry_on(3, Some(held), Some(9)).is_none(),
            "a stale count wound it back"
        );

        let further = carry_on(6, Some(held), Some(9)).expect("a further notch was ignored");
        assert_eq!(further.blows, 6);
        assert_eq!(further.drawing, 2, "the felling was repriced mid-way");

        let fresh = carry_on(2, None, Some(9)).expect("somebody else's notch was ignored");
        assert_eq!(fresh.drawing, 9);
        assert!(
            carry_on(2, None, None).is_none(),
            "a notch on a tree nobody can see was priced"
        );
    }
}
