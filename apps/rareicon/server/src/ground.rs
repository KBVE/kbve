//! Everywhere the world differs from what generation says, in memory. A link
//! is told about the chunks within [`TOLD_WITHIN`] of its bodies; one that
//! changes behind its back is remembered as stale, so walking back to it is
//! news.

use bevy::ecs::system::SystemParam;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::{Deed, Driven, Patch, Position, REACH_SLACK, Took};
use rareicon_world::Overlay;
use rareicon_world::chunk::ChunkCoord;
use rareicon_world::props::{
    Stones, Taken, Today, done_growing, grown_back, picked_over, trunk_cell,
};
use rareicon_world::transport::cart::{self, CartPose};

use crate::hours::Hours;

/// The server's copy, which is the only authoritative one.
#[derive(Resource, Default, Deref, DerefMut)]
pub struct Ground(pub Overlay);

thread_local! {
    /// Each thread's own: `navigate` steps bodies on several at once.
    static STONES: std::cell::RefCell<Stones> = std::cell::RefCell::default();
}

/// What has been felled and mined, as of now: what every body the server walks
/// is kept off scenery by.
#[derive(SystemParam)]
pub struct Footing<'w, 's> {
    ground: Res<'w, Ground>,
    hours: Res<'w, Hours>,
    carts: Query<'w, 's, &'static CartPose>,
    laid: Query<'w, 's, &'static rareicon_world::vessel::Laid>,
}

impl Footing<'_, '_> {
    pub fn today(&self) -> Today<'_> {
        Today {
            overlay: &self.ground,
            now: self.hours.0,
        }
    }

    /// `at`, feet `feet` wide, pushed out of any cart it stands in, wherever
    /// that cart has been pulled to, and round any barrel set down.
    pub fn clear_of_goods(&self, at: Vec2, feet: f32) -> Vec2 {
        let at = cart::clear_of_carts(
            at,
            feet,
            cart::standing_by(|id| self.carts.iter().find(|pose| pose.cart == id).copied()),
        );
        rareicon_world::vessel::clear_of_laid(
            at,
            feet,
            || rareicon_world::structures::storey_at(at),
            self.laid.iter(),
        )
    }

    /// Whether feet `feet` wide at `at` stand in a cart or a barrel set down.
    pub fn in_goods(&self, at: Vec2, feet: f32) -> bool {
        self.clear_of_goods(at, feet) != at
    }
}

impl Taken for Footing<'_, '_> {
    fn mined(&self, tile: IVec2) -> bool {
        self.today().mined(tile)
    }

    fn trunk(&self, cell: IVec2, tree: u32) -> Option<u32> {
        self.today().trunk(cell, tree)
    }

    fn stone_feet(&self, at: Vec2, reach: f32, out: &mut Vec<(IVec2, Vec2, Vec2)>) {
        STONES.with_borrow_mut(|stones| stones.near(at, reach, out));
    }
}

/// Chunks, Chebyshev, around a body that its link is kept told about. One
/// past what the client streams, so a chunk has arrived before it is drawn.
const TOLD_WITHIN: i32 = 2;

/// What a link has been told. On the link, so a client that goes takes its
/// own entry with it.
#[derive(Component, Default)]
struct Told {
    /// Chunks whose latest this link has.
    current: HashSet<ChunkCoord>,
    /// Chunks it was told about that have since changed out of its sight.
    stale: HashSet<ChunkCoord>,
}

impl Told {
    /// The chunks this link must be sent now, marked as sent.
    fn owed(
        &mut self,
        around: &HashSet<ChunkCoord>,
        moved: &[ChunkCoord],
        differs: impl Fn(ChunkCoord) -> bool,
    ) -> Vec<ChunkCoord> {
        let mut owed = Vec::new();
        for coord in moved {
            if around.contains(coord) {
                owed.push(*coord);
            } else if self.current.remove(coord) {
                self.stale.insert(*coord);
            }
        }
        for coord in around {
            if !owed.contains(coord)
                && !self.current.contains(coord)
                && (differs(*coord) || self.stale.contains(coord))
            {
                owed.push(*coord);
            }
        }
        for coord in &owed {
            self.current.insert(*coord);
            self.stale.remove(coord);
        }
        owed
    }
}

