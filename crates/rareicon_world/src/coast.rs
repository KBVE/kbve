//! Where the land ends: the realm's coast down the way it falls, the isles
//! out past it, and the sea beyond, which goes on past the realm as the
//! country does.
//!
//! [`reach`] is the coast as a function of the coordinate, so it holds past
//! the realm where nothing is drained. Inside, the drainage sinks its ground
//! by it and the sea is what lies below sea level from there; the coast is
//! the ground's, wandering as the country rolls, and [`sea_edge`] reads it.

use bevy_math::{IVec2, Vec2};
use once_cell::race::OnceBox;

use crate::noise::field;

/// Tiles out from the spawn, the way the realm falls, its coast stands at on
/// average: two-thirds of the way to the realm's edge, so the sea is a third
/// of it and runs on past it.
const OUT: f32 = 780.0;
/// Tiles the coast swings in and out by, in standard deviations of the
/// field, and over how far: the long swing is bays and capes a few minutes'
/// walk across, the short one coves along them.
const BAY: f32 = 210.0;
const BAY_SCALE: f32 = 720.0;
const COVE: f32 = 60.0;
const COVE_SCALE: f32 = 150.0;
/// Measured spread of [`field`], as the drainage's country reads it.
const SPREAD: f32 = 0.12;
/// Tiles off a hand-placed settlement's footprint the coast keeps, so the sea
/// never comes within a long walk of its gates; and how far that wanders, in
/// standard deviations of a field over how many tiles, so the shore it holds
/// off is a coast and not a ring drawn round a town.
const KEEP: f32 = 480.0;
/// Tiles off a gate the coast keeps, before the same wander: a gate is
/// arrived at, and the Meadow's stood in the sea once the coast came.
const GATE_KEEP: f32 = 320.0;
const KEEP_WANDER: f32 = 80.0;
const KEEP_SCALE: f32 = 300.0;
/// Isles: the field they are cut from, in tiles; where on it, in standard
/// deviations, a shore stands; tiles a standard deviation is worth across
/// one; and tiles offshore they start, so they lie across water.
const ISLE_SCALE: f32 = 300.0;
const ISLE_SPLIT: f32 = 1.15;
const ISLE_TILES: f32 = 90.0;
const ISLE_FROM: f32 = 240.0;

/// Tiles from the shore past which water is too deep to wade, and the ground
/// under it no longer walked: the sea's shallows are this wide.
pub const WADE: f32 = 6.0;

struct Shape {
    fall: Vec2,
    bay: Vec2,
    cove: Vec2,
    isle: Vec2,
    wander: Vec2,
    /// The footprints of the hand-placed settlements the sea keeps away from.
    rows: Vec<(Vec2, Vec2)>,
    ports: Vec<Port>,
}

fn shape() -> &'static Shape {
    static SHAPE: OnceBox<Shape> = OnceBox::new();
    SHAPE.get_or_init(|| {
        Box::new(Shape::of(
            crate::realm::current().seed,
            crate::settlement::settlements(),
            Vec::new(),
        ))
    })
}

impl Shape {
    /// `seed`'s coast with `rows` laid by hand, and `more` ports beside theirs.
    fn of(seed: u32, rows: &[crate::settlement::SettlementRow], more: Vec<Port>) -> Shape {
        let mut shape = Shape {
            fall: crate::drainage::fall(),
            bay: crate::drainage::offset(seed, 0x60),
            cove: crate::drainage::offset(seed, 0x61),
            isle: crate::drainage::offset(seed, 0x62),
            wander: crate::drainage::offset(seed, 0x63),
            rows: Vec::new(),
            ports: more,
        };
        for row in rows {
            match Port::of_row(row, |at| shape.isled(shape.shore(at), at)) {
                Some(port) => shape.ports.push(port),
                None => shape
                    .rows
                    .push((row.origin.as_vec2(), (row.origin + row.extent).as_vec2())),
            }
        }
        shape
    }

    /// [`reach`] of the mainland's coast alone, before any settlement keeps
    /// it off.
    fn shore(&self, at: Vec2) -> f32 {
        at.dot(self.fall) - OUT
            + deviation(at, BAY_SCALE, self.bay) * BAY
            + deviation(at, COVE_SCALE, self.cove) * COVE
    }

    /// `mainland`, the reach of the mainland's coast at `at`, with the isles
    /// across the water from it.
    fn isled(&self, mainland: f32, at: Vec2) -> f32 {
        if mainland < ISLE_FROM * 0.5 {
            return mainland;
        }
        let isle = (ISLE_SPLIT - deviation(at, ISLE_SCALE, self.isle)) * ISLE_TILES
            + (ISLE_FROM - mainland).max(0.0);
        mainland.min(isle)
    }
}

fn deviation(at: Vec2, scale: f32, offset: Vec2) -> f32 {
    ((field(at / scale + offset) - 0.5) / SPREAD).clamp(-MOST, MOST)
}

/// Standard deviations a field is held within.
const MOST: f32 = 2.5;

/// Roughly how many tiles `at` is out to sea from the coast the realm is
/// shaped by: positive offshore, negative inland. A field's tiles, true near
/// the coast and only a guide far from it.
pub fn reach(at: Vec2) -> f32 {
    shape().reach(at)
}

