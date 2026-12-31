//! Elevation worked out ahead of the asking, a chunk at a time and off the frame.
//!
//! Where the ground is and whether it can be stood on is a function of the coordinate, so anything
//! may ask it at any time -- but a router asks it thousands of times for one heading, and every one
//! of those answers reads a noise field and the ramps through it. The answers never change, so they
//! are worked out in one pass over a chunk on a worker and kept for as long as the chunk is near
//! enough to be walked through.
//!
//! Nothing here is authoritative. A miss falls through to [`rareicon_world::height`] itself, which
//! is the same answer for more work; the patches are a way of having paid for it earlier.

use std::sync::Arc;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use rareicon_world::height::Patch;

use crate::world::chunk::ChunkCoord;
use crate::world::forge::Pending;

/// Chunks of elevation kept around the player.
///
/// Wider than the drawn ring: a companion is routed to a station several chunks off, and a route
/// that leaves the cached ground pays full price for every tile beyond it.
pub const KEPT_RADIUS: i32 = 4;

/// New patches taken per frame. One is about two milliseconds of worker time, and a crossing brings
/// a row of them into range at once.
const COLLECT_BUDGET: usize = 3;

/// Cheap to clone and hand to a worker: the map is shared and the patches in it are shared, so a
/// job that wants the ground it was started with takes a few pointer copies rather than a megabyte.
#[derive(Resource, Default, Clone)]
pub struct Levels(Arc<HashMap<ChunkCoord, Arc<Patch>>>);

/// The router's view of it: a miss is the noise's to answer.
impl rareicon_world::route::Known for Levels {
    fn walkable(&self, tile: IVec2) -> Option<bool> {
        Levels::walkable(self, tile)
    }

    fn height(&self, tile: IVec2) -> Option<i32> {
        Levels::height(self, tile)
    }
}

impl Levels {
    /// `None` where the chunk is not worked out yet, which the caller answers the slow way.
    pub fn walkable(&self, tile: IVec2) -> Option<bool> {
        self.0
            .get(&ChunkCoord::from_tile(tile))
            .and_then(|patch| patch.walkable(tile))
    }

    /// `None` where the chunk is not worked out yet.
    pub fn height(&self, tile: IVec2) -> Option<i32> {
        self.0
            .get(&ChunkCoord::from_tile(tile))
            .and_then(|patch| patch.height(tile))
    }

    /// Chunks worked out, for the readout: a router that is quietly paying full price for every
    /// tile looks exactly like one that is not.
    /// For tests and finders that want a ring without a running streamer.
    #[cfg(test)]
    pub fn insert(&mut self, at: ChunkCoord, patch: Patch) {
        Arc::make_mut(&mut self.0).insert(at, Arc::new(patch));
    }

    pub fn ready(&self) -> usize {
        self.0.len()
    }
}

pub struct LevelsPlugin;

impl Plugin for LevelsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Levels>()
            .init_resource::<Pending<Patch>>()
            // Before `Streaming`, so the frame a chunk is drawn on can already be routed through.
            .add_systems(Update, stream_levels.in_set(crate::GameSet::Streaming));
    }
}

fn stream_levels(
    mut levels: ResMut<Levels>,
    mut building: ResMut<Pending<Patch>>,
    // Built while the host's server was laying, for the next frame.
    mut unlaid: Local<Vec<Arc<Patch>>>,
    player: Query<&Transform, With<crate::actor::player::Player>>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let center = ChunkCoord::from_world(player.translation.truncate());

    // `make_mut` copies the map of pointers, not the patches, and only while a worker still holds
    // the ring it was started with.
    if levels
        .0
        .keys()
        .any(|coord| center.ring_distance(*coord) > KEPT_RADIUS)
    {
        Arc::make_mut(&mut levels.0).retain(|coord, _| center.ring_distance(*coord) <= KEPT_RADIUS);
    }
    building.forget_beyond(center, KEPT_RADIUS);

    for y in -KEPT_RADIUS..=KEPT_RADIUS {
        for x in -KEPT_RADIUS..=KEPT_RADIUS {
            let coord = ChunkCoord(center.0 + IVec2::new(x, y));
            if levels.0.contains_key(&coord) {
                continue;
            }
            // One the host's server already laid is taken as it is, not
            // worked out a second time.
            if let Some(patch) = rareicon_world::laid::get(coord) {
                Arc::make_mut(&mut levels.0).insert(coord, patch);
                continue;
            }
            building.start(coord, move || Patch::of(coord));
        }
    }

    let built: Vec<Arc<Patch>> = building
        .collect(COLLECT_BUDGET)
        .into_iter()
        .map(|(_, patch)| Arc::new(patch))
        .collect();
    for patch in &built {
        Arc::make_mut(&mut levels.0).insert(patch.at(), patch.clone());
    }
    unlaid.extend(built);
    *unlaid = rareicon_world::laid::lay(std::mem::take(&mut *unlaid));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_answers_for_the_chunk_it_was_built_from() {
        let mut levels = Levels::default();
        let coord = ChunkCoord(IVec2::new(-1, 3));
        levels.insert(coord, Patch::of(coord));

        let tile = coord.origin_tile() + IVec2::splat(4);
        assert_eq!(
            levels.walkable(tile),
            Some(rareicon_world::height::walkable(tile))
        );
        assert_eq!(
            levels.height(tile),
            Some(rareicon_world::height::height(tile))
        );
    }

    #[test]
    fn ground_that_has_not_been_worked_out_says_so() {
        let levels = Levels::default();
        assert_eq!(levels.walkable(IVec2::new(9_000, 9_000)), None);
        assert_eq!(levels.height(IVec2::new(9_000, 9_000)), None);
    }
}