pub struct GroundPlugin;

/// Where clients are sent the patches, for whatever has to be heard after one.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Telling;

impl Plugin for GroundPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ground>()
            .init_resource::<crate::cracks::Cracks>()
            .add_message::<Worked>()
            // Catching up first, so a client is never sent a change to a
            // chunk it has not heard of. After the swings, so a last blow
            // heard on a tick is counted before the break.
            .add_systems(
                Update,
                (
                    hear_took.after(crate::deeds::hear_deeds),
                    grow_back,
                    tell.in_set(Telling),
                )
                    .chain(),
            );
    }
}

/// A finished deed that was near enough to be believed, for whatever else it
/// took away. The overlay only knows what generation grew; a body lying in the
/// world is `beasts`', and this is how it hears that one was worked over.
#[derive(Message, Clone, Copy, Debug)]
pub struct Worked {
    pub deed: mmorpg_net::dim2::Deed,
    pub at: Vec2,
}

/// Records what a finished deed took out of the world, checked as hard as
/// `deeds` checks the attempt: a client may send only this.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hear_took(
    mut ground: ResMut<Ground>,
    mut cracks: ResMut<crate::cracks::Cracks>,
    notches: Res<crate::notches::Notches>,
    mut reaped: MessageWriter<crate::payout::Reaped>,
    mut worked: MessageWriter<Worked>,
    hours: Res<Hours>,
    ledger: Res<crate::payout::Ledger>,
    players: Query<(&mmorpg_net::PlayerId, &ControlledBy)>,
    mut links: Query<(Entity, &mut MessageReceiver<Took>)>,
    bodies: Query<(&ControlledBy, &Position, Option<&mmorpg_net::dim2::Wearing>), With<Driven>>,
    lying: Query<(&mmorpg_net::dim2::Beast, &Position), With<crate::beasts::Slain>>,
) {
    // The driven body: a party's companions answer to the same link.
    let standing: HashMap<Entity, (Vec2, mmorpg_net::dim2::Held, u32)> = bodies
        .iter()
        .map(|(owner, at, held)| {
            let bite = crate::tools::bite(held);
            let held = crate::pack::hands(held);
            (owner.owner, (at.0, held, bite))
        })
        .collect();

    for (link, mut receiver) in links.iter_mut() {
        let standing = standing.get(&link).copied();

        for took in receiver.receive() {
            let Some((standing, held, bite)) = standing else {
                debug!("an outcome arrived from a client with no body: {took:?}");
                continue;
            };
            if !held.suits(took.deed) {
                debug!(
                    "refused {:?} at {}: nothing in hand for it",
                    took.deed, took.at
                );
                continue;
            }
            let Some(reach) = worked_at(took, lying.iter().map(|(beast, at)| (beast.born, at.0)))
            else {
                debug!("refused a pickup at {}: no body lies there", took.at);
                continue;
            };
            if !reach.in_reach_from(standing, hours.0) {
                debug!(
                    "refused {:?} at {}: {} away",
                    took.deed,
                    took.at,
                    standing.distance(took.at)
                );
                continue;
            }
            worked.write(Worked {
                deed: took.deed,
                at: took.at,
            });
            // A worm's hole is not in the overlay, so it is paid here, where
            // its body is found, rather than past `prop_at` below.
            if took.deed == Deed::Till
                && lying.iter().any(|(beast, at)| {
                    beast.npc.has(rareicon_world::sheet::Trait::Burrows)
                        && at.0.distance(took.at) <= Deed::Till.reach() + REACH_SLACK
                })
                && let Some(earned) = crate::payout::earned_by(
                    took.deed,
                    rareicon_world::chunk::world_to_tile(took.at),
                    took.at,
                    &ground,
                    hours.0,
                    None,
                )
            {
                reaped.write(crate::payout::Reaped {
                    link,
                    earned,
                    tile: rareicon_world::chunk::world_to_tile(took.at),
                    at: took.at,
                });
            }
            let Some(what) = crate::deeds::prop_at(took.deed, took.at, &ground, hours.0) else {
                // Either nothing was ever there, or somebody else took it
                // first. The second is the ordinary race and not a fault.
                debug!("refused {:?} at {}: nothing to take", took.deed, took.at);
                continue;
            };
            let player = players
                .iter()
                .find(|(_, by)| by.owner == link)
                .map(|(player, _)| player.0);
            if crate::payout::node_of(took.deed, what, &ground, hours.0)
                .is_some_and(|node| !crate::payout::may_work(&ledger, player, node))
            {
                debug!("refused {:?} at {}: not levelled", took.deed, took.at);
                continue;
            }
            if !earned(
                took.deed,
                what,
                bite,
                &mut cracks,
                &notches,
                &ground,
                hours.0,
            ) {
                debug!("refused {:?} at {}: not struck enough", took.deed, took.at);
                continue;
            }
            let body = (took.deed == Deed::Collect)
                .then(|| {
                    let born = rareicon_world::chunk::world_to_tile(took.at);
                    lying.iter().find(|(beast, _)| beast.born == born)
                })
                .flatten()
                .map(|(beast, _)| beast.npc);
            if let Some(earned) =
                crate::payout::earned_by(took.deed, what, took.at, &ground, hours.0, body)
            {
                reaped.write(crate::payout::Reaped {
                    link,
                    earned,
                    tile: what,
                    at: took.at,
                });
            }
            take(&mut ground, took.deed, what, hours.0.day());
        }
    }
}