/// Whether [`reach`] is under `limit`, nought or less, for certain: told from distances alone, so
/// `false` is no answer.
pub(crate) fn surely_under(at: Vec2, limit: f32) -> bool {
    debug_assert!(limit <= 0.0);
    shape().at_most(at) + 1.0 < limit
}

impl Shape {
    /// What [`Shape::reach`] never passes at `at` while that is inland, with every field at its most.
    fn at_most(&self, at: Vec2) -> f32 {
        let out = at.dot(self.fall) - OUT + MOST * (BAY + COVE);
        if self.ports.iter().any(|port| port.fronting(at) > 0.0) {
            return out;
        }
        let wander = MOST * (KEEP_WANDER + COVE);
        let rows = self
            .rows
            .iter()
            .map(|(low, high)| outside(*low, *high, at) - KEEP);
        let gates = crate::gates::POSTS
            .iter()
            .map(|post| post.stands.distance(at) - GATE_KEEP);
        rows.chain(gates)
            .fold(out, |most, off| most.min(off + wander))
    }

    fn reach(&self, at: Vec2) -> f32 {
        let shape = self;
        let out = shape.shore(at);
        // A port's sea is its own before its quays, whatever town keeps the
        // coast off near by.
        let open = shape
            .ports
            .iter()
            .map(|port| port.fronting(at))
            .fold(0.0, f32::max);
        let kept = match open < 1.0 {
            true => {
                // The coves the open coast has, so the shore held off is as
                // broken as the one it stands for.
                let wander = deviation(at, KEEP_SCALE, shape.wander) * KEEP_WANDER
                    + deviation(at, COVE_SCALE, shape.cove) * COVE;
                let gates = crate::gates::POSTS
                    .iter()
                    .map(|post| post.stands.distance(at) - GATE_KEEP + wander);
                shape
                    .rows
                    .iter()
                    .map(|(low, high)| outside(*low, *high, at) - KEEP + wander)
                    .chain(gates)
                    .fold(f32::INFINITY, f32::min)
                    + open * (KEEP + FAR)
            }
            false => f32::INFINITY,
        };
        let kept = shape
            .ports
            .iter()
            .map(|port| port.kept(at))
            .fold(kept, f32::min);
        shape.isled(out.min(kept), at)
    }
}

/// Tiles `at` is outside the footprint from `low` to `high`, nought within.
fn outside(low: Vec2, high: Vec2, at: Vec2) -> f32 {
    (low - at).max(at - high).max(Vec2::ZERO).length()
}

/// Signed tiles from the sea's shore: positive on the sea, negative inland,
/// held within [`FAR`] either way. The drainage's sea inside the realm, the
/// shape's past it.
pub fn sea_edge(at: Vec2) -> f32 {
    at_a_port(at, sea_edge_drained(at))
}

fn sea_edge_drained(at: Vec2) -> f32 {
    let inside = crate::drainage::inside(at);
    if inside >= 1.0 {
        return crate::drainage::realm().sea_at(at);
    }
    let shaped = match surely_under(at, -FAR) {
        true => -FAR,
        false => reach(at).clamp(-FAR, FAR),
    };
    if inside <= 0.0 {
        return shaped;
    }
    let drained = crate::drainage::realm().sea_at(at);
    (drained - (1.0 - inside) * 2.0 * crate::river::REACH)
        .max(shaped - inside * 2.0 * crate::river::REACH)
        .clamp(-FAR, FAR)
}

/// Tiles from the shore [`sea_edge`] measures out to.
pub const FAR: f32 = crate::drainage::SEA_FAR;

/// `edge`, signed tiles from the water's edge, as the ports leave it: their
/// water open to the sea right up to the quay, and their ground behind it dry
/// but for that water.
pub(crate) fn at_a_port(at: Vec2, edge: f32) -> f32 {
    shape()
        .ports
        .iter()
        .fold(edge, |edge, port| port.leaves(at, edge))
}

/// The hand-placed settlements that meet the sea: see [`Port`].
pub fn ports() -> &'static [Port] {
    &shape().ports
}

/// How `seed`'s coast would stand, worked out apart from the realm's: which
/// rows meet its sea, and how far out to sea each of `spots` is. Builds
/// nothing the world keeps.
pub(crate) fn shaped(seed: u32, spots: &[Vec2]) -> (Vec<IVec2>, Vec<f32>) {
    let shape = Shape::of(seed, crate::settlement::settlements(), Vec::new());
    let ports = shape.ports.iter().map(|port| port.low.as_ivec2()).collect();
    let reaches = spots.iter().map(|at| shape.reach(*at)).collect();
    (ports, reaches)
}

/// Tiles out from a settlement's edge the mainland's coast must reach within,
/// for water laid to that edge to open on the sea.
const PORT_NEAR: f32 = 250.0;
/// Tiles out from a quay a port's water is held open and deep, and past each
/// end of it: a berth's 22 tiles and its keel's room.
pub const BASIN: f32 = 40.0;
const BASIN_SIDE: f32 = 12.0;
/// Tiles past each end of a quay, and back from it, over which a port's own
/// sea gives way to the coast another town keeps off.
const FRONT_SIDE: f32 = 80.0;
/// Tiles of land the sea keeps off a port's landward sides.
const PORT_KEEP: f32 = 40.0;

