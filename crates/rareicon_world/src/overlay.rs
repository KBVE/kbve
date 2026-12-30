//! Where the world stops being a function: what players changed of what
//! generation says, kept over it so untouched world costs no storage and no
//! packet.
//!
//! Removed and fed are bounded by what was generated, and expire. Worked is
//! bounded by the ground touched. Placed is unbounded, with an identity, an
//! owner and a footprint of its own.
//!
//! Where building is *allowed* is not decided here, only who owns a tile.

use std::collections::{HashMap, HashSet};

use bevy_math::IVec2;

use crate::chunk::ChunkCoord;

/// How ground was changed by hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Worked {
    /// Turned over for planting. Still ground, and still walkable.
    Tilled,
    /// Taken down, in steps. Deep enough is a hole rather than a dip, and what
    /// counts as deep is the caller's to say -- this carries the number.
    Dug(u8),
    /// Built up, in the same steps. What fills a pond edge or levels a slope.
    Filled(u8),
}

/// What somebody put somewhere. Every kind needs art at one end and a rule at
/// the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Made {
    /// A tree somebody planted, as against one that grew.
    Sapling,
    /// A piece of wall. Solid, and the first thing with a footprint wider than
    /// the tile it is keyed by.
    Wall,
    /// A floor. Walkable, and what makes the ground under it nobody else's.
    Floor,
}

/// The server's name for one placed thing. Never computed from a coordinate,
/// which cannot tell a wall from the one that replaced it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PlacedId(pub u64);

/// One thing somebody put in the world.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Placed {
    /// What it is.
    pub what: Made,
    /// Whose it is, by the same player id the wire uses.
    pub by: u64,
    /// Every tile it stands on, so a footprint may be any shape and cross a
    /// chunk edge.
    pub covers: Vec<IVec2>,
}

/// Why a change was not made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Something is already standing there.
    Occupied,
    /// Somebody else's, and not the asker's to change.
    NotYours,
    /// Nothing there to change.
    Nothing,
}

/// One chunk's worth of difference from what generation says: how the world
/// streams and is sent.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Bucket {
    /// Generated props that are gone, by the cell generation named them at,
    /// and the day each went. The day is not decoration: a felled tree grows
    /// back, and what decides when is how long ago it fell.
    pub removed: HashMap<IVec2, u32>,
    /// Growing weather given by hand, in days of it, by the tile the thing
    /// stands on: never by lattice cell, which lands in the wrong chunk. A
    /// total, two doses being their sum.
    pub grown: HashMap<IVec2, f32>,
    /// Ground worked by hand, by tile.
    pub worked: HashMap<IVec2, Worked>,
    /// Which placed thing covers each tile. The things themselves are held
    /// once by the overlay, since one of them may cover tiles in two chunks.
    pub covered: HashMap<IVec2, PlacedId>,
}

impl Bucket {
    /// Whether this chunk differs from generation at all.
    ///
    /// An emptied bucket is dropped rather than kept, so that the cost of a
    /// chunk somebody visited and left as they found it goes back to nothing.
    pub fn is_clean(&self) -> bool {
        self.removed.is_empty()
            && self.grown.is_empty()
            && self.worked.is_empty()
            && self.covered.is_empty()
    }
}

/// Everywhere the world differs from what generation says. Owned by the
/// server, mirrored by each client for the chunks it is near.
#[derive(Clone, Debug, Default)]
pub struct Overlay {
    chunks: HashMap<ChunkCoord, Bucket>,
    placed: HashMap<PlacedId, Placed>,
    /// Chunks changed since they were last dealt with. See [`Overlay::changed`].
    dirty: HashSet<ChunkCoord>,
    next: u64,
    /// The day each fruit tree was last picked, by its trunk tile. The
    /// authority's alone: never sent, never saved.
    picked: HashMap<IVec2, u32>,
}

impl Overlay {
    /// Whether the generated prop at `cell` has been taken away.
    pub fn removed(&self, cell: IVec2) -> bool {
        self.removed_on(cell).is_some()
    }

    /// The day the generated prop at `cell` was taken away, if it was.
    pub fn removed_on(&self, cell: IVec2) -> Option<u32> {
        self.bucket(cell)
            .and_then(|bucket| bucket.removed.get(&cell))
            .copied()
    }

    /// Records that a generated prop went on `day`, replacing an older
    /// record. False if there already was one. Whether anything is standing
    /// is the caller's to ask first; see `props::standing`.
    pub fn remove(&mut self, cell: IVec2, day: u32) -> bool {
        let coord = ChunkCoord::from_tile(cell);
        let bucket = self.chunks.entry(coord).or_default();
        self.dirty.insert(coord);
        bucket.removed.insert(cell, day).is_none()
    }

