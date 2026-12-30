//! Where the world puts its docks: one tower beside each town and city in the
//! realm round the spawn, on open level ground at the end of a short way up
//! from a road, as the hand-made dock rows stand. A busy place gets a bigger
//! tower, never a second one beside it.
//!
//! Worked out from the sites, the roads and the ground alone, never from a
//! laid out place. That is a quarter of a minute of laying roads, so it is
//! worked out ahead of time and baked into [`baked`]; the ignored test
//! `the_baked_docks_are_the_worlds` says when the world has moved from under
//! it, and writes it again with `REBAKE_DOCKS=1`.

mod baked;

use std::cell::Cell;

use bevy_math::{IVec2, Vec2};
use once_cell::race::OnceBox;

use crate::chunk::TILE_SIZE;
use crate::generated::kept_site;
use crate::height::{height, walkable};
use crate::noise::hash;
#[cfg(test)]
use crate::settle::REGION;
use crate::settle::{beside_road, road_at, under_gate};
#[cfg(test)]
use crate::settle_gen::{Site, Tier};
use crate::structures::SHAPES;
use crate::terrain::{is_damp, is_water};

/// Tiles round the spawn whose towns and cities have docks: four minutes'
/// flight edge to edge. The world goes on for ever; the tower list may not.
pub const REALM: f32 = 1_500.0;

/// A dock's row with a tower of `shape`, laid as the hand-made ones are, in
/// tiles: the tower, a tile either side and behind, and the way up before it.
pub fn footprint(shape: usize) -> IVec2 {
    (SHAPES[shape] * 2.0).as_ivec2() + IVec2::new(2, TOWER_AT.y + 1)
}

/// Its tower's lot, from the row's south-west tile.
pub const TOWER_AT: IVec2 = IVec2::new(1, 4);
/// The way up to the tower from the south: its south-west tile and size.
pub const WAY_UP: (IVec2, IVec2) = (IVec2::new(4, 0), IVec2::new(3, 4));

/// The `dock-tower-*` rows, in the order of [`SHAPES`].
pub const TOWERS: [&str; 3] = ["dock-tower-16x16", "dock-tower-15x14", "dock-tower-14x14"];

/// Tiles a dock's row keeps off any site, so a town grows no house against it.
const OFF_SITES: i32 = 6;
/// Tiles from the foot of the way up to a road, and the most it is put back
/// from one where no ground nearer will take it.
#[cfg(test)]
const ROAD_WITHIN: f32 = 4.0;
const ROAD_BACK: f32 = 12.0;
/// Tiles between two places' towers.
#[cfg(test)]
const OFF_DOCKS: f32 = 30.0;
/// Tiles round a town's way in looked over for ground to stand a dock on.
#[cfg(test)]
const LOOKS: [i32; 5] = [64, 96, 128, 160, 192];
/// Tiles between the spots looked at: a dock's row is sixteen or more across, so a
/// spot or two either way is the same ground.
#[cfg(test)]
const EVERY: i32 = 2;

/// A dock the world places.
#[derive(Clone, Debug)]
pub struct Placed {
    /// The region of the town it serves.
    pub town: IVec2,
    /// Its row's south-west tile.
    pub corner: IVec2,
    /// Its tower's `dock-tower-*` row.
    pub tower: &'static str,
    /// Half its core, in tiles: one of [`SHAPES`].
    pub half: Vec2,
    /// Its row's size, in tiles: [`footprint`] of its shape.
    pub extent: IVec2,
    /// Where the tower stands, in world units: the middle of its core.
    pub stands: Vec2,
    /// What routes name it by.
    pub slug: String,
    /// What it is called.
    pub named: String,
    /// Whether the place it serves is a city, which the royal round calls at.
    pub city: bool,
}

thread_local! {
    static PLACING: Cell<bool> = const { Cell::new(false) };
}

/// Whether this thread is placing the world's docks: everything asked while
/// it does answers as if they were not there yet, which they are not.
pub fn placing() -> bool {
    PLACING.get()
}

/// Every dock the world places, town by town, in region order, as baked.
pub fn placed() -> &'static [Placed] {
    static PLACED: OnceBox<Vec<Placed>> = OnceBox::new();
    PLACED.get_or_init(|| {
        Box::new(
            baked::DOCKS
                .iter()
                .map(|one| dock(one.town, one.corner, usize::from(one.shape), one.city))
                .collect(),
        )
    })
}

/// The dock the world places for the town in `region`, if it has one.
pub fn of_town(region: IVec2) -> Option<&'static Placed> {
    placed().iter().find(|dock| dock.town == region)
}