/// A hand-placed settlement that meets the sea: one whose water reaches an
/// edge of it facing the coast. Each such edge is a quay, and all the water
/// laid to it -- a basin, or fingers between piers -- is the sea's, which
/// comes right up to the quay and stands deep a berth's length out from it.
/// Its land is held as any settlement's is.
#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    /// Its footprint's south-west corner.
    pub low: Vec2,
    /// The corner past its footprint's north-east.
    pub high: Vec2,
    /// Its quays, each a unit along a tile axis out of it to sea and the
    /// corners of the water laid to it.
    pub quays: Vec<(Vec2, Vec<(Vec2, Vec2)>)>,
    /// The edges of all its water and basins taken as one, each from one end
    /// to the other.
    shore: Vec<(Vec2, Vec2)>,
}

impl Port {
    fn of_row(row: &crate::settlement::SettlementRow, shore: impl Fn(Vec2) -> f32) -> Option<Port> {
        let waters: Vec<(IVec2, IVec2)> = row
            .grounds
            .iter()
            .filter(|ground| ground.kind == crate::settlement::Lay::Water)
            .map(|ground| (ground.low, ground.size))
            .collect();
        Port::of(row.origin, row.extent, &waters, shore)
    }

    /// The port a settlement from `origin` across `extent` is, with water
    /// laid at each `(low, size)`, where `shore` is the coast's reach: none
    /// where none of its water reaches an edge facing the sea near by.
    pub fn of(
        origin: IVec2,
        extent: IVec2,
        waters: &[(IVec2, IVec2)],
        shore: impl Fn(Vec2) -> f32,
    ) -> Option<Port> {
        let (low, high) = (origin, origin + extent);
        let quays: Vec<(Vec2, Vec<(Vec2, Vec2)>)> =
            [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y]
                .into_iter()
                .filter_map(|out| {
                    let reaches = |(at, size): (IVec2, IVec2)| match (out.x, out.y) {
                        (1, _) => at.x + size.x == high.x,
                        (-1, _) => at.x == low.x,
                        (_, 1) => at.y + size.y == high.y,
                        _ => at.y == low.y,
                    };
                    let open: Vec<(Vec2, Vec2)> = waters
                        .iter()
                        .copied()
                        .filter(|water| reaches(*water))
                        .map(|(at, size)| (at.as_vec2(), (at + size).as_vec2()))
                        .collect();
                    let middle = (low + high).as_vec2() / 2.0;
                    let edge = middle + out.as_vec2() * extent.as_vec2() / 2.0;
                    let coast = shore(edge + out.as_vec2() * BASIN);
                    // A river let in at an edge is no quay: the sea's water
                    // laid to one is wider along it than any river runs.
                    let along = Vec2::new(out.y.abs() as f32, out.x.abs() as f32);
                    let wide = open
                        .iter()
                        .any(|(low, high)| (*high - *low).dot(along) > 2.0 * crate::drainage::WIDE);
                    (wide && coast > -PORT_NEAR).then_some((out.as_vec2(), joined(open, waters)))
                })
                .collect();
        (!quays.is_empty()).then(|| {
            let mut port = Port {
                low: low.as_vec2(),
                high: high.as_vec2(),
                quays,
                shore: Vec::new(),
            };
            port.shore = shore_of(&port.pieces());
            port
        })
    }

    /// Its water and basins, each once.
    fn pieces(&self) -> Vec<(Vec2, Vec2)> {
        let mut pieces: Vec<(Vec2, Vec2)> = Vec::new();
        for (out, waters) in &self.quays {
            for piece in waters.iter().copied().chain([self.basin(*out)]) {
                if !pieces.contains(&piece) {
                    pieces.push(piece);
                }
            }
        }
        pieces
    }

    fn quay_line(&self, out: Vec2) -> Vec2 {
        match out.x + out.y > 0.0 {
            true => self.high,
            false => self.low,
        }
    }

    /// Signed tiles `at` is out past the quay facing `out`.
    pub fn past_quay(&self, out: Vec2, at: Vec2) -> f32 {
        (at - self.quay_line(out)).dot(out)
    }

    /// Signed tiles `at` is out past whichever quay it is furthest before.
    pub fn past_quays(&self, at: Vec2) -> f32 {
        self.quays
            .iter()
            .map(|(out, _)| self.past_quay(*out, at))
            .fold(f32::MIN, f32::max)
    }

    /// The sea held open before the quay facing `out`: its corners.
    pub fn basin(&self, out: Vec2) -> (Vec2, Vec2) {
        let across = Vec2::new(out.y.abs(), out.x.abs());
        let along = out.abs();
        let quay = self.quay_line(out);
        let side = across * BASIN_SIDE;
        let a = self.low * across + quay * along - side;
        let b = self.high * across + (quay + out * BASIN) * along + side;
        (a.min(b), a.max(b))
    }

    /// Whether a cell's middle at `at` lies wholly out in a basin, or in the
    /// water laid to a quay, by `inset` tiles.
    pub fn open_at(&self, at: Vec2, inset: f32) -> bool {
        self.quays.iter().any(|(out, waters)| {
            let (low, high) = self.basin(*out);
            let within = |(low, high): (Vec2, Vec2)| {
                at.cmpge(low + Vec2::splat(inset)).all()
                    && at.cmple(high - Vec2::splat(inset)).all()
            };
            (self.past_quay(*out, at) >= inset && within((low, high)))
                || waters.iter().copied().any(within)
        })
    }