    /// Lets go of every removal that no longer changes anything, told the day
    /// it went and what the tile has been fed.
    pub fn regrow(&mut self, grown_back: impl Fn(IVec2, u32, f32) -> bool) {
        let mut emptied = Vec::new();
        for (coord, bucket) in self.chunks.iter_mut() {
            let before = bucket.removed.len();
            let fed = &bucket.grown;
            bucket.removed.retain(|tile, went| {
                !grown_back(*tile, *went, fed.get(tile).copied().unwrap_or_default())
            });
            if bucket.removed.len() == before {
                continue;
            }
            self.dirty.insert(*coord);
            if bucket.is_clean() {
                emptied.push(*coord);
            }
        }
        for coord in emptied {
            self.chunks.remove(&coord);
        }
    }

    /// The day the fruit tree on `tile` was last picked, if it was.
    pub fn picked_on(&self, tile: IVec2) -> Option<u32> {
        self.picked.get(&tile).copied()
    }

    /// Records the fruit tree on `tile` picked on `day`.
    pub fn pick(&mut self, tile: IVec2, day: u32) {
        self.picked.insert(tile, day);
    }

    /// Forgets every picking that no longer changes anything, which the
    /// caller says.
    pub fn sweep_picked(&mut self, over: impl Fn(IVec2, u32) -> bool) {
        self.picked.retain(|tile, day| !over(*tile, *day));
    }

    /// Growing weather given to `tile` by hand, in days of it. Nought where
    /// nobody has fed it.
    pub fn grown(&self, tile: IVec2) -> f32 {
        self.bucket(tile)
            .and_then(|bucket| bucket.grown.get(&tile))
            .copied()
            .unwrap_or_default()
    }

    /// Gives `tile` `days` more growing weather, and answers with its total.
    pub fn feed(&mut self, tile: IVec2, days: f32) -> f32 {
        let coord = ChunkCoord::from_tile(tile);
        let into = self.chunks.entry(coord).or_default().grown.entry(tile);
        let total = *into.and_modify(|had| *had += days).or_insert(days);
        self.dirty.insert(coord);
        total
    }

    /// Forgets every feeding that no longer changes anything, which the
    /// caller says, told the day the tile was last cleared.
    pub fn sweep_fed(&mut self, spent: impl Fn(IVec2, f32, Option<u32>) -> bool) {
        let mut emptied = Vec::new();
        for (coord, bucket) in self.chunks.iter_mut() {
            let before = bucket.grown.len();
            let removed = &bucket.removed;
            bucket
                .grown
                .retain(|tile, days| !spent(*tile, *days, removed.get(tile).copied()));
            if bucket.grown.len() == before {
                continue;
            }
            self.dirty.insert(*coord);
            if bucket.is_clean() {
                emptied.push(*coord);
            }
        }
        for coord in emptied {
            self.chunks.remove(&coord);
        }
    }

    /// How the ground at `tile` was worked, if it was.
    pub fn worked(&self, tile: IVec2) -> Option<Worked> {
        self.bucket(tile)
            .and_then(|bucket| bucket.worked.get(&tile))
            .copied()
    }

    /// Works the ground at `tile`, if it is `who`'s to work: ground under
    /// somebody else's wall is not.
    pub fn work(&mut self, tile: IVec2, into: Worked, who: u64) -> Result<(), Refused> {
        self.mine(tile, who)?;
        let coord = ChunkCoord::from_tile(tile);
        let bucket = self.chunks.entry(coord).or_default();
        if bucket.worked.get(&tile) == Some(&into) {
            return Ok(());
        }
        bucket.worked.insert(tile, into);
        self.dirty.insert(coord);
        Ok(())
    }

    /// What stands on `tile`, if anything was put there.
    pub fn standing(&self, tile: IVec2) -> Option<&Placed> {
        let id = self.bucket(tile)?.covered.get(&tile)?;
        self.placed.get(id)
    }

    /// Puts something in the world, refusing a footprint that overlaps one
    /// already there before any of it is written.
    pub fn place(&mut self, thing: Placed) -> Result<PlacedId, Refused> {
        if thing.covers.is_empty() {
            return Err(Refused::Nothing);
        }
        if thing
            .covers
            .iter()
            .any(|tile| self.standing(*tile).is_some())
        {
            return Err(Refused::Occupied);
        }

        self.next += 1;
        let id = PlacedId(self.next);
        for tile in &thing.covers {
            let coord = ChunkCoord::from_tile(*tile);
            self.chunks
                .entry(coord)
                .or_default()
                .covered
                .insert(*tile, id);
            self.dirty.insert(coord);
        }
        self.placed.insert(id, thing);
        Ok(id)
    }

