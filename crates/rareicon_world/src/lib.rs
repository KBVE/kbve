//! RareIcon's deterministic world: the noise the ground is made of, and the
//! grid it is addressed by.
//!
//! # Why this is a crate
//!
//! The client draws this world. The server rules on it -- whether a tree is
//! there to be cut, whether a slime has ground to stand on, whether a player
//! who claims to be somewhere could be. Neither sends the other a tile.
//!
//! That works because the world is not data, it is a *function*. There is no
//! seed and no save: [`noise::hash`] of a lattice coordinate decides everything,
//! so two machines agree about every pond and every tree without exchanging a
//! byte. What they have to exchange is only where that function has been
//! *contradicted* -- a felled tree, a mined stone -- and those are sparse,
//! small, and keyed by the same coordinates.
//!
//! None of which holds if the two ends compute different numbers. That is the
//! one invariant this crate exists to carry, and it is why the generator lives
//! here rather than inside the game binary where it started.
//!
//! # What belongs here, and what does not
//!
//! The dividing line is **what decides** against **what draws**.
//!
//! Whether a tile is under water belongs here; which of three greens the grass
//! beside it is drawn in does not. A tree's lattice cell belongs here; the
//! three thousand lines that rasterise its trunk and boughs do not. The server
//! needs the first of each pair and would pay for the second in compile time,
//! binary size and dependencies it has no use for.
#![deny(missing_docs)]

pub mod access;
pub mod airdrop;
pub mod array;
pub mod arrival;
pub mod art;
pub mod beat;
pub mod boulders;
pub mod bridge;
pub mod built_index;
pub mod calling;
pub mod chamfer;
pub mod charters;
pub mod chunk;
pub mod clock;
pub mod coast;
pub mod commute;
pub mod craft;
pub mod crew;
pub mod crop;
pub mod deed;
pub mod downed;
pub mod drainage;
pub mod estate;
pub mod faction;
pub mod farming;
pub mod fauna;
pub mod field;
pub mod fight;
pub mod figures;
pub mod furnished;
pub mod garrison;
pub mod gates;
pub mod generated;
pub mod great_doors;
pub mod ground;
pub mod habitat;
pub mod heal;
pub mod heart;
pub mod height;
pub mod homes;
pub mod interact;
pub mod items;
pub mod journey;
pub mod laid;
pub mod landmarks;
pub mod line;
pub mod live;
pub mod lying;
pub mod make;
#[cfg(feature = "bevy")]
pub mod marks;
pub mod memo;
pub mod money;
pub mod names;
pub mod nav;
pub mod noise;
pub mod overlay;
mod plateau;
#[cfg(test)]
mod png;
pub mod props;
pub mod quests;
pub mod realm;
pub mod rent;
pub mod river;
pub mod route;
pub mod rule;
pub mod seat;
pub mod settle;
pub mod settle_gen;
pub mod settlement;
pub mod sheet;
pub mod sizing;
pub mod spells;
pub mod spoken;
pub mod squad;
pub mod stance;
pub mod status;
pub mod steer;
pub mod stock;
pub mod streets;
pub mod structures;
pub mod takings;
pub mod terrain;
pub mod thievery;
pub mod translated;
pub mod transport;
pub mod treasury;
pub mod vessel;
pub mod view;
pub mod villagers;
pub mod wade;
pub mod wages;
pub mod warm;
pub mod watch;
pub mod wear;
pub mod weather;
pub mod yields;

pub use chunk::{CHUNK_SPAN, CHUNK_TILES, ChunkCoord, TILE_SIZE, TILES_PER_CHUNK, world_to_tile};
pub use clock::{Quarter, WorldTime};
pub use gates::{POSTS, goes_to};
pub use height::{
    Face, Fall, Patch, bank, face_at, fall, flight_at, height, is_face, is_lip, is_rim, shade,
    shelf, slide, walkable,
};
pub use noise::{field, hash, lerp, smoothstep, unit, value_noise, warp};
pub use overlay::Overlay;
pub use plateau::{Descent, STAIR_WIDE, Stair, levels_worked, stair_at, work_out_levels};
pub use props::{grove_at, roots_at, stone_at, tree_at};
pub use terrain::{Footing, footing_at, is_dirt, is_water, water_depth};
