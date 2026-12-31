//! The route finder is `rareicon_world::route`, shared with the server; what is
//! here is the client's way of paying for it: the elevation already worked out
//! around the player, and the workers a spread is run on.

use std::sync::Arc;

use bevy::prelude::*;

pub use rareicon_world::route::{Field, STEP, Walker, budget};

use crate::world::forge::{Key, Pending};
use crate::world::levels::Levels;

/// A party of five plus slack, so a new goal doesn't evict a field in use.
const KEPT: usize = 8;

/// Recent fields by goal, the least lately used first and the first let go.
///
/// A field is not worked out on the frame that wants it. Spreading one over the ground a cliff
/// makes a walker cover is milliseconds of work -- measured at 2.4 with the ground already worked
/// out, 13.6 without -- and a companion's goal moves with the player, so it would be milliseconds
/// on most frames. It is started on a worker instead, and until it lands the caller has whatever
/// was worked out for that goal before, or nothing and the straight line.
#[derive(Resource, Default)]
pub struct Trails {
    /// Each with the budget it was asked on, which it may have run out of ground short of.
    fields: Vec<(Goal, u32, Arc<Field>)>,
    working: Pending<(u32, Field), Goal>,
    /// Times forgotten, so a private cache can tell the shared one was.
    forgotten: u32,
}

/// A goal tile and who is going there: a beast's way to a tile does not go in at a door, and is
/// kept apart from the party's to the same tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Goal {
    tile: IVec2,
    walker: Walker,
}

impl Key for Goal {
    fn within(self, centre: Self, radius: i32) -> bool {
        self.tile.within(centre.tile, radius)
    }
}

impl Trails {
    /// Every field dropped, landed or not, for what is built has changed under them.
    pub fn forget(&mut self) {
        self.fields.clear();
        self.working = Pending::default();
        self.forgotten = self.forgotten.wrapping_add(1);
    }

    /// A private cache forgets whenever `shared` has, as only the shared one hears of a rebuild.
    pub fn forget_with(&mut self, shared: &Trails) {
        if self.forgotten != shared.forgotten {
            self.forget();
            self.forgotten = shared.forgotten;
        }
    }

    /// `None` until a field for this goal has landed: the caller walks the straight line, which is
    /// what it did anyway wherever a field had no answer.
    pub fn to(&mut self, goal: IVec2, budget: u32, known: &Levels) -> Option<&Arc<Field>> {
        self.way(goal, budget, known, Walker::Folk)
    }

    /// [`Trails::to`] for `walker`, as the server's `Routes::field_for` is.
    pub fn way(
        &mut self,
        tile: IVec2,
        budget: u32,
        known: &Levels,
        walker: Walker,
    ) -> Option<&Arc<Field>> {
        let goal = Goal { tile, walker };
        let found = self
            .fields
            .iter()
            .position(|(at, had, _)| *at == goal && *had >= budget);

        if found.is_none() && !self.working.building(goal) {
            // The ring as it stands now. It is shared, so this is a handful of pointer copies.
            let known = known.clone();
            self.working.start(goal, move || {
                (budget, Field::spread_for(tile, budget, &known, walker))
            });
        }

        // A field for the same goal spread on a smaller budget is still the right way home, so it
        // is worth having while the fuller one is worked out.
        let usable = found.or_else(|| self.fields.iter().position(|(at, _, _)| *at == goal))?;
        self.fields[usable..].rotate_left(1);
        self.fields.last().map(|(_, _, field)| field)
    }

    /// Takes whatever the workers have finished. Called once a frame; nothing else lands them.
    pub fn land(&mut self, budget: usize) {
        for (goal, (had, field)) in self.working.collect(budget) {
            self.fields.retain(|(at, _, _)| *at != goal);
            if self.fields.len() >= KEPT {
                self.fields.remove(0);
            }
            self.fields.push((goal, had, Arc::new(field)));
        }
    }

    pub fn working(&self) -> usize {
        self.working.in_flight()
    }
}

/// Fields taken per frame. One is a few hundred kilobytes of map moved, not rebuilt.
pub const LANDS_PER_FRAME: usize = 2;

