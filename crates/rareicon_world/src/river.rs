//! Where rivers run: down the realm's drainage to an outlet, as wide as what
//! has gathered; past the realm, along one contour of a slow warped field.
//!
//! A river is water like a pond's, so this says only how far a point is from
//! its edge, and which way it runs. See [`crate::drainage`].

use bevy_math::Vec2;

use crate::noise::{field, smoothstep, value_noise, warp};

/// Tiles across the field whose middle contour a river follows: about how far
/// apart two rivers run.
const COURSE_SCALE: f32 = 230.0;
const COURSE_OFFSET: Vec2 = Vec2::new(3693.27, -483.99);

/// A wobble on the course a few screens long, or the river is one smooth arc. In course units,
/// where a tile is about four thousandths: a few tiles of swing.
const MEANDER: f32 = 0.02;
const MEANDER_SCALE: f32 = 37.0;
const MEANDER_OFFSET: Vec2 = Vec2::new(604.1, -1189.3);

/// Half a river's width in tiles, at its narrowest and widest, and the field
/// that picks between them, slow so a stretch keeps its width. Narrow enough
/// that a footbridge's span crosses the widest on the slant, with its footings.
const NARROW: f32 = 1.5;
const WIDE: f32 = 3.5;
const WIDTH_SCALE: f32 = 140.0;
const WIDTH_OFFSET: Vec2 = Vec2::new(-377.6, 812.2);

/// Tiles out from a river's edge that its distance is still worth measuring:
/// past every bank [`crate::terrain`] draws.
pub const REACH: f32 = 16.0;

/// In course-field units, a bound on the widest river and its reach: past it
/// the four samples of the slope are not taken.
const GATE: f32 = 0.11;

/// Tiles either side the slope is read across, and the shallowest it may be
/// reported as. Where the course flattens toward that the river narrows away,
/// sinking into its bed for a stretch: measured off a flat field it pooled
/// three times its width.
const SPAN: f32 = 3.0;
const SLOPE_FLOOR: f32 = 0.0018;
const SLOPE_SURE: f32 = 0.0032;

/// How far into the mountains a river reaches before it is a spring, as a
/// share of [`crate::height::massif`].
const SOURCE_FROM: f32 = 0.15;
const SOURCE_TO: f32 = 0.55;

static COURSES: crate::memo::Points = crate::memo::Points::new();

thread_local! {
    static COURSES_LAST: std::cell::RefCell<crate::memo::LastBlock> = crate::memo::LastBlock::new();
}

fn course(at: Vec2) -> f32 {
    match crate::memo::whole(at) {
        Some(point) => crate::memo::at_point(&COURSES, &COURSES_LAST, point, || {
            course_from(at, COURSE_OFFSET)
        }),
        None => course_from(at, COURSE_OFFSET),
    }
}

fn course_from(at: Vec2, offset: Vec2) -> f32 {
    let p = at / COURSE_SCALE + offset;
    let wobble = (field(at / MEANDER_SCALE + MEANDER_OFFSET) - 0.5) * MEANDER;
    value_noise(p + warp(p)) + wobble
}

/// Half the river's width here, in tiles; nought where it has not risen yet.
fn half_width(at: Vec2) -> f32 {
    let wide = field(at / WIDTH_SCALE + WIDTH_OFFSET);
    let flowing = 1.0 - smoothstep(SOURCE_FROM, SOURCE_TO, crate::height::massif(at));
    (NARROW + (WIDE - NARROW) * smoothstep(0.3, 0.7, wide)) * flowing
}

/// Whether `at` is at least `tiles` from any river's edge, out to a few
/// dozen tiles: the room a place asks before it is built beside one.
pub fn clear_of(at: Vec2, tiles: f32) -> bool {
    match crate::drainage::inside(at) >= 0.5 {
        true => {
            let drainage = crate::drainage::realm();
            match tiles <= REACH {
                true => drainage.edge(at) <= -tiles,
                false => drainage.river_distance(at) - crate::drainage::WIDE >= tiles,
            }
        }
        false => contour_clear_of(at, tiles),
    }
}

fn contour_clear_of(at: Vec2, tiles: f32) -> bool {
    let off = course(at) - 0.5;
    if off.abs() > GATE {
        return true;
    }
    off.abs() / slope(at).max(SLOPE_FLOOR) - half_width(at) >= tiles
}

fn slope(at: Vec2) -> f32 {
    Vec2::new(
        course(at + Vec2::X * SPAN) - course(at - Vec2::X * SPAN),
        course(at + Vec2::Y * SPAN) - course(at - Vec2::Y * SPAN),
    )
    .length()
        / (2.0 * SPAN)
}

