//! War Sim's battle ground: the `docs/mapdb` row typed `field`. Its rectangle
//! of the world is the row's for water and trees, so what an army wades and
//! hides in is written down rather than whatever the noise lays there; its
//! height and grass stay the world's.
//!
//! Read the same on both ends, through [`crate::wade::sounded`],
//! [`crate::props::tree_at`] and the ground's earth, so wading, cover and the
//! trees and banks drawn all agree without anything sent.

use bevy_math::{IVec2, Vec2};
use kbve_proto::kbve::map::v1::{FieldPatch, SettlementTerrace, WorldObjectType};
use once_cell::race::OnceBox;

use crate::chunk::TILE_SIZE;
use crate::plateau::{CELL, CUT_LONG, STAIR_CLEAR, STAIR_WIDE, WIDEST};

/// The ground a battle is fought on, in world tiles.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// The row it was read from.
    pub slug: String,
    /// The corner with the lowest x and y.
    pub corner: IVec2,
    /// Its width and depth.
    pub size: IVec2,
    /// Each side's line, by side.
    lines: [IVec2; 2],
    fords: Vec<Patch>,
    woods: Vec<Patch>,
    terraces: Vec<SettlementTerrace>,
}

const _: () = assert!(CELL == kbve_registry::mapdb::FIELD_CELL);

/// A rectangle of the world, its low corner and one past its high one.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Patch {
    low: IVec2,
    high: IVec2,
}

impl Patch {
    fn on(corner: IVec2, patch: &FieldPatch) -> Self {
        let low = corner + IVec2::new(patch.x, patch.y);
        Patch {
            low,
            high: low + IVec2::new(patch.w, patch.d),
        }
    }

    fn holds(&self, tile: IVec2) -> bool {
        tile.cmpge(self.low).all() && tile.cmplt(self.high).all()
    }
}

impl Field {
    /// Whether `tile` is on the field.
    pub fn holds(&self, tile: IVec2) -> bool {
        tile.cmpge(self.corner).all() && tile.cmplt(self.corner + self.size).all()
    }

    /// The middle of the field, in world pixels: the middle of the tile at
    /// its middle, as its lines are, so two lines the same tiles either side
    /// of it stand the same distance off.
    pub fn middle(&self) -> Vec2 {
        world((self.corner + self.size / 2).as_vec2() + Vec2::splat(0.5))
    }

    /// Where `side`'s line forms up, in world pixels: the middle of its tile.
    pub fn line(&self, side: u8) -> Vec2 {
        world(self.lines[usize::from(side.min(1))].as_vec2() + Vec2::splat(0.5))
    }

    /// Whether `tile` is in one of the field's fords.
    pub fn ford(&self, tile: IVec2) -> bool {
        self.fords.iter().any(|ford| ford.holds(tile))
    }

    /// Whether `tile` is in one of the field's woods.
    pub fn wood(&self, tile: IVec2) -> bool {
        self.woods.iter().any(|wood| wood.holds(tile))
    }

    /// Every tile of the field's fords.
    pub fn ford_tiles(&self) -> impl Iterator<Item = IVec2> + '_ {
        self.fords.iter().flat_map(tiles)
    }

    /// Every tile of the field's woods.
    pub fn wood_tiles(&self) -> impl Iterator<Item = IVec2> + '_ {
        self.woods.iter().flat_map(tiles)
    }

    /// The ground the row holds at a level, in tiles from the corner, in
    /// the order a later one stands on those before it.
    pub fn terraces(&self) -> &[SettlementTerrace] {
        &self.terraces
    }
}

fn tiles(patch: &Patch) -> impl Iterator<Item = IVec2> + '_ {
    (patch.low.y..patch.high.y)
        .flat_map(move |y| (patch.low.x..patch.high.x).map(move |x| IVec2::new(x, y)))
}

fn world(tiles: Vec2) -> Vec2 {
    tiles * TILE_SIZE as f32
}

/// The field, read once from the baked map registry: the first row typed
/// `field`. `None` where the registry holds none, and the world is as the
/// noise lays it everywhere.
pub fn field() -> Option<&'static Field> {
    static FIELD: OnceBox<Option<Field>> = OnceBox::new();
    FIELD
        .get_or_init(|| {
            let registry = crate::settlement::registry();
            Box::new(
                registry
                    .object_defs
                    .iter()
                    .filter(|def| def.r#type == WorldObjectType::Field as i32)
                    .find_map(|def| {
                        let layout = def.field_layout.as_ref()?;
                        let corner = IVec2::new(layout.x, layout.y);
                        let mut lines = [corner; 2];
                        for line in &layout.lines {
                            if let Some(at) = lines.get_mut(line.side as usize) {
                                *at = corner + IVec2::new(line.x, line.y);
                            }
                        }
                        Some(Field {
                            slug: def.r#ref.clone(),
                            corner,
                            size: IVec2::new(layout.width, layout.depth),
                            lines,
                            fords: layout.fords.iter().map(|f| Patch::on(corner, f)).collect(),
                            woods: layout.woods.iter().map(|w| Patch::on(corner, w)).collect(),
                            terraces: layout.terraces.clone(),
                        })
                    }),
            )
        })
        .as_ref()
}