/// Takes what `deed` finished on `what` out of the world: a fruit tree is
/// picked, and stands.
fn take(ground: &mut Ground, deed: Deed, what: IVec2, day: u32) {
    if deed == Deed::Harvest && trunk_cell(what).is_some() {
        ground.pick(what, day);
    } else {
        ground.remove(what, day);
    }
}

/// Where the thing a [`Took`] names lies, which is what has to be in reach: a
/// creature is named by the tile it was born on. `None` where no body lies.
fn worked_at(took: Took, mut lying: impl Iterator<Item = (IVec2, Vec2)>) -> Option<Took> {
    if took.deed != Deed::Collect {
        return Some(took);
    }
    let born = rareicon_world::chunk::world_to_tile(took.at);
    let (_, at) = lying.find(|(was, _)| *was == born)?;
    Some(Took {
        deed: took.deed,
        at,
    })
}

/// Whether the work a client says finished `tile` was done where this end
/// could count its blows.
fn earned(
    deed: Deed,
    tile: IVec2,
    bite: u32,
    cracks: &mut crate::cracks::Cracks,
    notches: &crate::notches::Notches,
    ground: &Ground,
    now: rareicon_world::WorldTime,
) -> bool {
    match deed {
        Deed::Mine => {
            if cracks.struck(tile) < crate::payout::blows_at(tile, bite) {
                return false;
            }
            cracks.broken(tile);
            true
        }
        Deed::Chop => notches.struck(tile) >= crate::labour::blows_for(deed, tile, 0, now, ground),
        _ => true,
    }
}

/// Lets the world take its own ground back, stumps and feedings both, and
/// tells every client. On the day turning: both sweeps walk the whole
/// overlay.
pub(crate) fn grow_back(
    mut ground: ResMut<Ground>,
    hours: Res<Hours>,
    mut last: Local<Option<u32>>,
) {
    let day = hours.0.day();
    if *last == Some(day) {
        return;
    }
    *last = Some(day);

    let now = hours.0;
    ground.regrow(|tile, went, fed| grown_back(tile, went, fed, now));
    ground.sweep_fed(|tile, days, went| done_growing(tile, now, days, went));
    ground.sweep_picked(|tile, day| picked_over(tile, day, now));
}