/// Tiles across the band at the realm's edge over which its rivers narrow
/// away and the contour's come up, each counted as far again from its edge.
const HANDOVER: f32 = 2.0 * REACH;

/// Signed tiles from the nearest river's edge: positive in the water, falling
/// to `-REACH` and held there everywhere further out. Never inside a
/// hand-placed settlement, which draws its own water: see
/// [`crate::drainage::river_edge`].
pub fn edge(at: Vec2) -> f32 {
    edge_with(at, crate::drainage::river_edge)
}

/// [`edge`] with every river cut off square at a hand-placed settlement's
/// hold, as the levels round it were laid out by: see
/// [`crate::drainage::river_edge_as_laid`].
pub(crate) fn edge_as_laid(at: Vec2) -> f32 {
    edge_with(at, crate::drainage::river_edge_as_laid)
}

fn edge_with(at: Vec2, drained: fn(Vec2) -> f32) -> f32 {
    let inside = crate::drainage::inside(at);
    let drained = || drained(at);
    if inside >= 1.0 {
        drained()
    } else if inside <= 0.0 {
        contour_edge(at)
    } else {
        (drained() - (1.0 - inside) * HANDOVER)
            .max(contour_edge(at) - inside * HANDOVER)
            .max(-REACH)
    }
}

fn contour_edge(at: Vec2) -> f32 {
    let off = course(at) - 0.5;
    if off.abs() > GATE {
        return -REACH;
    }
    let slope = slope(at);
    let tiles = off.abs() / slope.max(SLOPE_FLOOR);
    let sure = smoothstep(SLOPE_FLOOR, SLOPE_SURE, slope);
    (half_width(at) * sure - tiles).max(-REACH)
}

/// Which way a river runs at `at`, a unit downstream; `None` off it. Past
/// the realm, along the contour, where which end is downstream is the
/// field's choice and the same on every machine.
pub fn flow(at: Vec2) -> Option<Vec2> {
    if !is_river(at) {
        return None;
    }
    if crate::drainage::inside(at) >= 0.5 {
        return crate::drainage::realm().flow_at(at);
    }
    let across = Vec2::new(
        course(at + Vec2::X * SPAN) - course(at - Vec2::X * SPAN),
        course(at + Vec2::Y * SPAN) - course(at - Vec2::Y * SPAN),
    );
    across.try_normalize().map(|a| a.perp())
}

