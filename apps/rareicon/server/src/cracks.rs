//! How many blows each stone has taken, by whoever struck them.
//!
//! The server's own count, so a stone breaks on work this end saw rather than
//! on a client saying the work was done. A player's blows arrive as swings --
//! see `deeds` -- and a companion's are struck by `labour`; both go into one
//! count, the way a tree's notches do.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// The least time between two of one swinger's blows that both count, in
/// seconds.
///
/// Under the strike clip, which is half a second, so an honest swing always
/// counts. Measured from the first blow rather than the last, so swings that
/// bunched up in flight are not lost and a client sending one every tick
/// still gets no more than this allows.
const BLOWS_EVERY: f32 = 0.4;

/// Each swinger's counted blows at each thing: what holds a client claiming a
/// swing every tick to the rate a swing can land.
#[derive(Default)]
pub struct Paced(HashMap<(Entity, IVec2), (f32, u32)>);

impl Paced {
    /// Whether a swing by `who` at `tile` at `now` seconds would count.
    pub fn due(&self, who: Entity, tile: IVec2, now: f32) -> bool {
        self.0
            .get(&(who, tile))
            .is_none_or(|(first, counted)| *counted < 1 + ((now - *first) / BLOWS_EVERY) as u32)
    }

    /// Counts the swing if it is [`Paced::due`], and says whether it did.
    pub fn take(&mut self, who: Entity, tile: IVec2, now: f32) -> bool {
        if !self.due(who, tile, now) {
            return false;
        }
        self.0.entry((who, tile)).or_insert((now, 0)).1 += 1;
        true
    }

    /// The thing is gone, and so is everybody's pace at it.
    pub fn forget(&mut self, tile: IVec2) {
        self.0.retain(|(_, at), _| *at != tile);
    }

    pub fn forget_link(&mut self, who: Entity) {
        self.0.retain(|(link, _), _| *link != who);
    }
}

/// Blows struck, by the tile each stone stands on.
#[derive(Resource, Default)]
pub struct Cracks {
    tiles: HashMap<IVec2, u32>,
    paced: Paced,
}

impl Cracks {
    /// Whether a swing at `tile` by `who` at `now` would count; ask before
    /// charging for it.
    pub fn due(&self, who: Entity, tile: IVec2, now: f32) -> bool {
        self.paced.due(who, tile, now)
    }

    /// A swing at `tile` by `who` at `now` seconds, counted unless it came
    /// faster than a swing can. The count it comes to.
    pub fn swing(&mut self, who: Entity, tile: IVec2, now: f32) -> u32 {
        if self.paced.take(who, tile, now) {
            *self.tiles.entry(tile).or_default() += 1;
        }
        self.struck(tile)
    }

    /// A blow already paced by whoever struck it -- a companion's, by
    /// `labour`'s own timer. The count it comes to.
    pub fn strike(&mut self, tile: IVec2) -> u32 {
        let blows = self.tiles.entry(tile).or_default();
        *blows += 1;
        *blows
    }

    pub fn struck(&self, tile: IVec2) -> u32 {
        self.tiles.get(&tile).copied().unwrap_or(0)
    }

    /// The stone is gone, and so is everything counted against it.
    pub fn broken(&mut self, tile: IVec2) {
        self.tiles.remove(&tile);
        self.paced.forget(tile);
    }

    pub fn left(&mut self, who: Entity) {
        self.paced.forget_link(who);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swing_a_tick_counts_no_faster_than_a_swing_can_land() {
        let mut cracks = Cracks::default();
        let who = Entity::from_raw_u32(1).unwrap();
        let tile = IVec2::new(3, 4);
        // A second of one every tick.
        for tick in 0..30 {
            cracks.swing(who, tile, tick as f32 / 30.0);
        }
        assert_eq!(cracks.struck(tile), 3);
    }

    #[test]
    fn swings_that_arrive_together_are_not_lost() {
        let mut cracks = Cracks::default();
        let who = Entity::from_raw_u32(1).unwrap();
        let tile = IVec2::new(3, 4);
        // Half a second apart when swung, all in one packet when heard.
        cracks.swing(who, tile, 0.0);
        for _ in 0..3 {
            cracks.swing(who, tile, 1.5);
        }
        assert_eq!(cracks.struck(tile), 4);
    }

    #[test]
    fn a_link_that_left_keeps_no_pace() {
        let mut cracks = Cracks::default();
        let (gone, stays) = (
            Entity::from_raw_u32(1).unwrap(),
            Entity::from_raw_u32(2).unwrap(),
        );
        let tile = IVec2::new(3, 4);
        cracks.swing(gone, tile, 0.0);
        cracks.swing(stays, tile, 0.0);
        cracks.left(gone);
        assert_eq!(cracks.paced.0.len(), 1);
        assert!(cracks.paced.0.contains_key(&(stays, tile)));
        assert_eq!(cracks.struck(tile), 2);
    }

    #[test]
    fn two_swingers_share_one_stone() {
        let mut cracks = Cracks::default();
        let tile = IVec2::new(3, 4);
        cracks.swing(Entity::from_raw_u32(1).unwrap(), tile, 0.0);
        cracks.swing(Entity::from_raw_u32(2).unwrap(), tile, 0.0);
        assert_eq!(cracks.strike(tile), 3);
        cracks.broken(tile);
        assert_eq!(cracks.struck(tile), 0);
    }
}