/// Whether `tile` is in a field's ford: shallow water over the ground at its
/// own level, waded as [`crate::wade::sounded`] says. Not
/// [`crate::terrain::is_water`], which is below every level and would pull
/// the ground round the ford down to it.
pub fn ford(tile: IVec2) -> bool {
    field().is_some_and(|field| field.holds(tile) && field.ford(tile))
}

/// How deep a ford is, in [`crate::wade::DEEPEST`]ths: shallow enough to
/// wade anywhere in it, deep enough to slow whoever does.
pub const FORD_DEPTH: u8 = crate::wade::DEEPEST / 2;

/// How the earth runs out from a ford, on the scale a pond's bank is drawn
/// on: wet sand at the water and a tile out, earth to [`BANK`], grass past it.
/// Nought away from every ford, where the world's own ground answers.
pub fn bank(tile: IVec2) -> f32 {
    let Some(field) = field() else {
        return 0.0;
    };
    let reach = IVec2::splat(BANK);
    if !(tile.cmpge(field.corner - reach).all()
        && tile.cmplt(field.corner + field.size + reach).all())
    {
        return 0.0;
    }
    let off = field
        .fords
        .iter()
        .map(|ford| {
            let past = (ford.low - tile)
                .max(tile - (ford.high - IVec2::ONE))
                .max(IVec2::ZERO);
            past.max_element()
        })
        .min();
    match off {
        Some(0 | 1) => 1.0,
        Some(off) if off <= BANK => 1.0 - (off - 1) as f32 * 0.1,
        Some(off) if off == BANK + 1 => 0.5,
        _ => 0.0,
    }
}

/// Tiles of earth a ford's bank runs out to.
pub const BANK: i32 = 3;

/// Whether a tree whose roots stand on `tile` grows, as the field paints it:
/// `None` off the field, where the world's own roll answers.
pub fn grows(tile: IVec2) -> Option<bool> {
    let field = field()?;
    field.holds(tile).then(|| field.wood(tile))
}

/// Why a field's terraces cannot be laid as written, naming the terrace by
/// its place in the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unlaid {
    /// An edge off a [`CELL`] line in world tiles.
    OffGrid(usize),
    /// Narrower than a plateau may stand.
    Narrow(usize),
    /// More than one level from the ground it meets.
    Steep(usize),
    /// An edge with too short a straight run for a flight.
    NoFlight(usize),
}

