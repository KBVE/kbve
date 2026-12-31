//! A frame over budget, from which the log's line and the page's JSON are both
//! written. Built only with `clock`, so a shipped game counts none of it.

use std::fmt::Write;

use bevy::ecs::archetype::Archetypes;
use bevy::ecs::query::Spawned;
use bevy::prelude::*;
use serde::Serialize;

/// What a frame made and unmade: entities, images and meshes added, and
/// pipelines asked for. An entity both spawned and despawned inside the frame
/// is in neither count.
#[derive(Resource, Default, Clone, Copy, Serialize)]
pub(super) struct Burst {
    pub(super) spawned: u32,
    pub(super) despawned: u32,
    pub(super) images: usize,
    pub(super) meshes: usize,
    pub(super) pipelines: usize,
}

impl Burst {
    pub(super) fn add(&mut self, other: Burst) {
        self.spawned += other.spawned;
        self.despawned += other.despawned;
        self.images += other.images;
        self.meshes += other.meshes;
        self.pipelines += other.pipelines;
    }

    pub(super) fn said(&self) -> String {
        format!(
            " made {}e gone {}e {}img {}mesh {}pipe",
            self.spawned, self.despawned, self.images, self.meshes, self.pipelines
        )
    }
}

/// Entities spawned since this last ran, and those despawned worked out from
/// the live count; `Entities::len` is the high-water mark of indices, not it.
pub(super) fn counted(
    archetypes: &Archetypes,
    spawned: Query<(), Spawned>,
    mut were: Local<u32>,
    mut burst: ResMut<Burst>,
) {
    let live: u32 = archetypes.iter().map(|archetype| archetype.len()).sum();
    let spawned = spawned.iter().count() as u32;
    burst.spawned = spawned;
    burst.despawned = (*were + spawned).saturating_sub(live);
    *were = live;
}

pub(super) fn added(
    mut images: MessageReader<AssetEvent<Image>>,
    mut meshes: MessageReader<AssetEvent<Mesh>>,
    mut burst: ResMut<Burst>,
) {
    burst.images = images
        .read()
        .filter(|event| matches!(event, AssetEvent::Added { .. }))
        .count();
    burst.meshes = meshes
        .read()
        .filter(|event| matches!(event, AssetEvent::Added { .. }))
        .count();
}

/// The pool over one frame: runnables pushed, popped and finished in it, and
/// pushed but not finished at its end. No workers is a pool that is empty, its
/// work done on the thread that asked.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub(super) struct Pool {
    pub(super) workers: usize,
    pub(super) pushed: usize,
    pub(super) popped: usize,
    pub(super) finished: usize,
    pub(super) in_flight: usize,
}

impl Pool {
    /// From the pool's counts so far, pushed, popped and finished, and what
    /// they were a frame ago.
    pub(super) fn since(workers: usize, now: [usize; 3], were: [usize; 3]) -> Self {
        let [pushed, popped, finished] = [0, 1, 2].map(|at| now[at].wrapping_sub(were[at]));
        Pool {
            workers,
            pushed,
            popped,
            finished,
            in_flight: now[0].saturating_sub(now[2]),
        }
    }
}

#[derive(Serialize)]
pub(super) struct Spent {
    pub(super) name: &'static str,
    pub(super) ms: f32,
}

/// What it says of a player is nothing: no place, no name, no address. The
/// file is one somebody attaches to an issue.
#[derive(Serialize)]
pub(super) struct Record {
    /// Frames since the game began, and seconds, when this one ended.
    pub(super) frame: u32,
    pub(super) at_s: f32,
    /// Under the loading cover, where nobody sees it.
    pub(super) covered: bool,
    pub(super) ms: f32,
    pub(super) busy: f32,
    pub(super) ticks: u32,
    pub(super) made: Burst,
    /// None on a build with no pool to ask.
    pub(super) pool: Option<Pool>,
    pub(super) systems: Vec<Spent>,
}

/// To the hundredth, which is what the line says too.
pub(super) fn hundredths(value: f32) -> f32 {
    (value * 100.0).round() / 100.0
}

impl Record {
    /// No `|` before the systems: `tools/soak.py` reads the first one as where
    /// they start.
    pub(super) fn line(&self) -> String {
        let mut line = format!(
            "over: {:.1}ms busy {:.1} ticks {}{}",
            self.ms,
            self.busy,
            self.ticks,
            self.made.said()
        );
        let _ = match self.pool {
            Some(pool) => write!(
                line,
                " pool {}w {}in {}out {}done {}q",
                pool.workers, pool.pushed, pool.popped, pool.finished, pool.in_flight
            ),
            None => write!(line, " pool -"),
        };
        line.push_str(match self.covered {
            true => " covered |",
            false => " |",
        });
        for Spent { name, ms } in &self.systems {
            let _ = write!(line, " {name} {ms:.2};");
        }
        line
    }