/// The tiles a dock's row takes: its south-west tile and the tile past its
/// north-east one.
pub fn rect(dock: &Placed) -> (IVec2, IVec2) {
    (dock.corner, dock.corner + dock.extent)
}

/// A dock as [`baked`] keeps it: all the rest follows from these.
pub(crate) struct Baked {
    town: IVec2,
    corner: IVec2,
    shape: u8,
    city: bool,
}

/// Whether `tile` is under a baked dock or close by its tower: ground a
/// plateau's corner is not cut from. Read off the table, not [`placed`],
/// which asks the walk rule that asks this.
pub(crate) fn under_a_dock(tile: IVec2) -> bool {
    const ROUND: IVec2 = IVec2::splat(3);
    baked::DOCKS.iter().any(|dock| {
        let extent = footprint(usize::from(dock.shape));
        let (low, high) = (dock.corner - ROUND, dock.corner + extent + ROUND);
        tile.cmpge(low).all() && tile.cmplt(high).all()
    })
}

/// [`placed`] worked out from the world afresh.
#[cfg(test)]
fn worked_out() -> Vec<Placed> {
    let _blind = crate::generated::blind();
    let was = PLACING.replace(true);
    let mut placed: Vec<Placed> = Vec::new();
    for site in realm() {
        let found = place(&site, &placed);
        placed.extend(found);
    }
    PLACING.set(was);
    placed
}

/// The towns and cities in the realm, in region order.
#[cfg(test)]
fn realm() -> Vec<Site> {
    let reach = (REALM / REGION as f32).ceil() as i32 + 1;
    (-reach..=reach)
        .flat_map(|y| (-reach..=reach).map(move |x| IVec2::new(x, y)))
        // A hash, where a site asks the ground: most squares hold no town.
        .filter(|region| crate::settle::kind(*region) == crate::settle::Kind::Town)
        .filter_map(kept_site)
        .filter(|site| matches!(site.tier, Tier::Town | Tier::City))
        .filter(|site| site.centre.as_vec2().length() <= REALM)
        .collect()
}

/// A place's one tower, on the nearest good ground to where its way in meets
/// the road, kept clear of every other dock: looked for further out where the
/// ground near is too broken.
#[cfg(test)]
fn place(site: &Site, taken: &[Placed]) -> Option<Placed> {
    let front = crate::settle::network::way_in(site.seed)
        .map(|door| door.front)
        .unwrap_or(site.centre.as_vec2());
    let wanted = match site.tier {
        Tier::City => 0,
        _ => (hash(site.seed) % SHAPES.len() as u32) as usize,
    };
    // Where its own shape finds no ground, another: every shape keeps its
    // berths apart, and a place with no tower has no ships.
    let shapes = std::iter::once(wanted).chain((0..SHAPES.len()).filter(move |s| *s != wanted));
    // Beside a road first, and only where no ground beside one will take it a
    // few tiles back from one: where the only level ground lies along a road
    // run on the slant, a row its way up ends beside cuts across it.
    let reaches = [ROAD_WITHIN, ROAD_BACK];
    let tries = reaches.into_iter().flat_map(|reach| {
        shapes
            .clone()
            .flat_map(move |shape| LOOKS.map(move |looks| (reach, shape, looks)))
    });
    for (reach, shape, looks) in tries {
        let mut nearest: Vec<IVec2> = (-looks..=looks)
            .step_by(EVERY as usize)
            .flat_map(|y| {
                (-looks..=looks)
                    .step_by(EVERY as usize)
                    .map(move |x| IVec2::new(x, y))
            })
            .map(|step| front.floor().as_ivec2() + step - IVec2::new(footprint(shape).x / 2, 0))
            .collect();
        nearest.sort_by(|one, other| {
            mouth(*one)
                .distance_squared(front)
                .total_cmp(&mouth(*other).distance_squared(front))
                .then((one.y, one.x).cmp(&(other.y, other.x)))
        });
        let found = nearest.into_iter().find(|corner| {
            let at = core(*corner, shape);
            taken
                .iter()
                .all(|other| at.distance(other.stands / TILE_SIZE as f32) >= OFF_DOCKS)
                && found_from(site.seed, *corner, shape)
                && beside_road(mouth(*corner), reach)
                && stands_on(*corner, shape)
        });
        if let Some(corner) = found {
            return Some(dock(site.seed, corner, shape, site.tier == Tier::City));
        }
    }
    None
}