/// Lands finished routes. In `Streaming` with the rest of the per-frame collection.
pub fn land_routes(mut trails: ResMut<Trails>) {
    trails.land(LANDS_PER_FRAME);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not an assertion: what a route costs with the ground worked out ahead of it and without.
    #[test]
    #[ignore = "a finder, not a test"]
    fn what_a_route_costs() {
        use crate::world::chunk::ChunkCoord;
        use rareicon_world::height::Patch;
        use rareicon_world::route::{ROUTE_CAP, Unknown};

        let goal = IVec2::new(80, -50);
        let budget = ROUTE_CAP;

        let at = std::time::Instant::now();
        let cold = Field::spread(goal, budget, &Unknown);
        let raw = at.elapsed();

        // The ring the streamer keeps, worked out as the workers would have done by now.
        let mut warm = Levels::default();
        let centre = ChunkCoord::from_tile(goal);
        let at = std::time::Instant::now();
        for y in -crate::world::levels::KEPT_RADIUS..=crate::world::levels::KEPT_RADIUS {
            for x in -crate::world::levels::KEPT_RADIUS..=crate::world::levels::KEPT_RADIUS {
                let coord = ChunkCoord(centre.0 + IVec2::new(x, y));
                warm.insert(coord, Patch::of(coord));
            }
        }
        let paid = at.elapsed();

        let at = std::time::Instant::now();
        let hot = Field::spread(goal, budget, &warm);
        let cached = at.elapsed();

        println!("spread from cold noise: {raw:?}");
        println!("spread off the patches: {cached:?}");
        println!("the ring itself: {paid:?} for {} chunks", warm.ready());
        assert_eq!(cold.tiles(), hot.tiles(), "the two disagree");
    }

    #[test]
    fn a_field_is_worked_out_once_and_then_kept() {
        let mut trails = Trails::default();
        // Asked four times before anything lands: one spread, not four.
        for _ in 0..4 {
            trails.to(IVec2::ZERO, STEP * 4, &Levels::default());
        }
        assert_eq!(trails.working(), 1, "the same goal was spread twice");
        while trails
            .to(IVec2::ZERO, STEP * 4, &Levels::default())
            .is_none()
        {
            trails.land(4);
        }
        assert_eq!(trails.fields.len(), 1, "the landed field was not kept");

        for x in 0..(KEPT as i32 * 2) {
            let goal = IVec2::new(x + 1, 0);
            while trails.to(goal, STEP * 2, &Levels::default()).is_none() {
                trails.land(4);
            }
        }
        assert!(trails.fields.len() <= KEPT, "the cache never lets go");
    }

    #[test]
    fn a_field_short_of_its_budget_is_not_spread_again() {
        let levels = Levels::default();
        let goal = IVec2::ZERO;
        let budget = (STEP * 4..)
            .find(|budget| Field::spread(goal, *budget, &levels).spent() < *budget)
            .unwrap();
        let mut trails = Trails::default();
        while trails.to(goal, budget, &levels).is_none() {
            trails.land(4);
        }
        assert_eq!(trails.working(), 0);
        trails.to(goal, budget, &levels);
        assert_eq!(trails.working(), 0, "the kept field was spread again");
        trails.to(goal, budget + 1, &levels);
        assert_eq!(trails.working(), 1, "a wider ask was not spread");
    }

    #[test]
    fn a_field_under_way_is_forgotten_too() {
        let mut trails = Trails::default();
        trails.to(IVec2::ZERO, STEP * 4, &Levels::default());
        trails.forget();
        assert_eq!(trails.working(), 0, "a spread over the old walls will land");
    }

    #[test]
    fn a_private_cache_forgets_with_the_shared_one() {
        let levels = Levels::default();
        let mut shared = Trails::default();
        let mut private = Trails::default();
        while private.to(IVec2::ZERO, STEP * 2, &levels).is_none() {
            private.land(4);
        }
        private.forget_with(&shared);
        assert_eq!(private.fields.len(), 1, "forgot with nothing rebuilt");
        shared.forget();
        private.to(IVec2::ONE, STEP * 2, &levels);
        private.forget_with(&shared);
        assert!(private.fields.is_empty(), "kept a field over the old walls");
        assert_eq!(
            private.working(),
            0,
            "a spread over the old walls will land"
        );
        private.to(IVec2::ZERO, STEP * 2, &levels);
        private.forget_with(&shared);
        assert_eq!(private.working(), 1, "forgot twice for one rebuild");
    }

    #[test]
    fn a_field_still_walked_outlives_newer_ones() {
        let levels = Levels::default();
        let mut trails = Trails::default();
        for x in 0..KEPT as i32 * 2 {
            while trails.to(IVec2::new(x, 0), STEP * 2, &levels).is_none() {
                trails.land(4);
            }
            assert!(
                trails.to(IVec2::ZERO, STEP * 2, &levels).is_some(),
                "let go after {x} newer"
            );
        }
    }

    #[test]
    fn a_beasts_trail_to_a_house_is_its_own_and_stays_out() {
        let house = rareicon_world::structures::houses().next().unwrap();
        let outside = house.corner + IVec2::new(1, house.plan.size().y + 1);
        let indoors = (house.corner + IVec2::ONE).as_vec2() * STEP as f32 + 8.0;
        let mut trails = Trails::default();
        let levels = Levels::default();
        trails.to(outside, STEP * 30, &levels);
        trails.way(outside, STEP * 30, &levels, Walker::Beast);
        assert_eq!(trails.working(), 2, "the two walkers shared a field");
        let reaches = |trails: &mut Trails, walker| loop {
            if let Some(field) = trails.way(outside, STEP * 30, &levels, walker) {
                break field.reach(indoors).is_some();
            }
            trails.land(4);
        };
        assert!(
            reaches(&mut trails, Walker::Folk),
            "the party cannot get in"
        );
        assert!(!reaches(&mut trails, Walker::Beast), "a beast was let in");
    }
}
