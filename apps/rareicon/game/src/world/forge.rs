//! Work per chunk, done off the frame: the ground, the grass, the water and the
//! rest are built on a worker and handed back a few at a time. Works only for
//! jobs that read plain data, never the ECS.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::{block_on, poll_once};
use bevy_tasker::SpawnedTask;

use crate::world::chunk::ChunkCoord;

/// Chunks started together finish together, so without a cap the spike just
/// moves to the spawn.
pub const COLLECT_BUDGET: usize = 2;

/// What a pending job is filed under. A chunk for the streams that are per chunk; a goal tile for
/// the routes, which are per destination and not per chunk at all.
pub trait Key: Copy + Eq + std::hash::Hash + Send + Sync + 'static {
    /// Whether this key is near enough to `centre` to still be wanted.
    fn within(self, centre: Self, radius: i32) -> bool;
}

impl Key for ChunkCoord {
    fn within(self, centre: Self, radius: i32) -> bool {
        centre.ring_distance(self) <= radius
    }
}

impl Key for IVec2 {
    fn within(self, centre: Self, radius: i32) -> bool {
        let apart = (self - centre).abs();
        apart.x.max(apart.y) <= radius
    }
}

/// Keyed by coordinate so a chunk leaving the ring can be dropped.
#[derive(Resource)]
pub struct Pending<T: Send + Sync + 'static, K: Key = ChunkCoord> {
    building: HashMap<K, SpawnedTask<Result<T, IVec2>>>,
    /// Jobs that went without a province another worker was laying out,
    /// and the province: started again once it is laid, and not before.
    waiting: HashMap<K, IVec2>,
}

impl<T: Send + Sync + 'static, K: Key> Default for Pending<T, K> {
    fn default() -> Self {
        Self {
            building: HashMap::default(),
            waiting: HashMap::default(),
        }
    }
}

impl<T: Send + Sync + 'static, K: Key> Pending<T, K> {
    pub fn building(&self, coord: K) -> bool {
        self.building.contains_key(&coord)
    }

    pub fn in_flight(&self) -> usize {
        self.building.len()
    }

    /// `job` runs on a worker: plain data only, no entities, resources or
    /// asset handles.
    pub fn start(&mut self, coord: K, job: impl FnOnce() -> T + Send + 'static) {
        if self.building.contains_key(&coord) {
            return;
        }
        if let Some(&province) = self.waiting.get(&coord) {
            if !rareicon_world::settle::network::is_built(province) {
                return;
            }
            self.waiting.remove(&coord);
        }
        // Not bevy's `AsyncComputeTaskPool`: on wasm without `multi_threaded`
        // it runs on the polling thread, i.e. the frame. `bevy_tasker` picks a
        // web worker when built with `target_feature = "atomics"`.
        // Building: what it asks of the roads and the generated places is
        // worked out here if it is not yet, which a frame never does.
        let task =
            bevy_tasker::spawn(async move { rareicon_world::settle::network::building_whole(job) });
        self.building.insert(coord, task);
    }

    /// Drops one job, so what it was working from can be asked again.
    pub fn forget(&mut self, coord: K) {
        self.building.remove(&coord);
        self.waiting.remove(&coord);
    }

    pub fn forget_beyond(&mut self, center: K, radius: i32) -> usize {
        self.keep(|coord| coord.within(center, radius))
    }

    /// Drops every job `wanted` says no to, and says how many were in flight.
    pub fn keep(&mut self, wanted: impl Fn(K) -> bool) -> usize {
        let before = self.building.len();
        self.building.retain(|coord, _| wanted(*coord));
        self.waiting.retain(|coord, _| wanted(*coord));
        before - self.building.len()
    }

    /// Waits for everything in flight, for tests.
    #[cfg(test)]
    pub fn drain_now(&mut self) -> Vec<(K, T)> {
        self.building
            .drain()
            .map(|(coord, task)| {
                let made = block_on(task).expect("a test lays every province it asks");
                (coord, made)
            })
            .collect()
    }

    /// Polls, never waits. The first frame passes more than [`COLLECT_BUDGET`]
    /// since nothing is on screen to stutter yet.
    pub fn collect(&mut self, budget: usize) -> Vec<(K, T)> {
        let mut done = Vec::new();
        let ready: Vec<K> = self.building.keys().copied().collect();
        for coord in ready {
            if done.len() == budget {
                break;
            }
            let Some(task) = self.building.get_mut(&coord) else {
                continue;
            };
            if let Some(made) = block_on(poll_once(task)) {
                self.building.remove(&coord);
                match made {
                    Ok(made) => done.push((coord, made)),
                    Err(province) => {
                        self.waiting.insert(coord, province);
                    }
                }
            }
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(coord: ChunkCoord) -> impl FnOnce() -> i32 + Send + 'static {
        move || coord.0.x * 100 + coord.0.y
    }

    #[test]
    fn a_chunk_that_leaves_the_ring_is_not_built() {
        let mut pending = Pending::<i32>::default();
        let near = ChunkCoord(IVec2::new(1, 0));
        let far = ChunkCoord(IVec2::new(40, 40));
        pending.start(near, job(near));
        pending.start(far, job(far));
        assert_eq!(pending.in_flight(), 2);
        assert_eq!(pending.forget_beyond(ChunkCoord(IVec2::ZERO), 2), 1);
        assert!(pending.building(near));
        assert!(!pending.building(far));
    }

    #[test]
    fn waiting_for_everything_returns_everything() {
        let mut pending = Pending::<i32>::default();
        let coords: Vec<ChunkCoord> = (0..4).map(|n| ChunkCoord(IVec2::new(n, 5))).collect();
        for coord in &coords {
            pending.start(*coord, job(*coord));
        }
        let mut built = pending.drain_now();
        assert_eq!(pending.in_flight(), 0, "something was left in flight");
        built.sort_by_key(|(coord, _)| coord.0.x);
        for ((coord, made), wanted) in built.into_iter().zip(&coords) {
            assert_eq!(coord, *wanted);
            assert_eq!(made, job(coord)());
        }
    }

    #[test]
    fn a_chunk_is_only_built_once() {
        let mut pending = Pending::<i32>::default();
        let coord = ChunkCoord(IVec2::new(2, 2));
        pending.start(coord, job(coord));
        pending.start(coord, job(coord));
        assert_eq!(pending.in_flight(), 1);
    }

    #[test]
    fn no_more_than_the_budget_lands_in_one_frame() {
        let mut pending = Pending::<i32>::default();
        for n in 0..5 {
            let coord = ChunkCoord(IVec2::new(n, 0));
            pending.start(coord, job(coord));
        }
        // Sleep between polls so this tests one frame's take, not spin speed.
        let mut frames = 0;
        let mut taken = 0;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while taken < 5 {
            let got = pending.collect(COLLECT_BUDGET);
            assert!(got.len() <= COLLECT_BUDGET, "{} landed at once", got.len());
            taken += got.len();
            frames += 1;
            assert!(
                std::time::Instant::now() < deadline,
                "only {taken} of five landed in ten seconds"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(frames >= 3, "five chunks came in over {frames} frames");
    }
}