    #[cfg(any(target_arch = "wasm32", test))]
    pub(super) fn json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(pool: Option<Pool>) -> Record {
        Record {
            frame: 41,
            at_s: 2.5,
            covered: true,
            ms: 220.5,
            busy: hundredths(180.204),
            ticks: 1,
            made: Burst {
                spawned: 900,
                despawned: 3,
                images: 12,
                meshes: 40,
                pipelines: 2,
            },
            pool,
            systems: vec![Spent {
                name: "rareicon::world::water::survey",
                ms: 90.5,
            }],
        }
    }

    /// The whole of it, so a field that says something of the player cannot
    /// join it unseen. `web/e2e/hitches.test.ts` reads this same record.
    #[test]
    fn a_record_is_these_fields_and_no_others() {
        let pool = Pool::since(7, [131, 120, 100], [90, 88, 80]);
        assert_eq!(
            record(Some(pool)).json(),
            r#"{"frame":41,"at_s":2.5,"covered":true,"ms":220.5,"busy":180.2,"ticks":1,"made":{"spawned":900,"despawned":3,"images":12,"meshes":40,"pipelines":2},"pool":{"workers":7,"pushed":41,"popped":32,"finished":20,"in_flight":31},"systems":[{"name":"rareicon::world::water::survey","ms":90.5}]}"#
        );
        assert!(record(None).json().contains(r#""pool":null"#));
    }

    #[test]
    fn a_line_says_the_record() {
        let pool = Pool::since(7, [131, 120, 100], [90, 88, 80]);
        assert_eq!(
            record(Some(pool)).line(),
            "over: 220.5ms busy 180.2 ticks 1 made 900e gone 3e 12img 40mesh 2pipe pool 7w 41in 32out 20done 31q covered | rareicon::world::water::survey 90.50;"
        );
        assert!(record(None).line().contains(" pool - covered |"));
    }

    #[test]
    fn a_pool_that_counted_past_its_last_is_read_over_it() {
        let pool = Pool::since(1, [2, 1, 1], [usize::MAX, usize::MAX, usize::MAX]);
        assert_eq!((pool.pushed, pool.popped, pool.finished), (3, 2, 2));
    }

    #[test]
    fn bursts_sum() {
        let mut made = Burst {
            spawned: 4,
            despawned: 0,
            images: 1,
            meshes: 2,
            pipelines: 1,
        };
        made.add(Burst {
            spawned: 1,
            despawned: 7,
            images: 1,
            meshes: 3,
            pipelines: 5,
        });
        assert_eq!(made.said(), " made 5e gone 7e 2img 5mesh 6pipe");
    }

    #[test]
    fn spawned_and_despawned_are_counted_apart() {
        let mut world = World::new();
        world.init_resource::<Burst>();
        let count = world.register_system(counted);
        world.run_system(count).unwrap();
        let first: Vec<Entity> = (0..5).map(|_| world.spawn_empty().id()).collect();
        world.run_system(count).unwrap();
        let burst = *world.resource::<Burst>();
        assert_eq!((burst.spawned, burst.despawned), (5, 0));

        world.spawn_empty();
        world.spawn_empty();
        for entity in &first[..3] {
            world.despawn(*entity);
        }
        world.run_system(count).unwrap();
        let burst = *world.resource::<Burst>();
        assert_eq!((burst.spawned, burst.despawned), (2, 3));

        world.run_system(count).unwrap();
        let burst = *world.resource::<Burst>();
        assert_eq!((burst.spawned, burst.despawned), (0, 0));
    }

    #[test]
    fn only_an_asset_added_is_counted() {
        let mut world = World::new();
        world.init_resource::<Burst>();
        world.init_resource::<Messages<AssetEvent<Image>>>();
        world.init_resource::<Messages<AssetEvent<Mesh>>>();
        let count = world.register_system(added);
        let id = Handle::<Image>::default().id();
        world.write_message(AssetEvent::Added { id });
        world.write_message(AssetEvent::Modified { id });
        world.run_system(count).unwrap();
        let burst = *world.resource::<Burst>();
        assert_eq!((burst.images, burst.meshes), (1, 0));
    }
}