    /// Tiles `at` is outside its footprint, nought within it.
    pub fn outside(&self, at: Vec2) -> f32 {
        outside(self.low, self.high, at)
    }

    /// Signed tiles from the edge of its water, the basins and what is laid
    /// to the quays: positive in it.
    ///
    /// Measured in from the edge of them all as one: measured piece by
    /// piece, where two pieces met was their edge too, and a line of dry
    /// ground ran across the harbour along every seam, foam and all.
    pub fn water(&self, at: Vec2) -> f32 {
        let outside = self
            .quays
            .iter()
            .flat_map(|(out, waters)| waters.iter().copied().chain([self.basin(*out)]))
            .map(|(low, high)| outside(low, high, at))
            .fold(f32::INFINITY, f32::min);
        if outside > 0.0 {
            return -outside;
        }
        self.shore
            .iter()
            .map(|(from, to)| {
                let along = (at - *from).dot(*to - *from) / from.distance_squared(*to);
                at.distance(from.lerp(*to, along.clamp(0.0, 1.0)))
            })
            .fold(f32::INFINITY, f32::min)
    }

    /// `edge` as this port leaves it at `at`: its own water alone on its
    /// footprint, and its water open on the sea before it.
    pub fn leaves(&self, at: Vec2, edge: f32) -> f32 {
        let outside = self.outside(at);
        if outside > BASIN + BASIN_SIDE + FAR {
            return edge;
        }
        let water = self.water(at);
        match outside <= 0.0 {
            true => water,
            false => edge.max(water),
        }
    }

    /// How far `at` is the sea before one of its quays: one before it, out
    /// past its ends by [`BASIN_SIDE`], and nought [`FRONT_SIDE`] past that
    /// or as far back of it.
    fn fronting(&self, at: Vec2) -> f32 {
        if self.outside(at) > FRONT_SIDE + BASIN + FAR {
            return 0.0;
        }
        self.quays
            .iter()
            .map(|(out, _)| {
                let (low, high) = self.basin(*out);
                let along = out.abs();
                // The basin run on out to sea for ever.
                let (low, high) = (
                    low - along * FAR * 4.0 * out.min(Vec2::ZERO).abs(),
                    high + along * FAR * 4.0 * out.max(Vec2::ZERO),
                );
                let off = outside(low, high, at);
                1.0 - crate::noise::smoothstep(0.0, FRONT_SIDE, off)
            })
            .fold(0.0, f32::max)
    }

    /// [`reach`]'s keeping of the sea off it: off its landward sides and
    /// back, and none before its quays.
    fn kept(&self, at: Vec2) -> f32 {
        match self.past_quays(at) >= 0.0 {
            true => f32::INFINITY,
            false => self.outside(at) - PORT_KEEP,
        }
    }
}

/// `open`, the water laid to a quay, with all the water that meets it along
/// more than a river is wide, and so on out: a reach of the basin round a
/// corner of the quays is the sea's too, where a river let into it end on is
/// not.
fn joined(mut open: Vec<(Vec2, Vec2)>, waters: &[(IVec2, IVec2)]) -> Vec<(Vec2, Vec2)> {
    let meet = |(al, ah): (Vec2, Vec2), (bl, bh): (Vec2, Vec2)| {
        let shared = ah.min(bh) - al.max(bl);
        match shared.cmpgt(Vec2::ZERO).all() {
            true => f32::INFINITY,
            false if shared.cmpge(Vec2::ZERO).all() => shared.max_element(),
            false => 0.0,
        }
    };
    let waters: Vec<(Vec2, Vec2)> = waters
        .iter()
        .map(|(at, size)| (at.as_vec2(), (*at + *size).as_vec2()))
        .collect();
    loop {
        let more: Vec<(Vec2, Vec2)> = waters
            .iter()
            .copied()
            .filter(|water| !open.contains(water))
            .filter(|water| {
                open.iter()
                    .any(|laid| meet(*laid, *water) > 2.0 * crate::drainage::WIDE)
            })
            .collect();
        if more.is_empty() {
            return open;
        }
        open.extend(more);
    }
}

/// The edges of `pieces` taken as one: each piece's sides but where another
/// lies past them.
fn shore_of(pieces: &[(Vec2, Vec2)]) -> Vec<(Vec2, Vec2)> {
    let mut shore = Vec::new();
    for (index, (low, high)) in pieces.iter().copied().enumerate() {
        for axis in [0, 1] {
            let other = 1 - axis;
            for (line, out) in [(low[axis], -1.0), (high[axis], 1.0)] {
                let mut left = vec![(low[other], high[other])];
                for (k, (l, h)) in pieces.iter().copied().enumerate() {
                    let past = match out > 0.0 {
                        true => l[axis] <= line && line < h[axis],
                        false => l[axis] < line && line <= h[axis],
                    };
                    if k == index || !past {
                        continue;
                    }
                    left = left
                        .into_iter()
                        .flat_map(|(a, b)| {
                            [(a, b.min(l[other])), (a.max(h[other]), b)]
                                .into_iter()
                                .filter(|(a, b)| b > a)
                        })
                        .collect();
                }
                shore.extend(left.into_iter().map(|(a, b)| {
                    let end = |along: f32| {
                        let mut at = Vec2::ZERO;
                        at[axis] = line;
                        at[other] = along;
                        at
                    };
                    (end(a), end(b))
                }));
            }
        }
    }
    shore
}