/// Whether a dock of `shape` with its row at `corner`, shafts and all, is in
/// the regions round its town's: a place is looked for from a tile only among
/// those, so a tower further off was never found from its own floor -- trees
/// grew in it and nobody kept to its walls.
#[cfg(test)]
fn found_from(town: IVec2, corner: IVec2, shape: usize) -> bool {
    let tile = TILE_SIZE as f32;
    let (low, high) =
        crate::structures::Structure::at(core(corner, shape) * tile, SHAPES[shape]).bounds();
    let low = (low / tile).floor().as_ivec2().min(corner);
    let high =
        ((high / tile).ceil().as_ivec2() - IVec2::ONE).max(corner + footprint(shape) - IVec2::ONE);
    [
        low,
        high,
        IVec2::new(low.x, high.y),
        IVec2::new(high.x, low.y),
    ]
    .into_iter()
    .all(|at| (crate::settle::region_of(at) - town).abs().max_element() <= 1)
}

/// Where the way up meets the ground outside the row, in tiles.
fn mouth(corner: IVec2) -> Vec2 {
    corner.as_vec2() + Vec2::new(WAY_UP.0.x as f32 + WAY_UP.1.x as f32 / 2.0, -0.5)
}

/// Whether a dock's row may stand with its south-west tile at `corner`: open,
/// dry, level, out of every road, site and hand-made place, and its way up
/// ending by a road; and so may the whole of its tower of `shape`, whose lift
/// shafts stand out past the row.
pub fn stands_on(corner: IVec2, shape: usize) -> bool {
    let tile = TILE_SIZE as f32;
    let (tower_low, tower_high) =
        crate::structures::Structure::at(core(corner, shape) * tile, SHAPES[shape]).bounds();
    let tower_low = (tower_low / tile).floor().as_ivec2();
    let tower_high = (tower_high / tile).ceil().as_ivec2();
    let extent = footprint(shape);
    let (low, high) = (corner.min(tower_low), (corner + extent).max(tower_high));
    let grown = |(a, b): (IVec2, IVec2), by: i32| (a - IVec2::splat(by), b + IVec2::splat(by));
    let overlaps = |(a, b): (IVec2, IVec2)| low.cmplt(b).all() && a.cmplt(high).all();
    if !beside_road(mouth(corner), ROAD_BACK) {
        return false;
    }
    if crate::settlement::settlements()
        .iter()
        .any(|row| overlaps(grown((row.origin, row.origin + row.extent), OFF_SITES)))
    {
        return false;
    }
    let home = crate::settle::region_of(corner + extent / 2);
    let crowded = (-1..=1)
        .flat_map(|y| (-1..=1).map(move |x| home + IVec2::new(x, y)))
        .filter_map(kept_site)
        .any(|site| overlaps(grown(site.bounds(), OFF_SITES)));
    if crowded {
        return false;
    }
    let level = height(corner);
    (low.y..high.y).all(|y| {
        (low.x..high.x).all(|x| {
            let tile = IVec2::new(x, y);
            let at = tile.as_vec2() + Vec2::splat(0.5);
            walkable(tile)
                && height(tile) == level
                && !is_water(tile)
                && !is_damp(tile)
                && road_at(at) <= 0.0
                && !under_gate(at)
        })
    })
}

/// The middle of the tower's core, in tiles, as a hand-made dock's is worked
/// out from its lot.
fn core(corner: IVec2, shape: usize) -> Vec2 {
    let half = SHAPES[shape];
    let even = |half: f32| if half.fract() == 0.0 { 0.5 } else { 0.0 };
    (corner + TOWER_AT).as_vec2() + half - Vec2::new(even(half.x), even(half.y))
}

fn dock(town: IVec2, corner: IVec2, shape: usize, city: bool) -> Placed {
    Placed {
        town,
        corner,
        tower: TOWERS[shape],
        half: SHAPES[shape],
        extent: footprint(shape),
        stands: core(corner, shape) * TILE_SIZE as f32,
        slug: format!("generated-dock-{}-{}", town.x, town.y),
        named: format!("{} Station", named(town)),
        city,
    }
}