/// Whether a river runs over `at`.
pub fn is_river(at: Vec2) -> bool {
    edge(at) > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drainage::{CELL, Crossing, realm};
    use bevy_math::IVec2;

    /// Whether a tile is within a couple of cells of where rivers meet:
    /// there two courses curve into one and the ground between them is
    /// water, as a river's fork is.
    fn by_a_confluence(tile: IVec2) -> bool {
        let drainage = realm();
        let Some(cell) = drainage.cell_at(tile) else {
            return false;
        };
        (-2..=2).any(|y| {
            (-2..=2)
                .any(|x| drainage.crossing(cell + IVec2::new(x, y)) == Some(Crossing::Confluence))
        })
    }

    /// Tiles from the sea a river's mouth may have opened over.
    const MOUTH_REACH: f32 = 60.0;

    #[test]
    fn rivers_run_rather_than_pool() {
        let mut wet = 0usize;
        let mut total = 0usize;
        let (mut widest, mut at) = (0i32, IVec2::ZERO);
        let ways = [IVec2::X, IVec2::Y, IVec2::ONE, IVec2::new(1, -1)];
        for y in (-1200..1200).step_by(13) {
            for x in (-1200..1200).step_by(3) {
                total += 1;
                let tile = IVec2::new(x, y);
                if !is_river(tile.as_vec2()) {
                    continue;
                }
                wet += 1;
                // A mouth opens into the sea, as wide as it likes.
                if by_a_confluence(tile) || crate::coast::sea_edge(tile.as_vec2()) > -MOUTH_REACH {
                    continue;
                }
                // Across, square on or near enough: the narrowest of four ways through it.
                let across = ways
                    .iter()
                    .map(|way| {
                        let run = |sign: i32| {
                            (1..64)
                                .take_while(|k| is_river((tile + *way * sign * *k).as_vec2()))
                                .count() as i32
                        };
                        1 + run(1) + run(-1)
                    })
                    .min()
                    .unwrap_or(0);
                if across > widest {
                    widest = across;
                    at = tile;
                }
            }
        }
        let share = wet as f32 / total as f32;
        assert!(
            (0.005..0.06).contains(&share),
            "rivers are {share:.4} of the world"
        );
        assert!(
            widest <= 2 * WIDE as i32 + 4,
            "a river {widest} tiles across at {at}"
        );
    }

    /// The way a river is said to run is the way its water falls: the
    /// ground a little way along it is no higher than a little way back,
    /// all but where a course bends round on itself within the reach.
    #[test]
    fn a_river_runs_downhill() {
        let drainage = realm();
        let (mut checked, mut uphill) = (0, Vec::new());
        for y in (-1200..1200).step_by(17) {
            for x in (-1200..1200).step_by(5) {
                let at = IVec2::new(x, y).as_vec2() + Vec2::splat(0.5);
                let Some(way) = flow(at) else { continue };
                let reach = way * 2.0 * CELL as f32;
                let surface = |p: Vec2| drainage.surface(drainage.cell_at(p.as_ivec2()).unwrap());
                if surface(at + reach) > surface(at - reach) + 0.05 {
                    uphill.push(at);
                }
                checked += 1;
            }
        }
        assert!(checked > 200, "only {checked} river tiles to walk");
        assert!(
            uphill.len() * 50 < checked,
            "{} of {checked} river tiles run uphill: {:?}",
            uphill.len(),
            &uphill[..uphill.len().min(8)]
        );
    }

    /// What [`edge`] costs a tile, the drainage's against the contour's it
    /// took over from, over a stretch with rivers in it; in release, by hand.
    #[test]
    #[ignore = "a measure, not a test"]
    fn what_an_edge_costs() {
        let tiles: Vec<Vec2> = (0..512)
            .flat_map(|y| (0..512).map(move |x| Vec2::new(x as f32 - 256.0, y as f32 - 256.0)))
            .collect();
        realm();
        for (name, edge) in [
            (
                "drainage",
                &(|at: Vec2| realm().edge(at)) as &dyn Fn(Vec2) -> f32,
            ),
            ("contour", &|at: Vec2| contour_edge(at)),
        ] {
            let started = std::time::Instant::now();
            let wet = tiles.iter().filter(|at| edge(**at) > 0.0).count();
            println!(
                "{name}: {:?} a tile ({wet} wet)",
                started.elapsed() / tiles.len() as u32
            );
        }
    }

    /// No river is drawn through a hand-placed settlement, which draws its
    /// own water; Rareford's channel brings the country's river right up to
    /// the town's own where it reaches the edge, and on past the far side.
    #[test]
    fn a_held_settlement_keeps_the_river_out() {
        for row in crate::settlement::settlements() {
            for y in (row.origin.y..row.origin.y + row.extent.y).step_by(2) {
                for x in (row.origin.x..row.origin.x + row.extent.x).step_by(2) {
                    let at = IVec2::new(x, y).as_vec2() + Vec2::splat(0.5);
                    assert!(
                        !crate::drainage::kept_dry(at) || !is_river(at),
                        "a river through {} at {at}",
                        row.slug
                    );
                }
            }
        }
        let rareford = crate::settlement::settlements()
            .iter()
            .find(|row| row.slug == "rareford")
            .expect("rareford");
        let river = rareford
            .grounds
            .iter()
            .find(|ground| ground.name.as_deref() == Some("the river"))
            .expect("its river");
        let line = river.low.y as f32 + river.size.y as f32 / 2.0;
        let past = crate::drainage::HOLD + crate::drainage::TAPER + 4.0;
        // Just past the taper, where the channel begins: the river it is
        // drawn from may meet it there from any side.
        let west = Vec2::new(
            river.low.x as f32 - crate::drainage::HOLD - crate::drainage::TAPER - 1.0,
            line,
        );
        // Out to the trunk it gives to, which it may turn toward as it goes.
        let beyond = Vec2::new((rareford.origin.x + rareford.extent.x) as f32 + past, line);
        let east = (-8..=8)
            .flat_map(|y| (-8..=8).map(move |x| beyond + Vec2::new(x as f32, y as f32)))
            .filter(|at| is_river(*at))
            .min_by(|a, b| a.distance(beyond).total_cmp(&b.distance(beyond)))
            .unwrap_or(beyond);
        assert!(is_river(west), "no river comes to Rareford's at {west}");
        for x in (river.low.x - 2 * crate::drainage::HOLD as i32)..river.low.x {
            let at = Vec2::new(x as f32 + 0.5, line);
            assert!(
                is_river(at),
                "the river into Rareford's stops short at {at}"
            );
        }
        assert!(is_river(east), "no river leaves Rareford's at {east}");
        let (into, out) = (flow(west).unwrap(), flow(east).unwrap());
        assert!(
            into.x > 0.5 && out.x > 0.5,
            "it runs {into} in and {out} out"
        );
    }
}