    /// Takes something away again, if it is `who`'s to take.
    ///
    /// The whole thing, from whichever of its tiles was named: half a wall left
    /// standing with no id is a tile nothing can ever clear.
    pub fn clear(&mut self, tile: IVec2, who: u64) -> Result<PlacedId, Refused> {
        let id = *self
            .bucket(tile)
            .and_then(|bucket| bucket.covered.get(&tile))
            .ok_or(Refused::Nothing)?;
        let thing = self.placed.get(&id).ok_or(Refused::Nothing)?;
        if thing.by != who {
            return Err(Refused::NotYours);
        }

        for tile in thing.covers.clone() {
            let coord = ChunkCoord::from_tile(tile);
            if let Some(bucket) = self.chunks.get_mut(&coord) {
                bucket.covered.remove(&tile);
                self.dirty.insert(coord);
                if bucket.is_clean() {
                    self.chunks.remove(&coord);
                }
            }
        }
        self.placed.remove(&id);
        Ok(id)
    }

    /// What one chunk differs by, for sending or for saving.
    pub fn chunk(&self, coord: ChunkCoord) -> Option<&Bucket> {
        self.chunks.get(&coord)
    }

    /// The things a chunk's bucket names, which may include one that also
    /// stands in the chunk next door.
    pub fn things(&self, coord: ChunkCoord) -> Vec<(PlacedId, Placed)> {
        let Some(bucket) = self.chunks.get(&coord) else {
            return Vec::new();
        };
        let mut ids: Vec<PlacedId> = bucket.covered.values().copied().collect();
        ids.sort_unstable();
        ids.dedup();
        ids.into_iter()
            .filter_map(|id| self.placed.get(&id).map(|thing| (id, thing.clone())))
            .collect()
    }