/// Gives a cell growing weather, and answers with what it now has. Here and
/// only here; the client is told the number.
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "the seam fertiliser lands on; nothing hands any out yet"
    )
)]
pub fn feed(ground: &mut Ground, trunk: IVec2, days: f32) -> f32 {
    ground.feed(trunk, days)
}

/// Sends each link the chunks around its bodies it has not heard the latest of.
fn tell(
    mut commands: Commands,
    mut ground: ResMut<Ground>,
    bodies: Query<(&ControlledBy, &Position)>,
    mut links: Query<(Entity, &mut MessageSender<Patch>, Option<&mut Told>)>,
    mut moved: Local<Vec<ChunkCoord>>,
    mut around: Local<HashMap<Entity, HashSet<ChunkCoord>>>,
) {
    moved.clear();
    moved.extend(ground.changed());
    gather(
        &mut around,
        bodies.iter().map(|(owner, at)| (owner.owner, at.0)),
    );
    let nowhere = HashSet::default();
    for (link, mut sender, told) in links.iter_mut() {
        let near = around.get(&link).unwrap_or(&nowhere);
        let differs = |coord| ground.chunk(coord).is_some();
        let owed = match told {
            Some(mut told) => told.owed(near, &moved, differs),
            None => {
                let mut told = Told::default();
                let owed = told.owed(near, &moved, differs);
                commands.entity(link).insert(told);
                owed
            }
        };
        for coord in owed {
            sender.send::<GameChannel>(patch(&ground, coord));
        }
    }
    if !moved.is_empty() {
        ground.settled();
    }
}

/// Refills `around` with the chunks within [`TOLD_WITHIN`] of each link's
/// bodies, keeping the sets' memory from tick to tick.
fn gather(
    around: &mut HashMap<Entity, HashSet<ChunkCoord>>,
    bodies: impl IntoIterator<Item = (Entity, Vec2)>,
) {
    around.values_mut().for_each(HashSet::clear);
    for (owner, at) in bodies {
        let centre = ChunkCoord::from_world(at);
        let near = around.entry(owner).or_default();
        for y in -TOLD_WITHIN..=TOLD_WITHIN {
            for x in -TOLD_WITHIN..=TOLD_WITHIN {
                near.insert(ChunkCoord(centre.0 + IVec2::new(x, y)));
            }
        }
    }
    around.retain(|_, near| !near.is_empty());
}