/// What a generated town is called until towns are named properly: a made-up
/// name, with where it is so two alike are told apart.
pub fn named(region: IVec2) -> String {
    const FIRST: [&str; 16] = [
        "Ash", "Bram", "Dun", "Elm", "Fern", "Gar", "Hol", "Kel", "Lin", "Mar", "Oak", "Pen",
        "Rook", "Stan", "Thorn", "Wen",
    ];
    const LAST: [&str; 16] = [
        "wick", "mere", "ford", "ley", "stead", "by", "holm", "ton", "worth", "dale", "croft",
        "bury", "haven", "moor", "field", "gate",
    ];
    let roll = hash(region + IVec2::new(24_593, -77_141)) as usize;
    format!(
        "{}{} ({}, {})",
        FIRST[roll % FIRST.len()],
        LAST[(roll / FIRST.len()) % LAST.len()],
        region.x,
        region.y
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_town_and_city_in_the_realm_has_one_tower() {
        let placed = placed();
        let towns = realm();
        assert!(towns.len() > 10, "only {} towns in the realm", towns.len());
        for site in &towns {
            let mine = placed.iter().filter(|dock| dock.town == site.seed).count();
            assert_eq!(
                mine, 1,
                "{:?} at {} has {mine} towers",
                site.tier, site.centre
            );
        }
        assert_eq!(placed.len(), towns.len(), "a tower stands for nobody");
    }

    #[test]
    fn a_dock_stands_on_open_level_ground_off_every_site_and_by_a_road() {
        for dock in placed() {
            let shape = TOWERS
                .iter()
                .position(|tower| *tower == dock.tower)
                .unwrap_or(0);
            assert!(
                stands_on(dock.corner, shape),
                "{} at {}",
                dock.slug,
                dock.corner
            );
        }
    }

    #[test]
    fn every_dock_is_found_from_its_own_floor() {
        for dock in placed() {
            let shape = TOWERS
                .iter()
                .position(|tower| *tower == dock.tower)
                .unwrap_or(0);
            assert!(
                found_from(dock.town, dock.corner, shape),
                "{} at {}",
                dock.slug,
                dock.corner
            );
            let middle = crate::world_to_tile(dock.stands);
            assert!(
                crate::generated::covers(middle),
                "{}: its floor is open ground",
                dock.slug
            );
        }
    }

    #[test]
    fn two_places_towers_stand_well_apart() {
        let placed = placed();
        let tile = TILE_SIZE as f32;
        for (at, one) in placed.iter().enumerate() {
            for other in &placed[at + 1..] {
                let apart = one.stands.distance(other.stands) / tile;
                assert!(
                    apart >= OFF_DOCKS - 1.0,
                    "{} and {} are {apart} apart",
                    one.slug,
                    other.slug
                );
            }
        }
    }

    #[test]
    fn a_name_is_a_word_and_where_it_is() {
        let name = named(IVec2::new(12, -4));
        assert!(name.ends_with(" (12, -4)"), "{name}");
        assert_eq!(name, named(IVec2::new(12, -4)));
        assert!(
            name.chars().next().is_some_and(char::is_uppercase),
            "{name}"
        );
    }

    /// The baked docks are where the world would put them today. Slow -- it
    /// lays the realm's roads -- so run by hand and by CI, in release.
    #[test]
    #[ignore = "lays the realm's roads; run in release"]
    fn the_baked_docks_are_the_worlds() {
        let fresh = worked_out();
        if std::env::var_os("REBAKE_DOCKS").is_some() {
            let path = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/transport/stations/baked.rs"
            );
            std::fs::write(path, bake(&fresh)).expect("the baked docks are written");
            return;
        }
        let as_baked = |dock: &Placed| {
            (
                dock.town,
                dock.corner,
                dock.tower,
                dock.slug.clone(),
                dock.city,
            )
        };
        assert_eq!(
            placed().iter().map(as_baked).collect::<Vec<_>>(),
            fresh.iter().map(as_baked).collect::<Vec<_>>(),
            "the world has moved from under the baked docks: write them again with REBAKE_DOCKS=1"
        );
    }

    fn bake(docks: &[Placed]) -> String {
        let mut out = String::new();
        out.push_str("//! Where the world puts its docks, worked out ahead of time: written by\n");
        out.push_str("//! `REBAKE_DOCKS=1 cargo test --release -p rareicon_world -- --ignored\n");
        out.push_str("//! the_baked_docks`, never by hand.\n\n");
        out.push_str("use bevy_math::IVec2;\n\nuse super::Baked;\n\n");
        out.push_str("pub(super) const DOCKS: &[Baked] = &[\n");
        for dock in docks {
            let shape = TOWERS
                .iter()
                .position(|tower| *tower == dock.tower)
                .unwrap_or(0);
            out.push_str(&format!(
                "    Baked {{\n        town: IVec2::new({}, {}),\n        corner: IVec2::new({}, {}),\n        shape: {shape},\n        city: {},\n    }},\n",
                dock.town.x, dock.town.y, dock.corner.x, dock.corner.y, dock.city
            ));
        }
        out.push_str("];\n");
        out
    }
}