/// On a port's footprint, whether `tile` is its sea, edge to edge; `None` off
/// every port. Its quays stand square on the tiles, and a waterline cut
/// between corners left a tile of town water between the sea and their faces.
pub fn harbour(tile: IVec2) -> Option<bool> {
    let middle = tile.as_vec2() + Vec2::splat(0.5);
    ports()
        .iter()
        .find(|port| port.outside(middle) <= 0.0)
        .map(|port| port.water(middle) > 0.0)
}

/// Whether a pile of a pier stands at the tile corner `corner`, as the rows
/// lay their piers. Piers are no ways, so no estate moves one.
pub fn pile(corner: IVec2) -> bool {
    piles().contains(&corner)
}

fn piles() -> &'static std::collections::HashSet<IVec2> {
    static PILES: OnceBox<std::collections::HashSet<IVec2>> = OnceBox::new();
    PILES.get_or_init(|| {
        let estate = crate::estate::Estate::rows();
        Box::new(
            crate::settlement::settlements()
                .iter()
                .filter(|row| {
                    row.grounds
                        .iter()
                        .any(|ground| matches!(ground.kind, crate::settlement::Lay::Pier(_)))
                })
                .flat_map(|row| {
                    row.laid_up_in(&estate)
                        .into_iter()
                        .filter(|(piece, ..)| *piece == "pier_pile")
                        .map(|(_, at, _)| at.round().as_ivec2())
                        .collect::<Vec<_>>()
                })
                .collect(),
        )
    })
}

/// Whether a tile is under the sea rather than a pond, a lake or a river.
pub fn is_sea(tile: IVec2) -> bool {
    crate::terrain::is_water(tile) && sea_edge(tile.as_vec2()) > -SEA_SIDE
}

/// Tiles back from the sea's shore water still counts as its: a river's mouth
/// opening into it.
const SEA_SIDE: f32 = 4.0;

/// Whether a tile is sea too deep to wade.
pub fn is_deep(tile: IVec2) -> bool {
    sea_edge(tile.as_vec2() + Vec2::splat(0.5)) > WADE && crate::terrain::is_water(tile)
}

/// Whether `at` is on the mainland rather than an isle across the water.
pub fn on_mainland(at: Vec2) -> bool {
    crate::drainage::inside(at) < 1.0 || crate::drainage::realm().on_mainland(at)
}

/// Whether `at` lies across the water from the realm's heart: on an isle, or
/// out on a cape the sea cuts off on the way in, which the highways between
/// the towns cannot reach round.
pub fn across_the_water(at: Vec2) -> bool {
    if !on_mainland(at) {
        return true;
    }
    let toward = -at.normalize_or_zero();
    let reach = at.length().min(CUT_OFF);
    (1..=(reach / CUT_OFF_STEP) as i32).any(|k| at_sea(at + toward * k as f32 * CUT_OFF_STEP))
}

/// Tiles in from a place toward the spawn, and between the looks, over which
/// the sea cuts it off.
const CUT_OFF: f32 = 400.0;
const CUT_OFF_STEP: f32 = 8.0;

/// Whether `at` is out on the sea, by the coast alone: for asking of a spot
/// before any ground is laid there, as where a place would stand.
pub fn at_sea(at: Vec2) -> bool {
    sea_edge(at) > 0.0
}

pub use crate::drainage::Harbour;

