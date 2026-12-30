//! The ground a chunk at a time, worked out once for the whole process and
//! read by everything that asks whether a tile can be stood on.
//!
//! A line was checked tile by tile from the noise -- a road's verge, a rim,
//! a chamfer -- for every walker every tick, and that was half of what
//! walking the world cost a server. Whoever works a chunk out on a worker
//! lays it here, a host's client and its server alike; a reader takes the
//! laid map as it stands, never waits on it and never works a chunk out
//! itself. A chunk not laid is answered the slow way, so laid or not the
//! answer is the same.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use bevy_math::IVec2;

use crate::chunk::ChunkCoord;
use crate::height::Patch;
use crate::memo::TileMap;

/// Each chunk laid, and when, by [`LAID_AT`]. By [`TileMap`]: every tile a
/// router asks whether it can stand on hashed its chunk by SipHash.
type Map = Arc<Chunks>;

type Chunks = TileMap<ChunkCoord, (Arc<Patch>, u64)>;

/// Chunks kept, past which the longest laid are taken up: a few megabytes,
/// more than a player crosses in a long session. Bounded here rather than by
/// whoever lays, so a host's client and server never take up each other's.
const MOST: usize = 4096;

static LAID: RwLock<Option<Map>> = RwLock::new(None);

/// Bumped on every change, so a thread takes the map again only then.
static LAID_AT: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static SEEN: RefCell<(u64, Option<Map>)> = const { RefCell::new((0, None)) };
}

/// The map as this thread last took it, taken again if it has changed and
/// nobody is laying it this instant.
fn with<R>(read: impl FnOnce(Option<&Chunks>) -> R) -> R {
    let now = LAID_AT.load(Ordering::Acquire);
    SEEN.with_borrow_mut(|seen| {
        if seen.0 != now
            && let Ok(laid) = LAID.try_read()
        {
            *seen = (now, laid.clone());
        }
        read(seen.1.as_deref())
    })
}

/// Whether `tile` can be stood on, where its chunk is laid.
pub fn walkable(tile: IVec2) -> Option<bool> {
    with(|laid| laid?.get(&ChunkCoord::from_tile(tile))?.0.walkable(tile))
}

/// Whether `tile` stands in a wood, where its chunk is laid.
pub fn wooded(tile: IVec2) -> Option<bool> {
    with(|laid| laid?.get(&ChunkCoord::from_tile(tile))?.0.wooded(tile))
}

/// How deep the water is on `tile`, where its chunk is laid.
pub fn depth(tile: IVec2) -> Option<u8> {
    with(|laid| laid?.get(&ChunkCoord::from_tile(tile))?.0.depth(tile))
}

/// Whether `tile` is damp ground, where its chunk is laid.
pub fn damp(tile: IVec2) -> Option<bool> {
    with(|laid| laid?.get(&ChunkCoord::from_tile(tile))?.0.damp(tile))
}

/// The height of `tile`, where its chunk is laid.
pub fn height(tile: IVec2) -> Option<i32> {
    with(|laid| laid?.get(&ChunkCoord::from_tile(tile))?.0.height(tile))
}

/// A chunk laid, to share rather than work out again.
pub fn get(chunk: ChunkCoord) -> Option<Arc<Patch>> {
    with(|laid| Some(laid?.get(&chunk)?.0.clone()))
}

/// How many chunks are laid.
pub fn count() -> usize {
    with(|laid| laid.map_or(0, Chunks::len))
}

/// Lays `patches`, each over any of its chunk already laid; or, while
/// somebody else is laying, hands them back to be laid on a later tick.
#[must_use = "what could not be laid this instant is laid again later"]
pub fn lay(patches: Vec<Arc<Patch>>) -> Vec<Arc<Patch>> {
    if patches.is_empty() {
        return patches;
    }
    let Ok(mut laid) = LAID.try_write() else {
        return patches;
    };
    // Pointers only, so a reader holding the last map is never written under.
    let mut map = laid.as_deref().cloned().unwrap_or_default();
    let now = LAID_AT.load(Ordering::Acquire);
    for patch in patches {
        map.insert(patch.at(), (patch, now));
    }
    if map.len() > MOST {
        let mut ages: Vec<u64> = map.values().map(|(_, when)| *when).collect();
        ages.sort_unstable();
        let oldest_kept = ages[map.len() - MOST * 3 / 4];
        map.retain(|_, (_, when)| *when >= oldest_kept);
    }
    *laid = Some(Arc::new(map));
    LAID_AT.fetch_add(1, Ordering::Release);
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::TILE_SIZE;
    use bevy_math::Vec2;

    /// Lines across ground laid and the same ground not are told the same:
    /// what a laid chunk answers is what the noise answers.
    #[test]
    fn a_line_is_judged_the_same_laid_or_not() {
        use crate::route::{Unknown, blocked};
        let tile = TILE_SIZE as f32;
        let middle = ChunkCoord(IVec2::new(1, 1));
        let start = middle.origin_tile().as_vec2() * tile;
        let lines: Vec<(Vec2, Vec2)> = (0..64)
            .map(|k| {
                let from = start + Vec2::new((k % 8) as f32 * 37.0, (k / 8) as f32 * 41.0);
                let turn = Vec2::from_angle(k as f32 * 0.7);
                (from, from + turn * (60.0 + (k % 5) as f32 * 70.0))
            })
            .collect();
        let judged = || -> Vec<bool> {
            lines
                .iter()
                .map(|(from, to)| blocked(*from, *to, &Unknown))
                .collect()
        };
        let before = judged();
        let around: Vec<Arc<Patch>> = (-1..=2)
            .flat_map(|y| (-1..=2).map(move |x| ChunkCoord(middle.0 + IVec2::new(x, y))))
            .map(|chunk| Arc::new(Patch::of(chunk)))
            .collect();
        assert!(lay(around).is_empty());
        assert!(get(middle).is_some());
        assert_eq!(judged(), before);
    }

    /// A laid chunk answers every one of its tiles as the noise does.
    #[test]
    fn a_laid_chunk_answers_as_the_noise_does() {
        let chunk = ChunkCoord(IVec2::new(-2, 3));
        assert!(lay(vec![Arc::new(Patch::of(chunk))]).is_empty());
        let origin = chunk.origin_tile();
        for y in 0..crate::chunk::CHUNK_TILES as i32 {
            for x in 0..crate::chunk::CHUNK_TILES as i32 {
                let tile = origin + IVec2::new(x, y);
                assert_eq!(walkable(tile), Some(crate::height::walkable(tile)));
                assert_eq!(height(tile), Some(crate::height::height(tile)));
            }
        }
    }
}
