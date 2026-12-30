//! How deep somebody standing in a pond is in it, and how much that slows
//! them: what the client draws a wader by and what both ends walk by.

use bevy_math::{IVec2, Vec2};

use crate::chunk::world_to_tile;
use crate::rule::Rule;
use crate::structures::Storey;
use crate::weather::Weather;

/// How far from the bank the water reaches its deepest, in tiles. Far enough
/// that wading out is a walk rather than a step: at four tiles a pond went
/// waist deep before the shore was out of arm's reach.
pub const SHELVES_OVER: f32 = 7.0;

/// How far either way a bank is looked for.
pub const LOOK: i32 = 8;

/// The deepest, as [`sounded`] counts it.
pub const DEEPEST: u8 = u8::MAX;

/// How deep `tile` is, in [`DEEPEST`]ths of the deepest a wader goes, with
/// the water as `wet` says: nought on dry ground and on a pier.
pub fn sounded(tile: IVec2, wet: impl Fn(IVec2) -> bool) -> u8 {
    if crate::field::ford(tile) {
        return crate::field::FORD_DEPTH;
    }
    if !wet(tile) || crate::settlement::footway(tile) {
        return 0;
    }
    // Straight, not shelving: a curve that drops away fastest at the bank puts
    // a figure waist deep a step from dry ground.
    let shelf = crate::terrain::from_the_bank_by(tile, LOOK, wet)
        .map_or(1.0, |out| (out / SHELVES_OVER).clamp(0.0, 1.0));
    (shelf * f32::from(DEEPEST)).round() as u8
}

static SOUNDED: crate::memo::Shared<IVec2, u8> = crate::memo::Shared::new(KEPT * 4);

const KEPT: usize = 4_096;

thread_local! {
    static SOUNDED_HERE: std::cell::RefCell<crate::memo::TileMap<IVec2, u8>> =
        std::cell::RefCell::new(crate::memo::TileMap::default());
}

/// How deep `tile` is, from nought on dry ground to one at the deepest: read
/// off the laid chunk, or sounded where it is not laid yet, alike either way.
pub fn depth(tile: IVec2) -> f32 {
    let sounded = crate::laid::depth(tile).unwrap_or_else(|| {
        SOUNDED.recall(&SOUNDED_HERE, KEPT, tile, || {
            sounded(tile, crate::terrain::is_water)
        })
    });
    f32::from(sounded) / f32::from(DEEPEST)
}

/// Whether `tile` is damp ground out of the water: the wet sand at a pond's
/// edge and the hollows it has left, mud in the rain.
pub fn muddy(tile: IVec2) -> bool {
    !crate::terrain::is_water(tile) && crate::terrain::is_damp(tile)
}