/// The realm's harbour sites, best first: see [`Harbour`].
pub fn harbours() -> &'static [Harbour] {
    crate::drainage::realm().harbours()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bound told from distances alone is never under what the fields say, wherever it is used,
    /// and does tell most of the country from the coast.
    #[test]
    fn the_coast_is_never_past_its_bound() {
        let (mut inland, mut told) = (0, 0);
        for y in (-9000..9000).step_by(97) {
            for x in (-9000..9000).step_by(89) {
                let at = Vec2::new(x as f32, y as f32);
                let reach = shape().reach(at);
                for limit in [0.0, -crate::river::REACH, -FAR, -160.0] {
                    if surely_under(at, limit) {
                        assert!(reach < limit, "{at}: {reach} is not under {limit}");
                    }
                }
                inland += usize::from(reach < -160.0);
                told += usize::from(surely_under(at, -160.0));
            }
        }
        assert!(told * 2 > inland, "only {told} of {inland} told apart");
    }

    /// Rare Port as City Expansion would lay it at the river's mouth by
    /// Rareford: its north and east edges on the sea, a basin of its own
    /// water in its north-east corner reaching both, and two fingers of water
    /// between piers on its east quay. Its corner, size and water.
    fn a_port_row() -> (IVec2, IVec2, Vec<(IVec2, IVec2)>) {
        let (origin, extent) = (IVec2::new(390, 594), IVec2::new(230, 260));
        let waters = vec![
            (IVec2::new(520, 754), IVec2::new(100, 100)),
            (IVec2::new(590, 640), IVec2::new(30, 8)),
            (IVec2::new(590, 670), IVec2::new(30, 8)),
        ];
        (origin, extent, waters)
    }

    /// A row whose water reaches its edges facing the sea is a port: no keep
    /// of its own and none of Rareford's before its quays (1), the sea up to
    /// its quays and in between its piers, deep a berth out (2), its own
    /// water neither raised nor dried by its hold (3), and the harbour site
    /// it stands on kept (4). Water short of an edge opens on nothing, and of
    /// the rows laid by hand only Rare Port is a port.
    #[test]
    fn a_port_row_opens_on_the_sea() {
        let lows: Vec<Vec2> = ports().iter().map(|port| port.low).collect();
        assert_eq!(
            lows,
            [Vec2::new(390.0, 594.0)],
            "a hand-placed row inland took for a port, or Rare Port not"
        );
        let (origin, extent, waters) = a_port_row();
        let shape = shape();
        let shore = |at: Vec2| shape.isled(shape.shore(at), at);
        let port = Port::of(origin, extent, &waters, shore).expect("not a port");
        let outs: Vec<Vec2> = port.quays.iter().map(|(out, _)| *out).collect();
        assert_eq!(outs, [Vec2::X, Vec2::Y], "its quays face {outs:?}");
        let inland: Vec<(IVec2, IVec2)> = waters
            .iter()
            .map(|(at, size)| (*at - IVec2::splat(4), *size))
            .collect();
        assert!(
            Port::of(origin, extent, &inland, shore).is_none(),
            "water short of an edge"
        );

        let (low, high) = (port.low, port.high);
        let east = Vec2::new(high.x, (low.y + high.y) / 2.0);
        let north = Vec2::new((low.x + high.x) / 2.0, high.y);
        let with = Shape::of(
            crate::realm::current().seed,
            crate::settlement::settlements(),
            vec![port.clone()],
        );
        for (quay, out) in [(east, Vec2::X), (north, Vec2::Y)] {
            for past in [1.0, 20.0, 60.0] {
                let at = quay + out * past;
                assert!(
                    with.reach(at) > 0.0,
                    "the coast kept off the port's sea at {at}"
                );
            }
            assert!(
                with.reach(quay - out * 30.0) < 0.0,
                "the sea in the port at {quay}"
            );
        }
        let behind = low - Vec2::splat(20.0);
        assert!(
            with.reach(behind) < -30.0,
            "the sea at the port's back at {behind}"
        );

        let drainage = crate::drainage::Drainage::with_ports(
            &crate::drainage::Params::realm(),
            std::slice::from_ref(&port),
        );
        let edge = |at: Vec2| port.leaves(at, drainage.sea_at(at));
        let water = |at: Vec2| drainage.water(drainage.cell_at(at.floor().as_ivec2()).unwrap());
        for (quay, out) in [(east, Vec2::X), (north, Vec2::Y)] {
            let across = Vec2::new(out.y, out.x);
            for side in [-60.0, 0.0, 60.0] {
                let quayside = quay + out * 0.5 + across * side;
                assert!(
                    edge(quayside) > 0.0,
                    "the sea stops short of the quay at {quayside}"
                );
                assert_eq!(
                    water(quay + out * 12.0 + across * side),
                    crate::drainage::Water::Sea
                );
                for off in [-3.0, 0.0, 3.0] {
                    let berth = quay + out * 22.0 + across * (side + off);
                    assert!(edge(berth) > WADE, "shallows at a berth's end at {berth}");
                }
            }
        }
        for finger in [Vec2::new(600.0, 644.0), Vec2::new(600.0, 674.0)] {
            assert!(edge(finger) > 0.0, "no sea between the piers at {finger}");
        }
        for pier in [
            Vec2::new(600.0, 660.0),
            Vec2::new(560.0, 700.0),
            Vec2::new(450.0, 650.0),
        ] {
            assert!(edge(pier) < 0.0, "the sea over the port's land at {pier}");
        }
        let basin = Vec2::new(570.0, 804.0);
        assert!(edge(basin) > 20.0, "the port's basin is shallow at {basin}");
        assert_eq!(
            water(basin),
            crate::drainage::Water::Sea,
            "the hold raised its basin"
        );
        assert!(
            drainage
                .harbours()
                .iter()
                .any(|h| port.outside(h.at) < 220.0),
            "the harbour site under the port is lost"
        );
    }

    /// Rare Port's harbour is one sea: wet at every corner its pieces of
    /// water close round, seams and the quays' line included (1), with the
    /// reach round the corner of its quays that touches no edge (2), and
    /// without the river let in end on (3).
    #[test]
    fn a_ports_harbour_is_one_sea() {
        let port = &ports()[0];
        let pieces = port.pieces();
        let within = |tile: Vec2| {
            pieces
                .iter()
                .any(|(low, high)| tile.cmpge(*low).all() && tile.cmplt(*high).all())
        };
        let (low, high) = pieces.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(l, h), (a, b)| (l.min(*a), h.max(*b)),
        );
        let mut closed = 0;
        for y in low.y as i32..=high.y as i32 {
            for x in low.x as i32..=high.x as i32 {
                let corner = Vec2::new(x as f32, y as f32);
                let round = [(0.0, 0.0), (-1.0, 0.0), (0.0, -1.0), (-1.0, -1.0)];
                if round
                    .iter()
                    .all(|(dx, dy)| within(corner + Vec2::new(*dx, *dy)))
                {
                    assert!(port.water(corner) > 0.0, "dry in the harbour at {corner}");
                    closed += 1;
                }
            }
        }
        assert!(closed > 10_000, "only {closed} corners of harbour");

        let laid: Vec<(Vec2, Vec2)> = port
            .quays
            .iter()
            .flat_map(|(_, waters)| waters.iter().copied())
            .collect();
        assert!(
            laid.iter()
                .any(|(l, h)| l.cmpgt(port.low).all() && h.cmplt(port.high).all()),
            "the harbour round the quays' corner is no sea"
        );
        let row = crate::settlement::settlements()
            .iter()
            .find(|row| row.origin.as_vec2() == port.low)
            .expect("no row for the port");
        let rivers: Vec<Vec2> = row
            .grounds
            .iter()
            .filter(|ground| ground.kind == crate::settlement::Lay::Water)
            .map(|ground| (ground.low.as_vec2(), (ground.low + ground.size).as_vec2()))
            .filter(|water| !laid.contains(water))
            .map(|(l, h)| (l + h) / 2.0)
            .collect();
        assert!(!rivers.is_empty(), "the river taken for the sea");
        for river in rivers {
            assert!(port.water(river) < 0.0, "the sea up the river at {river}");
        }
    }

    /// No strip of land stands just out past a port's basin where the coast
    /// is well out to sea: a range across its mouth was cut off square at
    /// the basin's edge, and what stood beyond was a ruled bar in the sea.
    #[test]
    fn no_bar_stands_across_a_harbour_mouth() {
        let drainage = crate::drainage::realm();
        let mut looked = 0;
        for port in ports() {
            for (out, _) in &port.quays {
                let (low, high) = port.basin(*out);
                let (from, to) = (low - Vec2::splat(20.0), high + Vec2::splat(20.0));
                for y in (from.y as i32..to.y as i32).step_by(2) {
                    for x in (from.x as i32..to.x as i32).step_by(2) {
                        let at = Vec2::new(x as f32, y as f32) + Vec2::splat(0.5);
                        let off = (low - at).max(at - high).max(Vec2::ZERO).length();
                        if off == 0.0 || off > 20.0 || port.past_quay(*out, at) <= 0.0 {
                            continue;
                        }
                        if reach(at) < 2.0 * BASIN {
                            continue;
                        }
                        looked += 1;
                        assert_eq!(
                            drainage.water_at(at),
                            crate::drainage::Water::Sea,
                            "land out past the harbour at {at}"
                        );
                    }
                }
            }
        }
        assert!(looked > 500, "only {looked} points past the harbour");
    }

    /// A harbour site is dry level ground on the sea's shore, with water a
    /// ship can lie in a short row out, and none crowds another or a town
    /// laid by hand.
    #[test]
    fn a_harbour_has_deep_water_by_level_ground() {
        let found = harbours();
        assert!(found.len() >= 4, "only {} harbour sites", found.len());
        assert!(
            found.iter().any(|h| h.river),
            "no harbour at a river's mouth"
        );
        assert!(found.iter().any(|h| !h.river), "no harbour in a bay");
        for harbour in found {
            assert!(
                !at_sea(harbour.at),
                "a harbour out at sea at {}",
                harbour.at
            );
            assert!(
                sea_edge(harbour.water) > 12.0,
                "shallows at {}",
                harbour.water
            );
            assert!(harbour.at.distance(harbour.water) < 40.0);
            assert!(harbour.facing.dot(harbour.water - harbour.at) > 0.0);
            for other in found {
                assert!(other == harbour || other.at.distance(harbour.at) >= 200.0);
            }
        }
    }

    /// No way runs out over the sea, on foot or on a deck.
    #[test]
    fn no_way_runs_out_onto_the_sea() {
        let mut near = 0;
        for y in -1..4 {
            for x in 0..4 {
                for road in crate::settle::network::roads_in(IVec2::new(x, y)).iter() {
                    for pair in road.points.windows(2) {
                        let steps = (pair[0].distance(pair[1]).ceil() as i32).max(1);
                        for k in 0..=steps {
                            let at = pair[0].lerp(pair[1], k as f32 / steps as f32);
                            near += usize::from(sea_edge(at) > -40.0);
                            assert!(!is_sea(at.floor().as_ivec2()), "a way on the sea at {at}");
                        }
                    }
                }
            }
        }
        assert!(near > 50, "only {near} points of way near the sea");
    }

    #[test]
    fn the_hand_placed_settlements_stand_well_inland() {
        for row in crate::settlement::settlements() {
            // A port meets the sea on purpose.
            if ports().iter().any(|port| port.low == row.origin.as_vec2()) {
                continue;
            }
            for corner in [
                row.origin,
                row.origin + row.extent,
                row.origin + IVec2::new(row.extent.x, 0),
                row.origin + IVec2::new(0, row.extent.y),
            ] {
                let edge = sea_edge(corner.as_vec2());
                assert!(edge <= -FAR, "{} is {edge} from the sea", row.slug);
                assert!(
                    reach(corner.as_vec2()) < -(KEEP - 2.5 * (KEEP_WANDER + COVE)),
                    "{} by the coast",
                    row.slug
                );
            }
        }
    }

    /// The spawn and Rareford are on the mainland, the large isle across the
    /// water is not, and no town stands on it.
    #[test]
    fn an_isle_is_not_the_mainland() {
        assert!(on_mainland(Vec2::ZERO));
        assert!(on_mainland(Vec2::new(150.0, 230.0)));
        let isle = Vec2::new(924.0, 1089.0);
        assert!(
            !at_sea(isle) && across_the_water(isle),
            "{isle} is not across the water"
        );
        let region = crate::settle::region_of(isle.as_ivec2());
        assert!(
            crate::settle_gen::site_of(region)
                .is_none_or(|site| site.tier < crate::settle_gen::Tier::Town),
            "a town on the isle"
        );
    }

    #[test]
    fn the_sea_is_an_ocean_and_runs_on_past_the_realm() {
        let (mut sea, mut total) = (0, 0);
        for y in (-1500..1500).step_by(30) {
            for x in (-1500..1500).step_by(30) {
                total += 1;
                sea += usize::from(at_sea(Vec2::new(x as f32, y as f32)));
            }
        }
        let share = sea as f32 / total as f32;
        assert!(
            (0.15..0.45).contains(&share),
            "the sea is {share:.3} of the realm"
        );
        let out = shape().fall * 2600.0;
        assert!(at_sea(out), "land at {out} past the realm, down its fall");
        assert!(!at_sea(-out), "sea at {} past the realm, up its fall", -out);
    }

    /// What a chunk out at sea and one on its coast cost to lay, as
    /// `height::what_a_fresh_chunk_costs` lays one; in release, by hand.
    #[test]
    #[ignore = "a measure, not a test"]
    fn what_a_sea_chunk_costs() {
        use crate::chunk::{CHUNK_TILES, ChunkCoord};
        crate::drainage::realm();
        let shores = [
            (549, 645),
            (735, 147),
            (699, 375),
            (969, 873),
            (1017, 1137),
            (849, 609),
        ];
        let sets: [(&str, Vec<ChunkCoord>); 3] = [
            (
                "inland",
                (0..24)
                    .map(|k| ChunkCoord(IVec2::new(-30 + (k % 6) * 11, -30 + (k / 6) * 13)))
                    .collect(),
            ),
            (
                "open sea",
                (0..12)
                    .map(|k| ChunkCoord(IVec2::new(36 + (k % 4) * 3, 1 + (k / 4) * 3)))
                    .collect(),
            ),
            (
                "coast",
                shores
                    .iter()
                    .flat_map(|(x, y)| [0, 1].map(|d| ChunkCoord(IVec2::new(x / 32 + d, y / 32))))
                    .collect(),
            ),
        ];
        for (name, chunks) in sets {
            // The places and ways round them first: laying those is a
            // streamer's separate job, and the ground only reads them.
            for chunk in &chunks {
                let origin = chunk.origin_tile();
                for y in (0..=CHUNK_TILES as i32).step_by(4) {
                    for x in (0..=CHUNK_TILES as i32).step_by(4) {
                        let corner = origin + IVec2::new(x, y);
                        crate::settle::road_at(corner.as_vec2());
                        crate::structures::worn(corner);
                    }
                }
            }
            let started = std::time::Instant::now();
            let (mut wet, mut kept) = (0usize, 0usize);
            for chunk in &chunks {
                let patch = crate::height::Patch::of(*chunk);
                let origin = chunk.origin_tile();
                for y in 0..=CHUNK_TILES as i32 {
                    for x in 0..=CHUNK_TILES as i32 {
                        let corner = origin + IVec2::new(x, y);
                        wet += usize::from(crate::terrain::is_water(corner));
                        kept += crate::terrain::footing_at(corner) as usize;
                        kept += usize::from(patch.walkable(corner).unwrap_or(false));
                    }
                }
            }
            println!(
                "{name}: {:?} a chunk over {} ({wet} wet corners, {kept})",
                started.elapsed() / chunks.len() as u32,
                chunks.len()
            );
        }
    }

    #[test]
    fn deep_water_is_not_walked() {
        let out = shape().fall * 1200.0;
        let deep = (0..40)
            .map(|k| (out + shape().fall.perp() * (k as f32 * 20.0 - 400.0)).as_ivec2())
            .filter(|tile| is_deep(*tile))
            .collect::<Vec<_>>();
        assert!(deep.len() > 10, "only {} deep tiles offshore", deep.len());
        for tile in deep {
            assert!(
                !crate::height::walkable(tile),
                "the deep sea at {tile} is walked"
            );
        }
    }

    #[test]
    fn a_piers_piles_stand_in_its_ports_sea() {
        assert!(!piles().is_empty(), "Rare Port's piers stand on no piles");
        for corner in piles() {
            let wet = [IVec2::ZERO, IVec2::NEG_X, IVec2::NEG_Y, IVec2::NEG_ONE]
                .iter()
                .any(|step| harbour(*corner + *step) == Some(true));
            assert!(wet, "a pile on dry ground at {corner}");
        }
    }
}
