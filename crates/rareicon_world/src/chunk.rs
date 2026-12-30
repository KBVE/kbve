//! Chunk addressing: the coordinate system the rest of the world keys off.
//!
//! Everything here is pure arithmetic with no ECS, which is the point.
//! Streaming decides what to load from a chunk coordinate, replication decides
//! what to send from the same one, and the conversion between world position,
//! tile and chunk has to be one implementation that both ends agree on.
//!
//! It is also the world's *identity*. A tree is its lattice cell, a flower is
//! its tile, and a chunk is the set of both -- so a delta recorded against one
//! of these coordinates means the same thing to a client, to a server, and to
//! a save file written a month ago.

#[cfg(feature = "bevy")]
use bevy_ecs::prelude::Component;
use bevy_math::{IVec2, Vec2};

/// Pixels per tile. The Resurrected RPG sheets are drawn on a 16px grid, and
/// the Aseprite sources declare that grid, so this is the art's number rather
/// than a choice.
pub const TILE_SIZE: u32 = 16;

/// Tiles along one edge of a chunk.
///
/// A chunk is the unit of loading, of drawing and eventually of network
/// interest, so the size is a compromise: large enough that the streamer is not
/// churning entities every few steps, small enough that one chunk leaving the
/// ring does not free a visible slab of the world.
pub const CHUNK_TILES: u32 = 32;

/// World-space length of a chunk edge.
pub const CHUNK_SPAN: f32 = (TILE_SIZE * CHUNK_TILES) as f32;

/// Tiles in a chunk. `TilemapChunkTileData` must be exactly this long.
pub const TILES_PER_CHUNK: usize = (CHUNK_TILES * CHUNK_TILES) as usize;

/// Which chunk of the world, in chunks. Doubles as the component that marks a
/// spawned chunk entity so the streamer can find what is already loaded.
///
/// The `Component` derive is behind the `bevy` feature: the client puts these
/// on entities, the server only ever computes with them.
#[cfg_attr(feature = "bevy", derive(Component))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChunkCoord(pub IVec2);

/// Converts a world position to the tile containing it.
///
/// `div_euclid` rather than integer division: `-1.0 / 16` truncates toward zero
/// and would put the first tile left of the origin at tile 0, folding two
/// columns of the world onto one.
pub fn world_to_tile(position: Vec2) -> IVec2 {
    IVec2::new(
        (position.x / TILE_SIZE as f32).floor() as i32,
        (position.y / TILE_SIZE as f32).floor() as i32,
    )
}

impl ChunkCoord {
    /// The chunk containing a world position.
    pub fn from_world(position: Vec2) -> Self {
        Self::from_tile(world_to_tile(position))
    }

    /// The chunk containing a world tile.
    pub fn from_tile(tile: IVec2) -> Self {
        Self(IVec2::new(
            tile.x.div_euclid(CHUNK_TILES as i32),
            tile.y.div_euclid(CHUNK_TILES as i32),
        ))
    }

    /// The world tile at this chunk's minimum corner.
    pub fn origin_tile(self) -> IVec2 {
        self.0 * CHUNK_TILES as i32
    }

    /// The world position of this chunk's centre.
    ///
    /// `TilemapChunk` draws centred on its transform, so this is where the
    /// chunk entity goes.
    pub fn center(self) -> Vec2 {
        (self.0.as_vec2() + Vec2::splat(0.5)) * CHUNK_SPAN
    }

    /// Chebyshev distance to another chunk, in chunks.
    ///
    /// Chebyshev rather than Euclidean because the loaded region is a square
    /// ring: this is the number the streamer compares against its radius.
    pub fn ring_distance(self, other: Self) -> i32 {
        let delta = (self.0 - other.0).abs();
        delta.x.max(delta.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_left_of_the_origin_do_not_fold_onto_it() {
        // The bug this guards: truncating division maps both -1.0 and +1.0 to
        // tile 0, so the world is mirrored across the origin.
        assert_eq!(world_to_tile(Vec2::new(0.0, 0.0)), IVec2::new(0, 0));
        assert_eq!(world_to_tile(Vec2::new(15.9, 0.0)), IVec2::new(0, 0));
        assert_eq!(world_to_tile(Vec2::new(-0.1, 0.0)), IVec2::new(-1, 0));
        assert_eq!(world_to_tile(Vec2::new(-16.0, 0.0)), IVec2::new(-1, 0));
        assert_eq!(world_to_tile(Vec2::new(-16.1, 0.0)), IVec2::new(-2, 0));
    }

    #[test]
    fn negative_chunks_are_the_same_width_as_positive_ones() {
        let span = CHUNK_TILES as i32;
        assert_eq!(ChunkCoord::from_tile(IVec2::new(0, 0)).0, IVec2::new(0, 0));
        assert_eq!(
            ChunkCoord::from_tile(IVec2::new(span - 1, 0)).0,
            IVec2::new(0, 0)
        );
        assert_eq!(
            ChunkCoord::from_tile(IVec2::new(-1, 0)).0,
            IVec2::new(-1, 0)
        );
        assert_eq!(
            ChunkCoord::from_tile(IVec2::new(-span, 0)).0,
            IVec2::new(-1, 0)
        );
        assert_eq!(
            ChunkCoord::from_tile(IVec2::new(-span - 1, 0)).0,
            IVec2::new(-2, 0)
        );
    }

    #[test]
    fn a_chunks_center_lands_back_in_that_chunk() {
        for coord in [(0, 0), (3, -2), (-5, -7), (-1, 4)] {
            let chunk = ChunkCoord(IVec2::from(coord));
            assert_eq!(ChunkCoord::from_world(chunk.center()), chunk);
        }
    }

    #[test]
    fn origin_tile_is_the_chunks_minimum_corner() {
        let chunk = ChunkCoord(IVec2::new(-1, 2));
        let origin = chunk.origin_tile();
        assert_eq!(ChunkCoord::from_tile(origin), chunk);
        // One tile below the corner belongs to the neighbour.
        assert_ne!(ChunkCoord::from_tile(origin - IVec2::ONE), chunk);
    }

    #[test]
    fn ring_distance_is_square_not_round() {
        let origin = ChunkCoord(IVec2::ZERO);
        // A diagonal neighbour is one ring out, the same as a cardinal one.
        assert_eq!(origin.ring_distance(ChunkCoord(IVec2::new(1, 1))), 1);
        assert_eq!(origin.ring_distance(ChunkCoord(IVec2::new(0, 1))), 1);
        assert_eq!(origin.ring_distance(ChunkCoord(IVec2::new(-2, 1))), 2);
    }
    #[test]
    fn adjacent_chunk_centers_and_corner_tiles_agree_across_both_axes() {
        let origin = ChunkCoord(IVec2::ZERO);
        for x in -2i32..=2 {
            for y in -2i32..=2 {
                let chunk = ChunkCoord(IVec2::new(x, y));
                let first = chunk.origin_tile();
                let last = first + IVec2::splat(CHUNK_TILES as i32 - 1);
                assert_eq!(ChunkCoord::from_world(chunk.center()), chunk);
                assert_eq!(ChunkCoord::from_tile(first), chunk);
                assert_eq!(ChunkCoord::from_tile(last), chunk);
                assert_eq!(
                    ChunkCoord::from_tile(last + IVec2::ONE).0,
                    chunk.0 + IVec2::ONE
                );
                assert_eq!(chunk.ring_distance(origin), x.abs().max(y.abs()));
            }
        }
    }
}