/// What a body standing at `at` on `on` in `weather` walks at, as a share of
/// its pace on dry ground: [`Rule::Wading`]'s `less` at the deepest, easing
/// to nothing at the bank, and the rain's on mud. Nobody on a deck or a floor
/// is in the water or the mud under it.
pub fn pace_share(at: Vec2, on: Storey, weather: Weather) -> f32 {
    if on != Storey::GROUND {
        return 1.0;
    }
    let tile = world_to_tile(at);
    let depth = depth(tile);
    let share = match depth > 0.0 {
        true => 1.0 - depth * (1.0 - Rule::Wading.share().less),
        false => {
            let mud = crate::weather::mud_share(weather);
            match mud < 1.0 && crate::laid::damp(tile).unwrap_or_else(|| muddy(tile)) {
                true => mud,
                false => 1.0,
            }
        }
    };
    match share < 1.0 && !crate::bridge::on_deck(at) {
        true => share,
        false => 1.0,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::chunk::TILE_SIZE;

    /// A tile as deep as a wader goes, walkable and off any deck, near the
    /// origin.
    pub(crate) fn deep_water() -> IVec2 {
        (0..400)
            .flat_map(|ring: i32| {
                (-ring..=ring).flat_map(move |y| {
                    (-ring..=ring)
                        .filter(move |x| x.abs() == ring || y.abs() == ring)
                        .map(move |x| IVec2::new(x, y) * 3)
                })
            })
            .find(|tile| {
                crate::height::walkable(*tile)
                    && sounded(*tile, crate::terrain::is_water) == DEEPEST
                    && !crate::bridge::on_deck(centre(*tile))
            })
            .expect("a pond near the origin")
    }

    pub(crate) fn centre(tile: IVec2) -> Vec2 {
        (tile.as_vec2() + 0.5) * TILE_SIZE as f32
    }

    #[test]
    fn the_deep_water_slows_by_the_rows_share_and_dry_ground_not_at_all() {
        let wading = Rule::Wading.share().less;
        assert!(wading < 1.0);
        let deep = deep_water();
        assert_eq!(
            pace_share(centre(deep), Storey::GROUND, Weather::Clear),
            wading
        );
        assert_eq!(pace_share(centre(deep), Storey::DECK, Weather::Clear), 1.0);
        let bank = (1..32)
            .map(|k| deep + IVec2::X * k)
            .find(|tile| !crate::terrain::is_water(*tile))
            .expect("a bank east of the pond");
        assert_eq!(
            pace_share(centre(bank), Storey::GROUND, Weather::Clear),
            1.0
        );
        let shallow = pace_share(centre(bank - IVec2::X), Storey::GROUND, Weather::Clear);
        assert!(shallow > wading && shallow < 1.0, "{shallow} at the edge");
    }

    /// A walkable tile of damp ground out of the water, off any deck, near the
    /// origin.
    pub(crate) fn mud() -> IVec2 {
        (0..400)
            .flat_map(|ring: i32| {
                (-ring..=ring).flat_map(move |y| {
                    (-ring..=ring)
                        .filter(move |x| x.abs() == ring || y.abs() == ring)
                        .map(move |x| IVec2::new(x, y) * 3)
                })
            })
            .find(|tile| {
                crate::height::walkable(*tile)
                    && muddy(*tile)
                    && depth(*tile) == 0.0
                    && !crate::bridge::on_deck(centre(*tile))
            })
            .expect("damp ground near the origin")
    }

    #[test]
    fn rain_makes_damp_ground_slow_and_nothing_else_does() {
        let rain = Rule::Rain.share().less;
        assert!(rain < 1.0);
        let at = centre(mud());
        assert_eq!(pace_share(at, Storey::GROUND, Weather::Rain), rain);
        for weather in [Weather::Clear, Weather::Overcast, Weather::Fog] {
            assert_eq!(pace_share(at, Storey::GROUND, weather), 1.0);
        }
        let deep = centre(deep_water());
        assert_eq!(
            pace_share(deep, Storey::GROUND, Weather::Rain),
            pace_share(deep, Storey::GROUND, Weather::Clear),
            "the water itself is no muddier for the rain"
        );
    }

    /// A laid chunk holds the same damp ground the noise does.
    #[test]
    fn a_laid_chunk_holds_the_mud_the_noise_does() {
        let chunk = crate::chunk::ChunkCoord::from_tile(mud());
        let patch = crate::height::Patch::of(chunk);
        let origin = chunk.origin_tile();
        for y in 0..crate::chunk::CHUNK_TILES as i32 {
            for x in 0..crate::chunk::CHUNK_TILES as i32 {
                let tile = origin + IVec2::new(x, y);
                assert_eq!(patch.damp(tile), Some(muddy(tile)), "at {tile}");
            }
        }
    }

    #[test]
    fn nobody_on_a_bridge_deck_is_slowed() {
        let decked: Vec<Vec2> = (-3..3)
            .flat_map(|y| (-3..3).map(move |x| IVec2::new(x, y)))
            .flat_map(|province| crate::settle::roads_in(province).to_vec())
            .flat_map(|road| road.bridges)
            .map(|span| {
                span.tiles()
                    .filter(|tile| depth(*tile) > 0.0)
                    .map(centre)
                    .filter(|at| crate::bridge::on_deck(*at))
                    .collect::<Vec<_>>()
            })
            .find(|decked| !decked.is_empty())
            .expect("no bridge over water near the spawn");
        for at in decked {
            assert_eq!(
                pace_share(at, Storey::GROUND, Weather::Clear),
                1.0,
                "slowed on {at}"
            );
        }
    }

    /// A laid chunk sounds every tile as the noise does, so a body is slowed
    /// alike on an end that has laid it and one that has not.
    #[test]
    fn a_laid_chunk_sounds_as_the_noise_does() {
        let deep = deep_water();
        let chunk = crate::chunk::ChunkCoord::from_tile(deep);
        let patch = crate::height::Patch::of(chunk);
        let origin = chunk.origin_tile();
        let mut wet = 0;
        for y in 0..crate::chunk::CHUNK_TILES as i32 {
            for x in 0..crate::chunk::CHUNK_TILES as i32 {
                let tile = origin + IVec2::new(x, y);
                let slow = sounded(tile, crate::terrain::is_water);
                assert_eq!(patch.depth(tile), Some(slow), "at {tile}");
                wet += usize::from(slow > 0);
            }
        }
        assert!(wet > 0);
        let unlaid = depth(deep);
        assert!(crate::laid::lay(vec![std::sync::Arc::new(patch)]).is_empty());
        assert_eq!(crate::laid::depth(deep), Some(DEEPEST));
        assert_eq!(depth(deep), unlaid);
    }
}