/// One chunk, as it goes on the wire. One with no bucket is sent empty: that
/// it went back is news.
fn patch(ground: &Ground, coord: ChunkCoord) -> Patch {
    Patch {
        chunk: coord.0,
        bucket: ground.chunk(coord).cloned().unwrap_or_default(),
        placed: ground.things(coord),
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::IVec2;

    use super::*;

    #[test]
    fn a_stone_is_broken_by_blows_this_end_counted() {
        let mut cracks = crate::cracks::Cracks::default();
        let notches = crate::notches::Notches::default();
        let ground = Ground::default();
        let now = Default::default();
        let tile = IVec2::new(5, 5);
        let earned = |deed, cracks: &mut _| earned(deed, tile, 0, cracks, &notches, &ground, now);
        assert!(
            !earned(Deed::Mine, &mut cracks),
            "a client said a stone broke and it went"
        );
        for _ in 0..crate::payout::blows_at(tile, 0) {
            cracks.strike(tile);
        }
        assert!(earned(Deed::Mine, &mut cracks));
        assert_eq!(cracks.struck(tile), 0, "the count outlived the stone");
        assert!(earned(Deed::Harvest, &mut cracks));
    }

    /// The tile is one a vein stands on, so the common pick's blows round to
    /// something a better pick can save.
    #[test]
    fn a_better_pick_breaks_a_vein_in_fewer_blows() {
        let tile = (-300..300)
            .flat_map(|y| (-300..300).map(move |x| IVec2::new(x, y)))
            .find(|tile| rareicon_world::props::stone_node(*tile) == Some("iron-vein"))
            .expect("no iron");
        let mut cracks = crate::cracks::Cracks::default();
        let notches = crate::notches::Notches::default();
        let ground = Ground::default();
        let now = Default::default();
        let needs = crate::payout::blows_at(tile, 2);
        assert!(needs < crate::payout::blows_at(tile, 0));
        for _ in 0..needs {
            cracks.strike(tile);
        }
        assert!(
            !earned(Deed::Mine, tile, 0, &mut cracks, &notches, &ground, now),
            "a common pick broke it in the blows of an iron one"
        );
        assert!(earned(
            Deed::Mine,
            tile,
            2,
            &mut cracks,
            &notches,
            &ground,
            now
        ));
    }

    #[test]
    fn a_harvested_tree_is_picked_and_a_felled_one_is_gone() {
        use rareicon_world::props::{tree_at, trunk_tile};
        let cell = (0..400)
            .map(|x| IVec2::new(x, 7))
            .find(|cell| tree_at(*cell).is_some())
            .expect("no tree along four hundred cells");
        let trunk = trunk_tile(cell);
        let mut ground = Ground::default();
        take(&mut ground, Deed::Harvest, trunk, 6);
        assert_eq!(ground.picked_on(trunk), Some(6));
        assert!(!ground.removed(trunk), "picking felled the tree");
        take(&mut ground, Deed::Chop, trunk, 7);
        assert_eq!(ground.removed_on(trunk), Some(7));
    }

    #[test]
    fn a_tree_falls_by_blows_this_end_counted() {
        use rareicon_world::props::{tree_at, trunk_tile};

        let cell = (0..400)
            .map(|x| IVec2::new(x, 7))
            .find(|cell| tree_at(*cell).is_some())
            .expect("no tree along four hundred cells");
        let tile = trunk_tile(cell);
        let mut cracks = crate::cracks::Cracks::default();
        let mut notches = crate::notches::Notches::default();
        let ground = Ground::default();
        let now = Default::default();
        let needs = crate::labour::blows_for(Deed::Chop, tile, 0, now, &ground);

        assert!(
            !earned(Deed::Chop, tile, 0, &mut cracks, &notches, &ground, now),
            "a client said a tree fell and it went"
        );
        for _ in 0..needs {
            notches.strike(tile);
        }
        assert!(earned(
            Deed::Chop,
            tile,
            0,
            &mut cracks,
            &notches,
            &ground,
            now
        ));
    }

    #[test]
    fn a_patch_carries_what_the_chunk_lost() {
        let mut ground = Ground::default();
        let tile = IVec2::new(37, -19);
        ground.remove(tile, 0);

        let coord = ChunkCoord::from_tile(tile);
        let patch = patch(&ground, coord);
        assert_eq!(patch.chunk, coord.0);
        assert!(patch.bucket.removed.contains_key(&tile));
    }

    /// A chunk nobody has touched still has to be sendable: a client is caught
    /// up on the chunks that differ, and one that stopped differing is news of
    /// the same kind.
    #[test]
    fn a_chunk_with_nothing_in_it_is_an_empty_patch() {
        let ground = Ground::default();
        let patch = patch(&ground, ChunkCoord(IVec2::new(4, 4)));
        assert!(patch.bucket.is_clean());
        assert!(patch.placed.is_empty());
    }

    #[test]
    fn a_body_is_picked_up_where_it_lies_and_not_where_it_was_born() {
        let born = Vec2::new(8.0, 8.0);
        let fell = Vec2::new(400.0, 8.0);
        let took = Took {
            deed: Deed::Collect,
            at: born,
        };
        let lying = || [(rareicon_world::chunk::world_to_tile(born), fell)].into_iter();

        let reach = worked_at(took, lying()).expect("the body lies there");
        assert!(reach.in_reach_from(fell, Default::default()));
        assert!(
            !reach.in_reach_from(born, Default::default()),
            "picked up from its birthplace"
        );
        assert_eq!(
            worked_at(took, std::iter::empty()),
            None,
            "picked up a body that is not there"
        );
    }

    /// A deed generation knows nothing about must not take anything away.
    /// Before `prop_at` answered `None` for those, this took the tile at the
    /// origin out of the world every time somebody stepped through a gate.
    #[test]
    fn stepping_through_a_gate_takes_nothing() {
        let ground = Ground::default();
        for deed in [
            mmorpg_net::dim2::Deed::Enter,
            mmorpg_net::dim2::Deed::Collect,
            mmorpg_net::dim2::Deed::Till,
        ] {
            assert!(
                crate::deeds::prop_at(deed, Vec2::ZERO, &ground, Default::default()).is_none(),
                "{deed:?}"
            );
        }
    }

    /// The dirty set is what the sender reads, so it has to name the chunk the
    /// tile belongs to rather than the tile.
    #[test]
    fn what_changed_is_reported_by_chunk() {
        let mut ground = Ground::default();
        let tile = IVec2::new(-70, 33);
        ground.remove(tile, 0);

        let moved: Vec<ChunkCoord> = ground.changed().collect();
        assert_eq!(moved, vec![ChunkCoord::from_tile(tile)]);

        ground.settled();
        assert_eq!(ground.changed().count(), 0, "a change reported twice");
    }

    fn chunks(coords: &[(i32, i32)]) -> HashSet<ChunkCoord> {
        coords
            .iter()
            .map(|(x, y)| ChunkCoord(IVec2::new(*x, *y)))
            .collect()
    }

    #[test]
    fn a_link_hears_of_what_is_near_it_and_not_of_what_is_far() {
        let mut told = Told::default();
        let near = chunks(&[(0, 0)]);
        let far = ChunkCoord(IVec2::new(9, 9));
        let owed = told.owed(&near, &[ChunkCoord(IVec2::ZERO), far], |_| true);
        assert_eq!(owed, vec![ChunkCoord(IVec2::ZERO)]);
        assert!(told.owed(&near, &[], |_| true).is_empty(), "told twice");
    }

    #[test]
    fn walking_up_to_a_changed_chunk_is_news_even_when_it_went_back() {
        let mut told = Told::default();
        let here = ChunkCoord(IVec2::ZERO);
        told.owed(&chunks(&[(0, 0)]), &[here], |_| true);

        // It changes while the link is away, back to what generation says.
        told.owed(&chunks(&[(5, 5)]), &[here], |_| false);
        let owed = told.owed(&chunks(&[(0, 0)]), &[], |_| false);
        assert_eq!(owed, vec![here], "the hole outlived the chunk growing back");
    }

    #[test]
    fn what_a_link_is_near_is_only_what_its_bodies_are_near_this_tick() {
        let walker = Entity::from_raw_u32(1).unwrap();
        let gone = Entity::from_raw_u32(2).unwrap();
        let here = ChunkCoord::from_world(Vec2::ZERO);
        let mut around = HashMap::default();
        gather(&mut around, [(walker, Vec2::ZERO), (gone, Vec2::ZERO)]);
        assert!(around[&walker].contains(&here));

        gather(&mut around, [(walker, Vec2::splat(100_000.0))]);
        assert!(!around[&walker].contains(&here), "last tick's chunks kept");
        assert!(!around.contains_key(&gone), "a link with no bodies kept");
    }

    #[test]
    fn a_chunk_that_differs_is_caught_up_on_arrival() {
        let mut told = Told::default();
        let owed = told.owed(&chunks(&[(3, 3)]), &[], |coord| coord.0 == IVec2::new(3, 3));
        assert_eq!(owed, vec![ChunkCoord(IVec2::new(3, 3))]);
    }
}