    /// Every chunk that differs at all, for a client that has just arrived.
    pub fn chunks(&self) -> impl Iterator<Item = ChunkCoord> + '_ {
        self.chunks.keys().copied()
    }

    /// Chunks changed since [`Overlay::settled`] was last called: read by
    /// what sends them and what saves them.
    pub fn changed(&self) -> impl Iterator<Item = ChunkCoord> + '_ {
        self.dirty.iter().copied()
    }

    /// A chunk as it was saved. Not marked changed: nobody is connected yet,
    /// and it is already on the shelf.
    pub fn lay_back(&mut self, coord: ChunkCoord, bucket: Bucket, things: Vec<(PlacedId, Placed)>) {
        for (id, thing) in things {
            self.next = self.next.max(id.0);
            self.placed.insert(id, thing);
        }
        self.chunks.insert(coord, bucket);
    }

    /// Forgets what changed, once it has been dealt with.
    pub fn settled(&mut self) {
        self.dirty.clear();
    }

    /// Whether anything at all differs from generation.
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Whether `who` may change `tile`.
    fn mine(&self, tile: IVec2, who: u64) -> Result<(), Refused> {
        match self.standing(tile) {
            Some(thing) if thing.by != who => Err(Refused::NotYours),
            _ => Ok(()),
        }
    }

    fn bucket(&self, tile: IVec2) -> Option<&Bucket> {
        self.chunks.get(&ChunkCoord::from_tile(tile))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall(by: u64, covers: &[IVec2]) -> Placed {
        Placed {
            what: Made::Wall,
            by,
            covers: covers.to_vec(),
        }
    }

    #[test]
    fn an_untouched_world_costs_nothing() {
        // The property worth protecting: nobody pays for ground nobody
        // changed, in storage or in packets.
        let overlay = Overlay::default();
        assert!(overlay.is_empty());
        assert!(!overlay.removed(IVec2::new(9, 9)));
        assert_eq!(overlay.worked(IVec2::new(9, 9)), None);
        assert!(overlay.chunk(ChunkCoord::from_tile(IVec2::ZERO)).is_none());
    }

    #[test]
    fn a_tree_that_grew_back_is_felled_again_on_its_record() {
        let mut overlay = Overlay::default();
        let cell = IVec2::new(3, -4);
        assert!(overlay.remove(cell, 4));
        assert!(!overlay.remove(cell, 9), "a second felling read as a first");
        assert_eq!(
            overlay.removed_on(cell),
            Some(9),
            "the regrown tree kept the old day"
        );
        assert!(!overlay.removed(cell + IVec2::X));
    }

    #[test]
    fn a_picked_tree_is_not_felled_and_nothing_is_sent() {
        let mut overlay = Overlay::default();
        let trunk = IVec2::new(3, -4);
        overlay.pick(trunk, 7);
        assert_eq!(overlay.picked_on(trunk), Some(7));
        assert!(!overlay.removed(trunk), "a picking felled the tree");
        assert!(overlay.is_empty(), "a picking went into a bucket");
        assert_eq!(
            overlay.changed().count(),
            0,
            "a picking marked a chunk to send"
        );
        overlay.sweep_picked(|_, day| day < 8);
        assert_eq!(overlay.picked_on(trunk), None);
    }

    /// The overlay is meant to shrink back to nothing over ground nobody is
    /// working. A stump that never expired would be a cell paid for forever.
    #[test]
    fn a_stump_grows_back_and_takes_its_storage_with_it() {
        let mut overlay = Overlay::default();
        let cell = IVec2::new(3, -4);
        overlay.remove(cell, 2);
        overlay.settled();

        let after_two = |day: u32| move |_, went: u32, _| day.saturating_sub(went) >= 2;
        overlay.regrow(after_two(3));
        assert!(
            overlay.removed(cell),
            "the stump went the day after it fell"
        );
        assert_eq!(
            overlay.changed().count(),
            0,
            "nothing changed, but it said so"
        );

        overlay.regrow(after_two(4));
        assert!(!overlay.removed(cell), "the stump outlasted its days");
        assert!(overlay.is_empty(), "an emptied chunk was kept");
        assert_eq!(
            overlay.changed().collect::<Vec<_>>(),
            vec![ChunkCoord::from_tile(cell)],
            "a chunk grew back without anybody being told"
        );
    }

    /// Two doses are their sum. The whole reason feeding is a number of days
    /// rather than an event: no history, and no order to get wrong.
    #[test]
    fn feeding_adds_up() {
        let mut overlay = Overlay::default();
        let cell = IVec2::new(2, 2);
        assert_eq!(overlay.grown(cell), 0.0);
        assert_eq!(overlay.feed(cell, 1.5), 1.5);
        assert_eq!(overlay.feed(cell, 2.0), 3.5);
        assert_eq!(overlay.grown(cell), 3.5);
        assert_eq!(overlay.grown(cell + IVec2::X), 0.0);
    }

    /// A bonus on something that has finished growing is a cell paid for
    /// forever. It has to go the same way a stump does.
    #[test]
    fn a_spent_feeding_is_forgotten_and_takes_its_storage_with_it() {
        let mut overlay = Overlay::default();
        let cell = IVec2::new(2, 2);
        overlay.feed(cell, 4.0);
        overlay.settled();

        overlay.sweep_fed(|_, days, _| days > 10.0);
        assert_eq!(overlay.grown(cell), 4.0, "an unspent feeding was swept");
        assert_eq!(
            overlay.changed().count(),
            0,
            "nothing changed, but it said so"
        );

        overlay.sweep_fed(|_, days, _| days > 1.0);
        assert_eq!(overlay.grown(cell), 0.0, "a spent feeding was kept");
        assert!(overlay.is_empty(), "an emptied chunk was kept");
        assert_eq!(
            overlay.changed().collect::<Vec<_>>(),
            vec![ChunkCoord::from_tile(cell)],
            "a chunk was tidied without anybody being told"
        );
    }

    /// Sweeping one kind of change must not take the others with it.
    #[test]
    fn sweeping_a_feeding_leaves_everything_else_alone() {
        let mut overlay = Overlay::default();
        let cell = IVec2::new(2, 2);
        overlay.feed(cell, 4.0);
        overlay.remove(cell, 1);
        overlay.work(cell, Worked::Tilled, 1).expect("tilled");
        overlay.sweep_fed(|_, _, _| true);
        assert_eq!(overlay.grown(cell), 0.0);
        assert!(overlay.removed(cell), "the stump went with the feeding");
        assert_eq!(overlay.worked(cell), Some(Worked::Tilled));
    }

    /// Regrowing must not take a wall or a tilled row with it.
    #[test]
    fn regrowing_leaves_everything_else_alone() {
        let mut overlay = Overlay::default();
        let tile = IVec2::new(6, 6);
        overlay.remove(tile, 0);
        overlay.work(tile, Worked::Tilled, 1).expect("tilled");
        overlay.regrow(|_, _, _| true);
        assert!(!overlay.removed(tile));
        assert_eq!(overlay.worked(tile), Some(Worked::Tilled));
    }

    #[test]
    fn worked_ground_holds_what_it_was_worked_into() {
        let mut overlay = Overlay::default();
        let tile = IVec2::new(1, 2);
        assert_eq!(overlay.work(tile, Worked::Tilled, 7), Ok(()));
        assert_eq!(overlay.worked(tile), Some(Worked::Tilled));
        assert_eq!(overlay.work(tile, Worked::Dug(2), 7), Ok(()));
        assert_eq!(overlay.worked(tile), Some(Worked::Dug(2)));
    }

    #[test]
    fn two_things_cannot_stand_in_one_tile() {
        let mut overlay = Overlay::default();
        let tile = IVec2::new(4, 4);
        assert!(overlay.place(wall(1, &[tile])).is_ok());
        assert_eq!(overlay.place(wall(2, &[tile])), Err(Refused::Occupied));
        assert_eq!(overlay.place(wall(1, &[tile])), Err(Refused::Occupied));
    }

    #[test]
    fn a_refused_footprint_leaves_nothing_behind() {
        // Checked whole before any of it is written, or a wall refused on its
        // last tile leaves the first ones occupied by nothing.
        let mut overlay = Overlay::default();
        let taken = IVec2::new(0, 0);
        let free = IVec2::new(1, 0);
        assert!(overlay.place(wall(1, &[taken])).is_ok());
        assert_eq!(
            overlay.place(wall(2, &[free, taken])),
            Err(Refused::Occupied)
        );
        assert!(
            overlay.standing(free).is_none(),
            "a refused placement wrote part of itself"
        );
    }

    #[test]
    fn ground_under_somebody_elses_wall_is_theirs() {
        let mut overlay = Overlay::default();
        let tile = IVec2::new(2, 2);
        assert!(overlay.place(wall(1, &[tile])).is_ok());
        assert_eq!(
            overlay.work(tile, Worked::Dug(1), 2),
            Err(Refused::NotYours)
        );
        assert_eq!(overlay.work(tile, Worked::Dug(1), 1), Ok(()));
        assert_eq!(overlay.clear(tile, 2), Err(Refused::NotYours));
        assert!(overlay.clear(tile, 1).is_ok());
        // And free again once it is gone.
        assert_eq!(overlay.work(tile, Worked::Tilled, 2), Ok(()));
    }

    #[test]
    fn clearing_takes_the_whole_thing_from_any_of_its_tiles() {
        // Half a wall left standing is a tile nothing can ever clear: the id
        // is reachable only through the tiles that still name it.
        let mut overlay = Overlay::default();
        let across = [IVec2::new(0, 0), IVec2::new(1, 0), IVec2::new(2, 0)];
        overlay.place(wall(1, &across)).expect("a wall goes up");
        overlay.clear(across[2], 1).expect("and comes down");
        for tile in across {
            assert!(overlay.standing(tile).is_none(), "{tile} still covered");
        }
        assert!(overlay.is_empty(), "an emptied chunk was kept");
    }

    #[test]
    fn a_footprint_may_cross_a_chunk() {
        // The reason placed things are held once and indexed per chunk rather
        // than stored in a chunk: a wall does not have to know where the seams
        // are.
        let span = crate::chunk::CHUNK_TILES as i32;
        let left = IVec2::new(span - 1, 0);
        let right = IVec2::new(span, 0);
        assert_ne!(
            ChunkCoord::from_tile(left),
            ChunkCoord::from_tile(right),
            "the test straddles nothing"
        );

        let mut overlay = Overlay::default();
        overlay
            .place(wall(1, &[left, right]))
            .expect("a wall goes up");
        assert!(overlay.standing(left).is_some());
        assert!(overlay.standing(right).is_some());
        // And each chunk names it, so a client near either is told about it.
        for tile in [left, right] {
            let coord = ChunkCoord::from_tile(tile);
            assert_eq!(overlay.things(coord).len(), 1, "{coord:?} lost the wall");
        }
    }

    #[test]
    fn what_changed_is_reported_once_and_then_forgotten() {
        // The seam that sending and saving share.
        let mut overlay = Overlay::default();
        let tile = IVec2::new(5, 5);
        overlay.remove(tile, 0);
        overlay.work(tile, Worked::Tilled, 1).expect("tilled");
        let changed: Vec<ChunkCoord> = overlay.changed().collect();
        assert_eq!(
            changed,
            vec![ChunkCoord::from_tile(tile)],
            "two changes in one chunk were reported twice"
        );

        overlay.settled();
        assert_eq!(overlay.changed().count(), 0);
        // And the difference itself outlives the notice of it.
        assert!(overlay.removed(tile));
    }
}