/// Whether `terraces`, in tiles from `corner` on a field standing at level
/// `ground`, can be laid as the plateaus lay ground. A later terrace stands
/// on those before it.
pub fn terraces_laid(
    corner: IVec2,
    ground: i32,
    terraces: &[SettlementTerrace],
) -> Result<(), Unlaid> {
    let cell = IVec2::splat(CELL);
    let mut cells = Vec::with_capacity(terraces.len());
    for (i, terrace) in terraces.iter().enumerate() {
        let size = IVec2::new(terrace.w, terrace.d);
        let low = corner + IVec2::new(terrace.x, terrace.y);
        let high = low + size;
        if low.rem_euclid(cell) != IVec2::ZERO || high.rem_euclid(cell) != IVec2::ZERO {
            return Err(Unlaid::OffGrid(i));
        }
        if size.min_element() < WIDEST * CELL {
            return Err(Unlaid::Narrow(i));
        }
        cells.push((low / cell, high / cell, terrace.level));
    }
    let Some(low) = cells.iter().map(|c| c.0).reduce(IVec2::min) else {
        return Ok(());
    };
    let high = cells.iter().map(|c| c.1).fold(low, IVec2::max) + IVec2::ONE;
    let low = low - IVec2::ONE;
    let at = |cell: IVec2| {
        cells
            .iter()
            .enumerate()
            .rev()
            .find(|(_, (low, high, _))| cell.cmpge(*low).all() && cell.cmplt(*high).all())
            .map_or((None, ground), |(i, (_, _, level))| (Some(i), *level))
    };
    // Each corner of an edge may be cut back by `CUT_LONG`.
    let flight = STAIR_WIDE + 2 * STAIR_CLEAR + 2 * CUT_LONG;
    let mut short = None;
    for across in [IVec2::X, IVec2::Y] {
        let up = IVec2::ONE - across;
        for v in low.dot(up) + 1..high.dot(up) {
            let line: Vec<_> = (low.dot(across)..high.dot(across))
                .map(|u| {
                    let cell = across * u + up * v;
                    (at(cell - up), at(cell))
                })
                .collect();
            for run in line.chunk_by(|a, b| (a.0.1, a.1.1) == (b.0.1, b.1.1)) {
                let ((below, under), (above, over)) = run[0];
                let owner = match over > under {
                    true => above.or(below),
                    false => below.or(above),
                };
                let owner = owner.unwrap_or_default();
                match (over - under).abs() {
                    0 => {}
                    1 if run.len() as i32 * CELL < flight => {
                        short.get_or_insert(Unlaid::NoFlight(owner));
                    }
                    1 => {}
                    _ => return Err(Unlaid::Steep(owner)),
                }
            }
        }
    }
    short.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn the_field() -> &'static Field {
        field().expect("docs/mapdb holds a field")
    }

    #[test]
    fn the_field_reads_from_its_row_with_a_line_each_side_of_its_middle() {
        let field = the_field();
        assert_eq!(field.slug, "war-field");
        let middle = field.middle();
        assert!(field.line(0).x < middle.x && middle.x < field.line(1).x);
        for side in 0..2 {
            assert!(field.holds(crate::chunk::world_to_tile(field.line(side))));
        }
        assert!(field.ford_tiles().next().is_some(), "no ford");
        assert!(field.wood_tiles().next().is_some(), "no wood");
    }

    /// Its row is laid on dry, open ground, so the ford is the only water a
    /// body meets on it, and the ford leaves every tile walkable at its level.
    #[test]
    fn the_ford_is_the_only_water_on_the_field_and_lowers_nothing() {
        let field = the_field();
        let (low, high) = (field.corner, field.corner + field.size);
        for y in low.y..high.y {
            for x in low.x..high.x {
                let tile = IVec2::new(x, y);
                assert!(
                    !crate::terrain::is_water(tile),
                    "a pond on the field at {tile}"
                );
                assert!(crate::height::walkable(tile), "{tile} is not open ground");
                let wet = crate::wade::depth(tile) > 0.0;
                assert_eq!(
                    wet,
                    field.ford(tile),
                    "{tile} is wet off the ford or dry in it"
                );
            }
        }
        assert!(!ford(field.corner - IVec2::splat(200)));
    }

    #[test]
    fn a_ford_is_waded_slower_than_dry_ground_and_never_deep() {
        let field = the_field();
        let mut deepest = 0.0f32;
        for tile in field.ford_tiles() {
            let depth = crate::wade::depth(tile);
            assert!(depth < 1.0, "the ford is out of its depth at {tile}");
            deepest = deepest.max(depth);
        }
        assert!(deepest > 0.0, "nobody gets their feet wet");
        let middle = field
            .ford_tiles()
            .find(|tile| crate::wade::depth(*tile) == deepest);
        let at = crate::wade::tests::centre(middle.unwrap());
        let pace =
            crate::wade::pace_share(at, crate::structures::Storey::GROUND, Default::default());
        assert!(pace < 1.0, "the ford does not slow a wader");
    }

    #[test]
    fn the_woods_hide_a_body_and_the_open_field_does_not() {
        use crate::chunk::{ChunkCoord, world_to_tile};
        // Laid as a server lays the chunks round its players, since cover is
        // read off the laid chunk.
        let field = the_field();
        let mut chunks: Vec<ChunkCoord> = field
            .wood_tiles()
            .chain((0..2).map(|side| world_to_tile(field.line(side))))
            .map(ChunkCoord::from_tile)
            .collect();
        chunks.sort_by_key(|chunk| (chunk.0.x, chunk.0.y));
        chunks.dedup();
        let mut left: Vec<_> = chunks
            .into_iter()
            .map(|at| std::sync::Arc::new(crate::height::Patch::of(at)))
            .collect();
        while !left.is_empty() {
            left = crate::laid::lay(left);
        }
        let hidden = field
            .wood_tiles()
            .filter(|tile| crate::rule::cover_share(world(tile.as_vec2() + Vec2::splat(0.5))) < 1.0)
            .count();
        assert!(hidden > 0, "nowhere in the woods hides anybody");
        for side in 0..2 {
            assert_eq!(
                crate::rule::cover_share(field.line(side)),
                1.0,
                "side {side}'s line forms up in a wood"
            );
        }
    }

    #[test]
    fn trees_grow_in_the_woods_and_nowhere_else_on_the_field() {
        use crate::props::{GROVE, roots_at, tree_at};
        let field = the_field();
        let (low, high) = (
            field.corner.div_euclid(IVec2::splat(GROVE)) - IVec2::ONE,
            (field.corner + field.size).div_euclid(IVec2::splat(GROVE)) + IVec2::ONE,
        );
        let mut grown = 0;
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                let cell = IVec2::new(x, y);
                let roots = crate::chunk::world_to_tile(roots_at(cell));
                if !field.holds(roots) {
                    continue;
                }
                let tree = tree_at(cell).is_some();
                assert!(
                    !tree || field.wood(roots),
                    "a tree on open field at {roots}"
                );
                grown += usize::from(tree);
            }
        }
        assert!(grown > 0, "no tree grows in the woods");
    }

    #[test]
    fn the_rows_terraces_lay_a_level_above_the_field() {
        let field = the_field();
        let ground = crate::height::height(field.corner);
        assert_eq!(
            terraces_laid(field.corner, ground, field.terraces()),
            Ok(())
        );
        assert!(
            field.terraces().iter().any(|t| t.level == ground + 1),
            "no terrace stands a level above the field"
        );
    }

    fn terrace(x: i32, y: i32, w: i32, d: i32, level: i32) -> SettlementTerrace {
        SettlementTerrace { x, y, w, d, level }
    }

    const ON_GRID: IVec2 = IVec2::new(-200, -144);

    #[test]
    fn a_strip_between_the_lines_lays() {
        let strip = [terrace(0, 8, 56, 24, 2)];
        assert_eq!(terraces_laid(ON_GRID, 1, &strip), Ok(()));
        assert_eq!(terraces_laid(ON_GRID, 1, &[]), Ok(()));
    }

    #[test]
    fn a_terrace_off_the_cell_lines_is_refused() {
        let strip = [terrace(0, 8, 56, 24, 2)];
        let today = IVec2::new(-198, -140);
        assert_eq!(terraces_laid(today, 1, &strip), Err(Unlaid::OffGrid(0)));
        let short = [terrace(0, 8, 52, 24, 2)];
        assert_eq!(terraces_laid(ON_GRID, 1, &short), Err(Unlaid::OffGrid(0)));
    }

    #[test]
    fn a_terrace_narrower_than_a_plateau_stands_is_refused() {
        let thin = [terrace(0, 8, 56, 16, 2)];
        assert_eq!(terraces_laid(ON_GRID, 1, &thin), Err(Unlaid::Narrow(0)));
    }

    #[test]
    fn a_terrace_two_levels_from_what_it_meets_is_refused() {
        let high = [terrace(0, 8, 56, 24, 3)];
        assert_eq!(terraces_laid(ON_GRID, 1, &high), Err(Unlaid::Steep(0)));
        let stacked = [terrace(0, 0, 56, 40, 2), terrace(16, 8, 24, 24, 3)];
        assert_eq!(terraces_laid(ON_GRID, 1, &stacked), Ok(()));
        let at_the_lip = [terrace(0, 0, 56, 40, 2), terrace(0, 8, 24, 24, 3)];
        assert_eq!(
            terraces_laid(ON_GRID, 1, &at_the_lip),
            Err(Unlaid::Steep(1))
        );
    }

    #[test]
    fn an_edge_too_short_for_a_flight_is_refused() {
        let stepped = [terrace(0, 0, 24, 24, 2), terrace(24, 8, 24, 24, 2)];
        assert!(matches!(
            terraces_laid(ON_GRID, 1, &stepped),
            Err(Unlaid::NoFlight(_))
        ));
    }
}

#[cfg(test)]
mod probe {
    use super::*;
    #[test]
    fn probe_walkable() {
        let f = field().unwrap();
        let mut bad = Vec::new();
        for y in f.corner.y..f.corner.y + f.size.y {
            for x in f.corner.x..f.corner.x + f.size.x {
                let t = IVec2::new(x, y);
                if !crate::height::walkable(t) {
                    bad.push((
                        t,
                        crate::height::height(t),
                        crate::height::is_rim(t),
                        crate::height::walkable_whole(t),
                        crate::props::tree_at(crate::props::grove_at(t.as_vec2() * 16.0)).is_some(),
                    ));
                }
            }
        }
        println!(
            "PROBE {} unwalkable; first {:?}",
            bad.len(),
            &bad[..bad.len().min(12)]
        );
    }
}
