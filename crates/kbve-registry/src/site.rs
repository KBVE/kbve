//! A settlement's site, checked as one thing.
//!
//! The bake puts every `docs/mapdb` settlement row through [`check_site`], and
//! a game puts a settlement it lays out for itself through the same function,
//! so a hand-made place and a generated one answer to one set of rules rather
//! than two copies that drift. It reads a decoded [`SettlementLayout`], not a
//! row, for that reason.
//!
//! How a plan turns to face its lot lives here too: the site needs it to find
//! where a turned building's doors open, and anything that raises or lays out
//! a turned building has to agree with it tile for tile.

use std::collections::BTreeSet;

use kbve_proto::kbve::map::v1::{
    BuildingLayout, EdgeGap, GroundKind, LayoutOpening, LayoutRoom, LayoutSide, LayoutStair,
    PlacementMode, SettlementLayout, WallRun,
};

/// The room a settlement keeps between what it builds, in tiles, for a
/// hand-laid row and a generated place alike.
///
/// The camera looks from the south-east: a two-storey ridge hides about
/// eleven tiles behind it and a curtain wall about thirteen, so a place laid
/// tight is one whose streets cannot be seen, and a cutaway has nowhere to
/// open. dist/spacing/README.md has the reasoning and the before and after.
pub mod spacing {
    /// A main street: two wagons pass, with a body on foot either side. A
    /// wagon is drawn four and a half tiles across its wheels.
    pub const MAIN_STREET: i32 = 11;
    /// A street: a wagon, and bodies pass it.
    pub const STREET: i32 = 7;
    /// A lane: a wagon.
    pub const LANE: i32 = 6;
    /// A passage between rows: two bodies pass.
    pub const ALLEY: i32 = 2;
    /// Between two buildings that are not one terrace: a body walks between,
    /// and a cut wall of one is not drawn against the other.
    pub const DETACHED_GAP: i32 = 2;
    /// Houses in a row before a passage breaks it.
    pub const TERRACE_MOST: usize = 3;
    /// A yard behind a building, kept from the next row and the next street,
    /// so a back door opens onto ground and a row does not hide the street
    /// behind it from the camera.
    pub const YARD: i32 = 3;
    /// Clear inside a wall run: room for a wall's cut stub, and a way round.
    pub const POMERIUM: i32 = 7;
    /// How far anything of two storeys or more stands back from a street's
    /// south or east side, the side between the street and the camera.
    pub const CAMERA_SETBACK: i32 = 3;
    /// A square is this deep for every storey of the tallest building
    /// fronting it, up to [`SQUARE_DEPTH_MOST`].
    pub const SQUARE_PER_STOREY: i32 = 4;
    /// See [`SQUARE_PER_STOREY`]: past this a square is deep enough to be
    /// seen across whatever fronts it.
    pub const SQUARE_DEPTH_MOST: i32 = 12;

    const _: () = assert!(MAIN_STREET > STREET && STREET > LANE && LANE > ALLEY);
    const _: () = assert!(POMERIUM >= STREET, "a street fits inside a wall");
}

/// A site that breaks a rule: the field, from the layout's root, and what is
/// wrong with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteFault {
    /// Where, as `lots.3` or `walls.0.storeys`.
    pub field: String,
    /// What is wrong.
    pub why: String,
}

impl std::fmt::Display for SiteFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.field, self.why)
    }
}

fn fault(field: impl Into<String>, why: impl Into<String>) -> SiteFault {
    SiteFault {
        field: field.into(),
        why: why.into(),
    }
}

/// Tiles `[x0, y0, x1, y1)`.
type Rect = [i32; 4];

fn meets(a: &Rect, b: &Rect) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

fn within(rect: &Rect, (x, y): (i32, i32)) -> bool {
    (rect[0]..rect[2]).contains(&x) && (rect[1]..rect[3]).contains(&y)
}

/// Whether two rectangles stand edge to edge along a length of at least a
/// tile: a party wall, not a corner touching a corner.
fn abut(a: &Rect, b: &Rect) -> bool {
    let along = |lo: i32, hi: i32, lo2: i32, hi2: i32| hi.min(hi2) - lo.max(lo2) > 0;
    ((a[2] == b[0] || b[2] == a[0]) && along(a[1], a[3], b[1], b[3]))
        || ((a[3] == b[1] || b[3] == a[1]) && along(a[0], a[2], b[0], b[2]))
}

/// How many storeys a room stands through.
pub fn height(room: &LayoutRoom) -> i32 {
    room.height.unwrap_or(1)
}

/// Whether `room` takes the tile `(x, y)` on `storey`, as its floor or as the
/// air over a floor below it.
pub fn stands_in(room: &LayoutRoom, storey: i32, x: i32, y: i32) -> bool {
    (room.storey..room.storey + height(room)).contains(&storey)
        && (room.x..room.x + room.w).contains(&x)
        && (room.y..room.y + room.d).contains(&y)
}

/// The ground storey's extent: a building's footprint, as the game reckons it.
pub fn extent(rooms: &[LayoutRoom]) -> (i32, i32) {
    rooms
        .iter()
        .filter(|room| room.storey == 0)
        .fold((0, 0), |(w, d), room| {
            (w.max(room.x + room.w), d.max(room.y + room.d))
        })
}

/// The tile beyond `(x, y)` through its `side`.
pub fn beyond((x, y): (i32, i32), side: LayoutSide) -> (i32, i32) {
    match side {
        LayoutSide::North => (x, y + 1),
        LayoutSide::East => (x + 1, y),
        LayoutSide::South => (x, y - 1),
        _ => (x - 1, y),
    }
}

/// The four sides, clockwise from north: turning a plan a quarter is a step
/// along this.
const TURN: [LayoutSide; 4] = [
    LayoutSide::North,
    LayoutSide::East,
    LayoutSide::South,
    LayoutSide::West,
];

fn index(of: LayoutSide) -> usize {
    TURN.iter().position(|side| *side == of).unwrap_or(2)
}

/// The side across from `side`.
pub fn opposite(side: LayoutSide) -> LayoutSide {
    TURN[(index(side) + 2) % 4]
}

/// The side a quarter turn clockwise of `side`, seen from above: the way a
/// flight's tiles run across from its foot.
pub fn clockwise(side: LayoutSide) -> LayoutSide {
    TURN[(index(side) + 1) % 4]
}

/// How many tiles a flight runs to climb a storey: the game's rule, written
/// once here so the bake places a flight by the same length the game walks.
pub const FLIGHT: i32 = 3;

/// Every tile of `stair`, a row at a time from its foot.
pub fn flight(stair: &LayoutStair) -> Vec<(i32, i32)> {
    let climbs = LayoutSide::try_from(stair.climbs).unwrap_or_default();
    let across = clockwise(climbs);
    let mut tiles = Vec::new();
    let mut row = (stair.x, stair.y);
    for _ in 0..FLIGHT {
        let mut tile = row;
        for _ in 0..stair.wide.unwrap_or(1) {
            tiles.push(tile);
            tile = beyond(tile, across);
        }
        row = beyond(row, climbs);
    }
    tiles
}

/// Where `of`, a side of a plan, ends up once the plan faces `facing`.
pub fn turned_side(of: LayoutSide, facing: LayoutSide) -> LayoutSide {
    let turns = (index(facing) + 4 - index(LayoutSide::South)) % 4;
    TURN[(index(of) + turns) % 4]
}

/// A plan `(w, d)` across and deep as it stands facing `facing`: the two
/// swap for a quarter turn.
pub fn turned_size((w, d): (i32, i32), facing: LayoutSide) -> (i32, i32) {
    match facing {
        LayoutSide::East | LayoutSide::West => (d, w),
        _ => (w, d),
    }
}

/// A plan's tile, counted from the south-west tile of its footprint as it
/// stands facing `facing`, which is where a lot's `x, y` puts it.
///
/// A plan facing east has its south side on the east: a quarter turn
/// counter-clockwise.
pub fn turned_tile((x, y): (i32, i32), (w, d): (i32, i32), facing: LayoutSide) -> (i32, i32) {
    match facing {
        LayoutSide::North => (w - 1 - x, d - 1 - y),
        LayoutSide::East => (d - 1 - y, x),
        LayoutSide::West => (y, w - 1 - x),
        _ => (x, y),
    }
}

fn side(said: i32) -> Option<LayoutSide> {
    LayoutSide::try_from(said)
        .ok()
        .filter(|side| *side != LayoutSide::Unspecified)
}

/// A gap a body goes through.
pub fn walked(gap: i32) -> bool {
    matches!(
        EdgeGap::try_from(gap),
        Ok(EdgeGap::Door
            | EdgeGap::DoubleDoor
            | EdgeGap::OpenBay
            | EdgeGap::Arch
            | EdgeGap::GreatArch)
    )
}

/// Whether `opening` is in its building's outer wall: no room of its own
/// takes the tile beyond it on its storey.
pub fn outer(layout: &BuildingLayout, opening: &LayoutOpening) -> bool {
    let (bx, by) = beyond(
        (opening.x, opening.y),
        side(opening.side).unwrap_or(LayoutSide::South),
    );
    !layout
        .rooms
        .iter()
        .any(|room| stands_in(room, opening.storey, bx, by))
}

/// A bare name: what a lookup by it can match.
pub fn bare(said: &str) -> bool {
    !said.is_empty()
        && said
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// Tiles a curtain wall stands across, all of them walked on its top: the
/// two either side of its line, and the rest grown out on the side it faces
/// out of, so the walk is wide enough to pass on and the ground inside is
/// the town's as it was.
pub const WALL_THICK: i32 = 4;

/// The tile either side of a run's line: what it stands on before which way
/// it faces out is known.
pub fn line_tiles(run: &WallRun) -> Option<Rect> {
    let (x0, x1) = (run.x0.min(run.x1), run.x0.max(run.x1));
    let (y0, y1) = (run.y0.min(run.y1), run.y0.max(run.y1));
    match (x0 == x1, y0 == y1) {
        (false, true) => Some([x0, y0 - 1, x1, y0 + 1]),
        (true, false) => Some([x0 - 1, y0, x0 + 1, y1]),
        _ => None,
    }
}

/// The tiles a wall run stands on: its [`line_tiles`] grown to
/// [`WALL_THICK`] across, out to its low side (south or west) where it
/// `faces_low`, and its high side where not.
pub fn run_tiles(run: &WallRun, faces_low: bool) -> Option<Rect> {
    let [x0, y0, x1, y1] = line_tiles(run)?;
    let more = WALL_THICK - 2;
    Some(match (run.y0 == run.y1, faces_low) {
        (true, true) => [x0, y0 - more, x1, y1],
        (true, false) => [x0, y0, x1, y1 + more],
        (false, true) => [x0 - more, y0, x1, y1],
        (false, false) => [x0, y0, x1 + more, y1],
    })
}

/// Which way each run faces out, true for its low side: toward the larger of
/// the two stretches of ground either side of its `lines` (each its
/// [`line_tiles`]), walled in by the runs and the `lots` they end at, the
/// world past the site larger than any. A curtain wall faces the country,
/// and a castle's wall the town it is walled off from.
pub fn faces_low(width: i32, depth: i32, lines: &[(Rect, bool)], lots: &[Rect]) -> Vec<bool> {
    let (w, d) = (width, depth);
    let at = |x: i32, y: i32| (y * w + x) as usize;
    let mut shut = vec![false; (w * d).max(0) as usize];
    let mark = |rect: &Rect, shut: &mut Vec<bool>| {
        for y in rect[1].max(0)..rect[3].min(d) {
            for x in rect[0].max(0)..rect[2].min(w) {
                shut[at(x, y)] = true;
            }
        }
    };
    for (line, _) in lines {
        mark(line, &mut shut);
        // The lots a run ends at close it.
        let near = [line[0] - 1, line[1] - 1, line[2] + 1, line[3] + 1];
        for lot in lots.iter().filter(|lot| meets(lot, &near)) {
            mark(lot, &mut shut);
        }
    }
    // Each stretch of ground by flood, and its size: the world's past the
    // site's edge.
    let mut stretch = vec![usize::MAX; shut.len()];
    let mut sizes: Vec<usize> = Vec::new();
    for start in 0..shut.len() {
        if shut[start] || stretch[start] != usize::MAX {
            continue;
        }
        let id = sizes.len();
        let (mut count, mut open) = (0, false);
        let mut edge = vec![start];
        stretch[start] = id;
        while let Some(here) = edge.pop() {
            count += 1;
            let (x, y) = (here as i32 % w, here as i32 / w);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w || ny >= d {
                    open = true;
                    continue;
                }
                let next = at(nx, ny);
                if !shut[next] && stretch[next] == usize::MAX {
                    stretch[next] = id;
                    edge.push(next);
                }
            }
        }
        sizes.push(if open { usize::MAX } else { count });
    }
    let size_at = |x: i32, y: i32| match x >= 0 && y >= 0 && x < w && y < d {
        false => usize::MAX,
        true => sizes.get(stretch[at(x, y)]).copied().unwrap_or(0),
    };
    lines
        .iter()
        .map(|(line, along_x)| {
            let mid = ((line[0] + line[2]) / 2, (line[1] + line[3]) / 2);
            match along_x {
                true => size_at(mid.0, line[1] - 1) >= size_at(mid.0, line[3]),
                false => size_at(line[0] - 1, mid.1) >= size_at(line[2], mid.1),
            }
        })
        .collect()
}

/// The tiles just past each end of a run, along its line, the whole way
/// across it.
fn run_ends(run: &WallRun, tiles: &Rect) -> [Vec<(i32, i32)>; 2] {
    if run.y0 == run.y1 {
        let across = tiles[1]..tiles[3];
        [
            across.clone().map(|y| (tiles[0] - 1, y)).collect(),
            across.map(|y| (tiles[2], y)).collect(),
        ]
    } else {
        let across = tiles[0]..tiles[2];
        [
            across.clone().map(|x| (x, tiles[1] - 1)).collect(),
            across.map(|x| (x, tiles[3])).collect(),
        ]
    }
}

struct Placed<'a> {
    rect: Rect,
    facing: LayoutSide,
    size: (i32, i32),
    layout: &'a BuildingLayout,
}

impl Placed<'_> {
    /// Where a plan's tile and side are in the site.
    fn site(&self, tile: (i32, i32), side: LayoutSide) -> ((i32, i32), LayoutSide) {
        let (x, y) = turned_tile(tile, self.size, self.facing);
        (
            (self.rect[0] + x, self.rect[1] + y),
            turned_side(side, self.facing),
        )
    }
}

/// Every rule a settlement's site answers to:
///
/// - a placement, fixed by hand or generated for a region, never both;
/// - lots with unique bare ids, each naming a building `building` knows,
///   inside the site once turned and clear of each other and of the water;
/// - lots that stand wall to wall are of one terrace, a terrace's lots each
///   share a wall with another of it, and no lot opens a gap into the lot it
///   shares a wall with;
/// - wall runs along a grid line, inside the site, clear of lots, grounds and
///   each other, and closed: each end meets a lot -- a tower, a gatehouse --
///   or another run, so a way through the wall is a way through a building;
/// - a way out above the ground is a door `onto_walk`, and opens onto a wall
///   walk at its storey; a way out on the ground opens onto neither a wall
///   nor the water;
/// - grounds inside the site, their gates on their sides, nothing but a
///   bridge on the water, and a bridge over water with dry ground at both
///   ends of its span;
/// - terraces on the site;
/// - props on the site, off the water and out of every lot: a tree on the
///   ground a building was later laid over grew up through its floor.
pub fn check_site<'a>(
    site: &SettlementLayout,
    building: impl Fn(&str) -> Option<&'a BuildingLayout>,
) -> Result<(), SiteFault> {
    let placement = site
        .placement
        .as_ref()
        .ok_or_else(|| fault("placement", "is missing"))?;
    match (
        PlacementMode::try_from(placement.mode),
        placement.region.is_some(),
    ) {
        (Ok(PlacementMode::Fixed), false) | (Ok(PlacementMode::Generated), true) => {}
        (Ok(PlacementMode::Fixed), true) => {
            return Err(fault(
                "placement.region",
                "is a generated place's, and this one is fixed",
            ));
        }
        (Ok(PlacementMode::Generated), false) => {
            return Err(fault(
                "placement.region",
                "is missing: a generated place is keyed by the region it was laid out for",
            ));
        }
        _ => return Err(fault("placement.mode", "is not a known placement")),
    }
    let (width, depth) = (site.width, site.depth);
    if width < 1 {
        return Err(fault("width", "is under 1"));
    }
    if depth < 1 {
        return Err(fault("depth", "is under 1"));
    }
    let on_site = |(x, y): (i32, i32)| (0..width).contains(&x) && (0..depth).contains(&y);
    if site.wall_storeys.is_some_and(|n| n < 1) {
        return Err(fault("wall_storeys", "is under 1"));
    }

    let water: Vec<(usize, Rect)> = site
        .grounds
        .iter()
        .enumerate()
        .filter(|(_, ground)| ground.kind == GroundKind::Water as i32)
        .map(|(at, ground)| {
            (
                at,
                [ground.x, ground.y, ground.x + ground.w, ground.y + ground.d],
            )
        })
        .collect();
    let wet = |tile: (i32, i32)| water.iter().any(|(_, rect)| within(rect, tile));
    let bridged: Vec<Rect> = site
        .grounds
        .iter()
        .filter(|ground| {
            ground.kind == GroundKind::Bridge as i32 || ground.kind == GroundKind::Pier as i32
        })
        .map(|ground| [ground.x, ground.y, ground.x + ground.w, ground.y + ground.d])
        .collect();
    let sunk = |tile: (i32, i32)| wet(tile) && !bridged.iter().any(|rect| within(rect, tile));

    let mut ids = BTreeSet::new();
    let mut placed: Vec<Placed> = Vec::new();
    for (at, lot) in site.lots.iter().enumerate() {
        let field = format!("lots.{at}");
        if !bare(&lot.id) {
            return Err(fault(format!("{field}.id"), "is not a bare lowercase name"));
        }
        if !ids.insert(lot.id.as_str()) {
            return Err(fault(
                format!("{field}.id"),
                "is a lot the site already has",
            ));
        }
        let facing =
            side(lot.facing).ok_or_else(|| fault(format!("{field}.facing"), "is not a side"))?;
        let layout = building(&lot.building_ref).ok_or_else(|| {
            fault(
                format!("{field}.building_ref"),
                format!(
                    "names '{}', which is no row with a layout",
                    lot.building_ref
                ),
            )
        })?;
        if lot.terrace.as_deref().is_some_and(|name| !bare(name)) {
            return Err(fault(
                format!("{field}.terrace"),
                "is not a bare lowercase name",
            ));
        }
        if lot.x < 0 || lot.y < 0 {
            return Err(fault(field, "is under nought"));
        }
        let size = extent(&layout.rooms);
        let (w, d) = turned_size(size, facing);
        let rect = [lot.x, lot.y, lot.x + w, lot.y + d];
        if rect[2] > width || rect[3] > depth {
            return Err(fault(field, "runs past the site"));
        }
        if let Some(other) = placed.iter().position(|other| meets(&other.rect, &rect)) {
            return Err(fault(field, format!("overlaps lots.{other}")));
        }
        if let Some((pool, _)) = water.iter().find(|(_, pool)| meets(pool, &rect)) {
            return Err(fault(
                field,
                format!("stands in the water of grounds.{pool}"),
            ));
        }
        placed.push(Placed {
            rect,
            facing,
            size,
            layout,
        });
    }

    let mut lines = Vec::new();
    for (at, run) in site.walls.iter().enumerate() {
        let line = line_tiles(run).ok_or_else(|| {
            fault(
                format!("walls.{at}"),
                "is not along one grid line, or is no length",
            )
        })?;
        lines.push((line, run.y0 == run.y1));
    }
    let lot_rects: Vec<Rect> = placed.iter().map(|lot| lot.rect).collect();
    let low = faces_low(width, depth, &lines, &lot_rects);
    let mut runs: Vec<(Rect, i32, bool)> = Vec::new();
    for (at, run) in site.walls.iter().enumerate() {
        let field = format!("walls.{at}");
        let storeys = run.storeys.or(site.wall_storeys).ok_or_else(|| {
            fault(
                field.clone(),
                "has no height: give it storeys, or the site wall_storeys",
            )
        })?;
        if storeys < 1 {
            return Err(fault(format!("{field}.storeys"), "is under 1"));
        }
        let rect = run_tiles(run, low[at])
            .ok_or_else(|| fault(field.clone(), "is not along one grid line, or is no length"))?;
        if rect[0] < 0 || rect[1] < 0 || rect[2] > width || rect[3] > depth {
            return Err(fault(
                field,
                "runs past the site: a wall is a tile either side of its line, grown out to WALL_THICK",
            ));
        }
        if let Some(lot) = placed.iter().position(|lot| meets(&lot.rect, &rect)) {
            return Err(fault(field, format!("stands in lots.{lot}")));
        }
        if let Some(other) = runs.iter().position(|(other, ..)| meets(other, &rect)) {
            return Err(fault(field, format!("overlaps walls.{other}")));
        }
        runs.push((rect, storeys, run.walk));
    }
    for (at, run) in site.walls.iter().enumerate() {
        let tiles = runs[at].0;
        for end in run_ends(run, &tiles) {
            for tile in end {
                let met = placed.iter().any(|lot| within(&lot.rect, tile))
                    || runs
                        .iter()
                        .enumerate()
                        .any(|(other, (rect, ..))| other != at && within(rect, tile));
                if !met {
                    return Err(fault(
                        format!("walls.{at}"),
                        format!(
                            "ends at ({}, {}) on nothing: a run ends at a tower, a gatehouse or another run",
                            tile.0, tile.1
                        ),
                    ));
                }
            }
        }
    }

    for (at, ground) in site.grounds.iter().enumerate() {
        let field = format!("grounds.{at}");
        let kind = GroundKind::try_from(ground.kind)
            .ok()
            .filter(|kind| *kind != GroundKind::Unspecified)
            .ok_or_else(|| fault(format!("{field}.kind"), "is not a ground"))?;
        if ground.x < 0 || ground.y < 0 || ground.w < 1 || ground.d < 1 {
            return Err(fault(field, "is not a rectangle on the site"));
        }
        if ground.x + ground.w > width || ground.y + ground.d > depth {
            return Err(fault(field, "runs past the site"));
        }
        let rect = [ground.x, ground.y, ground.x + ground.w, ground.y + ground.d];
        for (gate_at, gate) in ground
            .fence
            .iter()
            .flat_map(|fence| fence.gates.iter())
            .enumerate()
        {
            let along = match side(gate.side) {
                Some(LayoutSide::North | LayoutSide::South) => ground.w,
                Some(_) => ground.d,
                None => {
                    return Err(fault(
                        format!("{field}.fence.gates.{gate_at}.side"),
                        "is not a side",
                    ));
                }
            };
            if gate.at < 0 || gate.at >= along {
                return Err(fault(
                    format!("{field}.fence.gates.{gate_at}.at"),
                    format!("is past the {along} tiles of its side"),
                ));
            }
        }
        if let Some(run) = runs.iter().position(|(wall, ..)| meets(wall, &rect)) {
            return Err(fault(field, format!("runs under walls.{run}")));
        }
        let dug = matches!(kind, GroundKind::Pit | GroundKind::Ramp);
        match (dug, ground.depth) {
            (true, None) => {
                return Err(fault(
                    format!("{field}.depth"),
                    "is missing: how many levels down it is dug",
                ));
            }
            (false, Some(_)) => {
                return Err(fault(
                    format!("{field}.depth"),
                    "is a pit's or a ramp's, and this is neither",
                ));
            }
            _ => {}
        }
        if ground.bridge.is_some() && kind != GroundKind::Bridge {
            return Err(fault(
                format!("{field}.bridge"),
                "names a bridge row, and this is no bridge",
            ));
        }
        if dug && let Some(lot) = placed.iter().position(|lot| meets(&lot.rect, &rect)) {
            return Err(fault(
                field,
                format!("is dug under lots.{lot}: nothing stands in a pit"),
            ));
        }
        match (kind, ground.span) {
            (GroundKind::Ramp, None) => {
                return Err(fault(
                    format!("{field}.span"),
                    "is missing: a ramp descends one way",
                ));
            }
            (GroundKind::Ramp, Some(span)) => {
                side(span).ok_or_else(|| fault(format!("{field}.span"), "is not a side"))?;
                if let Some((pool, _)) = water.iter().find(|(_, pool)| meets(pool, &rect)) {
                    return Err(fault(
                        field,
                        format!("is laid on the water of grounds.{pool}"),
                    ));
                }
            }
            (GroundKind::Bridge, None) => {
                return Err(fault(
                    format!("{field}.span"),
                    "is missing: a bridge is crossed one way",
                ));
            }
            (GroundKind::Bridge, Some(span)) => {
                let span =
                    side(span).ok_or_else(|| fault(format!("{field}.span"), "is not a side"))?;
                let dry = (rect[1]..rect[3])
                    .flat_map(|y| (rect[0]..rect[2]).map(move |x| (x, y)))
                    .find(|tile| !wet(*tile));
                if let Some((x, y)) = dry {
                    return Err(fault(
                        field,
                        format!("is over dry ground at ({x}, {y}): a bridge is over water"),
                    ));
                }
                let ends: Vec<(i32, i32)> = match span {
                    LayoutSide::North | LayoutSide::South => (rect[0]..rect[2])
                        .flat_map(|x| [(x, rect[1] - 1), (x, rect[3])])
                        .collect(),
                    _ => (rect[1]..rect[3])
                        .flat_map(|y| [(rect[0] - 1, y), (rect[2], y)])
                        .collect(),
                };
                if let Some((x, y)) = ends.into_iter().find(|tile| !on_site(*tile) || wet(*tile)) {
                    return Err(fault(
                        field,
                        format!("lands at ({x}, {y}), which is no dry ground on the site"),
                    ));
                }
            }
            (GroundKind::Pier, None) => {
                return Err(fault(
                    format!("{field}.span"),
                    "is missing: a pier runs out one way from the land",
                ));
            }
            (GroundKind::Pier, Some(span)) => {
                let span =
                    side(span).ok_or_else(|| fault(format!("{field}.span"), "is not a side"))?;
                let dry = (rect[1]..rect[3])
                    .flat_map(|y| (rect[0]..rect[2]).map(move |x| (x, y)))
                    .find(|tile| !wet(*tile));
                if let Some((x, y)) = dry {
                    return Err(fault(
                        field,
                        format!("is over dry ground at ({x}, {y}): a pier stands over water"),
                    ));
                }
                let land: Vec<(i32, i32)> = match span {
                    LayoutSide::North => (rect[0]..rect[2]).map(|x| (x, rect[1] - 1)).collect(),
                    LayoutSide::South => (rect[0]..rect[2]).map(|x| (x, rect[3])).collect(),
                    LayoutSide::East => (rect[1]..rect[3]).map(|y| (rect[0] - 1, y)).collect(),
                    _ => (rect[1]..rect[3]).map(|y| (rect[2], y)).collect(),
                };
                if let Some((x, y)) = land.into_iter().find(|tile| !on_site(*tile) || wet(*tile)) {
                    return Err(fault(
                        field,
                        format!(
                            "runs out from ({x}, {y}), which is no dry ground on the site: a pier is reached from the land or a quay"
                        ),
                    ));
                }
            }
            (_, Some(_)) => {
                return Err(fault(
                    format!("{field}.span"),
                    "is a bridge's, a pier's or a ramp's, and this is none of them",
                ));
            }
            (GroundKind::Water, None) => {}
            (_, None) => {
                if let Some((pool, _)) = water.iter().find(|(_, pool)| meets(pool, &rect)) {
                    return Err(fault(
                        field,
                        format!("is laid on the water of grounds.{pool}"),
                    ));
                }
                let edge = (rect[0]..rect[2])
                    .flat_map(|x| [(x, rect[1] - 1), (x, rect[3])])
                    .chain((rect[1]..rect[3]).flat_map(|y| [(rect[0] - 1, y), (rect[2], y)]));
                if kind == GroundKind::Quay && !edge.into_iter().any(wet) {
                    return Err(fault(
                        field,
                        "borders no water: a quay is laid along the water's edge",
                    ));
                }
            }
        }
    }

    for (at, gate) in site.gates.iter().enumerate() {
        let field = format!("gates.{at}");
        if gate.w.min(gate.d) != 1 {
            return Err(fault(
                field,
                "is not one tile thick: a door is hung across a way",
            ));
        }
        let corners = [(gate.x, gate.y), (gate.x + gate.w - 1, gate.y + gate.d - 1)];
        if let Some((x, y)) = corners.into_iter().find(|tile| !on_site(*tile)) {
            return Err(fault(field, format!("reaches ({x}, {y}), off the site")));
        }
        if gate.opens_for.is_empty() {
            return Err(fault(
                format!("{field}.opens_for"),
                "is empty: a door opens for someone",
            ));
        }
    }

    for (at, lot) in placed.iter().enumerate() {
        for (other_at, other) in placed.iter().enumerate().skip(at + 1) {
            if !abut(&lot.rect, &other.rect) {
                continue;
            }
            match (&site.lots[at].terrace, &site.lots[other_at].terrace) {
                (Some(one), Some(two)) if one == two => {}
                _ => {
                    return Err(fault(
                        format!("lots.{other_at}"),
                        format!(
                            "stands wall to wall with lots.{at}, and the two are of no one terrace"
                        ),
                    ));
                }
            }
        }
    }
    let terraces: BTreeSet<&str> = site
        .lots
        .iter()
        .filter_map(|lot| lot.terrace.as_deref())
        .collect();
    for terrace in terraces {
        let members: Vec<usize> = (0..placed.len())
            .filter(|at| site.lots[*at].terrace.as_deref() == Some(terrace))
            .collect();
        if members.len() < 2 {
            return Err(fault(
                format!("lots.{}.terrace", members[0]),
                format!("'{terrace}' is a terrace of one lot"),
            ));
        }
        let mut reached = vec![members[0]];
        let mut open = vec![members[0]];
        while let Some(here) = open.pop() {
            for &there in &members {
                if !reached.contains(&there) && abut(&placed[here].rect, &placed[there].rect) {
                    reached.push(there);
                    open.push(there);
                }
            }
        }
        if let Some(apart) = members.iter().find(|at| !reached.contains(at)) {
            return Err(fault(
                format!("lots.{apart}.terrace"),
                format!("is '{terrace}', and the lot shares no wall with the rest of it"),
            ));
        }
    }

    for (at, lot) in placed.iter().enumerate() {
        for (opening_at, opening) in lot.layout.openings.iter().enumerate() {
            if !outer(lot.layout, opening) {
                continue;
            }
            let field = format!(
                "lots.{at}: {}'s layout.openings.{opening_at}",
                site.lots[at].building_ref
            );
            let (tile, opens) = lot.site(
                (opening.x, opening.y),
                side(opening.side).unwrap_or(LayoutSide::South),
            );
            let out = beyond(tile, opens);
            if let Some(other) = placed
                .iter()
                .enumerate()
                .position(|(other_at, other)| other_at != at && within(&other.rect, out))
            {
                return Err(fault(
                    field,
                    format!("is a gap in the wall it shares with lots.{other}"),
                ));
            }
            if !walked(opening.gap) {
                continue;
            }
            let wall = runs.iter().position(|(rect, ..)| within(rect, out));
            if opening.storey == 0 {
                if let Some(run) = wall {
                    return Err(fault(field, format!("opens into walls.{run}")));
                }
                if sunk(out) {
                    return Err(fault(field, "opens onto the water"));
                }
            } else if opening.onto_dock == Some(true) {
                // Onto a dock tower's cars and gangway, which are no wall's.
                continue;
            } else if opening.onto_walk != Some(true) {
                return Err(fault(field, "opens onto air: it is no door onto_walk"));
            } else if !wall.is_some_and(|run| runs[run].2 && runs[run].1 == opening.storey) {
                return Err(fault(
                    field,
                    format!(
                        "opens on storey {} onto no wall walk at that height",
                        opening.storey
                    ),
                ));
            }
        }
    }

    for (at, terrace) in site.terraces.iter().enumerate() {
        let field = format!("terraces.{at}");
        if terrace.x < 0 || terrace.y < 0 || terrace.w < 1 || terrace.d < 1 {
            return Err(fault(field, "is not a rectangle on the site"));
        }
        if terrace.x + terrace.w > width || terrace.y + terrace.d > depth {
            return Err(fault(field, "runs past the site"));
        }
    }

    for (at, prop) in site.props.iter().enumerate() {
        let field = format!("props.{at}");
        if !bare(&prop.piece) {
            return Err(fault(
                format!("{field}.piece"),
                "is not a bare lowercase name",
            ));
        }
        let on = |n: f32, most: i32| n.is_finite() && (0.0..=most as f32).contains(&n);
        if !on(prop.x, width) || !on(prop.y, depth) {
            return Err(fault(field, "is off the site"));
        }
        let tile = (prop.x.floor() as i32, prop.y.floor() as i32);
        if prop.z.is_some_and(|z| z < 0.0) {
            // Set down to the water, it stands on the edge between the water
            // and the dry ground it is reached from, as a quay's steps do.
            let across = |a: (i32, i32), b: (i32, i32)| sunk(a) != sunk(b);
            let edge = (prop.x.fract() == 0.0
                && across((prop.x as i32 - 1, tile.1), (prop.x as i32, tile.1)))
                || (prop.y.fract() == 0.0
                    && across((tile.0, prop.y as i32 - 1), (tile.0, prop.y as i32)));
            if !edge {
                return Err(fault(
                    field,
                    "is set down below the ground off the water's edge",
                ));
            }
        } else if sunk(tile) {
            return Err(fault(field, "stands in the water"));
        }
        if let Some(lot) = placed.iter().position(|lot| within(&lot.rect, tile)) {
            return Err(fault(field, format!("stands in lots.{lot}")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::map::v1::{
        GroundArea, GroundProp, LayoutGate, PlacementRegion, RoomPurpose, SettlementLot,
        SettlementPlacement, SettlementTerrace,
    };

    fn room(storey: i32, w: i32, d: i32) -> LayoutRoom {
        LayoutRoom {
            storey,
            purpose: RoomPurpose::Living as i32,
            w,
            d,
            ..Default::default()
        }
    }

    fn gap(storey: i32, x: i32, y: i32, side: LayoutSide, gap: EdgeGap) -> LayoutOpening {
        LayoutOpening {
            storey,
            x,
            y,
            side: side as i32,
            gap: gap as i32,
            onto_walk: None,
            onto_dock: None,
        }
    }

    /// A hut 4 by 3 with its door south and a window north, and a tower 3 by
    /// 4, as deep as a wall is thick, with a door onto a wall walk on its first
    /// storey's east side.
    fn buildings() -> [(&'static str, BuildingLayout); 2] {
        [
            (
                "hut",
                BuildingLayout {
                    rooms: vec![room(0, 4, 3)],
                    openings: vec![
                        gap(0, 1, 0, LayoutSide::South, EdgeGap::Door),
                        gap(0, 2, 2, LayoutSide::North, EdgeGap::Window),
                    ],
                    ..Default::default()
                },
            ),
            (
                "tower",
                BuildingLayout {
                    rooms: vec![room(0, 3, 4), room(1, 3, 4)],
                    openings: vec![
                        gap(0, 1, 0, LayoutSide::South, EdgeGap::Door),
                        LayoutOpening {
                            onto_walk: Some(true),
                            ..gap(1, 2, 1, LayoutSide::East, EdgeGap::Door)
                        },
                    ],
                    ..Default::default()
                },
            ),
        ]
    }

    fn ground(kind: GroundKind, x: i32, y: i32, w: i32, d: i32) -> GroundArea {
        GroundArea {
            kind: kind as i32,
            x,
            y,
            w,
            d,
            ..Default::default()
        }
    }

    fn lot(id: &str, building: &str, x: i32, y: i32, facing: LayoutSide) -> SettlementLot {
        SettlementLot {
            id: id.into(),
            building_ref: building.into(),
            x,
            y,
            facing: facing as i32,
            terrace: None,
            for_sale: None,
        }
    }

    /// Two towers on a wall a storey high, the second turned to face north so
    /// its walk door opens west onto the run between them; two huts in a
    /// terrace behind; a river across the south with a bridge over it.
    fn town() -> SettlementLayout {
        let mut terraced = [
            lot("a", "hut", 5, 9, LayoutSide::South),
            lot("b", "hut", 9, 9, LayoutSide::South),
        ];
        for one in &mut terraced {
            one.terrace = Some("row".into());
        }
        SettlementLayout {
            placement: Some(SettlementPlacement {
                mode: PlacementMode::Fixed as i32,
                x: -3,
                y: 7,
                region: None,
            }),
            width: 20,
            depth: 12,
            lots: [
                vec![
                    lot("west", "tower", 2, 4, LayoutSide::South),
                    lot("east", "tower", 12, 4, LayoutSide::North),
                ],
                terraced.to_vec(),
            ]
            .concat(),
            walls: vec![WallRun {
                x0: 5,
                y0: 7,
                x1: 12,
                y1: 7,
                walk: true,
                ..Default::default()
            }],
            wall_storeys: Some(1),
            grounds: vec![
                ground(GroundKind::Lane, 0, 0, 20, 1),
                ground(GroundKind::Water, 0, 1, 20, 2),
                GroundArea {
                    span: Some(LayoutSide::North as i32),
                    ..ground(GroundKind::Bridge, 8, 1, 2, 2)
                },
            ],
            props: vec![GroundProp {
                piece: "well".into(),
                x: 15.5,
                y: 9.5,
                z: None,
            }],
            gates: Vec::new(),
            terraces: Vec::new(),
            sold_at: None,
        }
    }

    fn check(site: &SettlementLayout) -> Result<(), SiteFault> {
        let known = buildings();
        check_site(site, |slug| {
            known
                .iter()
                .find(|(name, _)| *name == slug)
                .map(|(_, layout)| layout)
        })
    }

    /// The field a broken copy of [`town`] is faulted at.
    fn faulted(change: impl FnOnce(&mut SettlementLayout)) -> String {
        let mut site = town();
        change(&mut site);
        match check(&site) {
            Ok(()) => panic!("a broken town passed"),
            Err(fault) => format!("{}: {}", fault.field, fault.why),
        }
    }

    #[test]
    fn a_walled_town_on_a_river_passes() {
        check(&town()).unwrap_or_else(|fault| panic!("{fault}"));
    }

    #[test]
    fn a_wall_is_closed_inside_the_site_and_clear_of_what_stands() {
        let past = faulted(|site| site.walls[0].y0 = 0);
        assert!(past.starts_with("walls.0"), "{past}");
        let crooked = faulted(|site| site.walls[0].y1 = 8);
        assert!(crooked.contains("one grid line"), "{crooked}");
        let open = faulted(|site| site.walls[0].x1 = 11);
        assert!(open.contains("on nothing"), "{open}");
        let through = faulted(|site| site.walls[0].x0 = 4);
        assert!(through.contains("stands in lots.0"), "{through}");
        let low = faulted(|site| {
            site.wall_storeys = None;
        });
        assert!(low.contains("has no height"), "{low}");
        let under = faulted(|site| site.grounds.push(ground(GroundKind::Street, 6, 6, 2, 1)));
        assert!(under.contains("runs under walls.0"), "{under}");
    }

    #[test]
    fn a_door_off_the_ground_opens_onto_a_walk_at_its_height() {
        let tall = faulted(|site| site.walls[0].storeys = Some(2));
        assert!(tall.contains("no wall walk"), "{tall}");
        let bare = faulted(|site| site.walls[0].walk = false);
        assert!(bare.contains("no wall walk"), "{bare}");
        let unturned = faulted(|site| site.lots[1].facing = LayoutSide::South as i32);
        assert!(unturned.contains("lots.1"), "{unturned}");
        let walled = faulted(|site| {
            site.lots.truncate(3);
            site.lots[2].terrace = None;
            site.lots[2].y = 8;
        });
        assert!(walled.contains("opens into walls.0"), "{walled}");
    }

    #[test]
    fn a_terrace_is_lots_wall_to_wall_and_nothing_opens_between() {
        let alone = faulted(|site| site.lots[3].terrace = None);
        assert!(alone.contains("no one terrace"), "{alone}");
        let apart = faulted(|site| site.lots[3].x = 14);
        assert!(
            apart.contains("terrace of one") || apart.contains("shares no wall"),
            "{apart}"
        );
        let one = faulted(|site| {
            site.lots[3].x = 15;
            site.lots[3].terrace = Some("other".into());
        });
        assert!(one.contains("terrace of one"), "{one}");
        let mut windowed = town();
        windowed.lots[3].x = 8;
        windowed.lots[3].y = 11 - 3;
        let lean = buildings();
        let mut hut = lean[0].1.clone();
        hut.openings
            .push(gap(0, 3, 1, LayoutSide::East, EdgeGap::Window));
        let fault = check_site(&windowed, |slug| match slug {
            "hut" => Some(&hut),
            _ => None,
        });
        assert!(fault.is_err(), "two huts in one place");
        let mut side_by_side = town();
        side_by_side.lots.truncate(2);
        side_by_side
            .lots
            .push(lot("a", "hut", 5, 9, LayoutSide::South));
        side_by_side
            .lots
            .push(lot("b", "hut", 9, 9, LayoutSide::South));
        for one in side_by_side.lots.iter_mut().skip(2) {
            one.terrace = Some("row".into());
        }
        let tower = &lean[1].1;
        let fault = check_site(&side_by_side, |slug| match slug {
            "hut" => Some(&hut),
            "tower" => Some(tower),
            _ => None,
        })
        .expect_err("a window in a party wall");
        assert!(fault.why.contains("shares with lots.3"), "{fault}");
    }

    #[test]
    fn a_terrace_is_held_on_the_site() {
        let terrace = |x, w| SettlementTerrace {
            x,
            y: 0,
            w,
            d: 12,
            level: 2,
        };
        let past = faulted(|site| site.terraces.push(terrace(10, 11)));
        assert!(past.contains("runs past the site"), "{past}");
        let none = faulted(|site| site.terraces.push(terrace(-1, 4)));
        assert!(none.contains("not a rectangle"), "{none}");
        check(&{
            let mut site = town();
            site.terraces.push(terrace(0, 20));
            site
        })
        .expect("a terrace over the whole site");
    }

    #[test]
    fn a_great_door_is_hung_across_a_way_for_someone() {
        let gate = |w, d, opens_for: &str| LayoutGate {
            x: 16,
            y: 10,
            w,
            d,
            opens_for: opens_for.to_string(),
            ..Default::default()
        };
        let thick = faulted(|site| site.gates.push(gate(2, 2, "rareicon")));
        assert!(thick.contains("one tile thick"), "{thick}");
        let off = faulted(|site| site.gates.push(gate(9, 1, "rareicon")));
        assert!(off.contains("off the site"), "{off}");
        let anyone = faulted(|site| site.gates.push(gate(3, 1, "")));
        assert!(anyone.contains("opens for someone"), "{anyone}");
        check(&{
            let mut site = town();
            site.gates.push(gate(3, 1, "rareicon"));
            site
        })
        .expect("a door across a way");
    }

    #[test]
    fn a_pit_is_dug_a_depth_and_a_ramp_goes_one_way_down() {
        let pit = |site: &mut SettlementLayout, kind: GroundKind| {
            site.grounds.push(ground(kind, 18, 10, 2, 2));
            site.grounds.len() - 1
        };
        let shallow = faulted(|site| {
            pit(site, GroundKind::Pit);
        });
        assert!(shallow.contains("depth: is missing"), "{shallow}");
        let dug_lane = faulted(|site| {
            let at = pit(site, GroundKind::Lane);
            site.grounds[at].depth = Some(1);
        });
        assert!(dug_lane.contains("neither"), "{dug_lane}");
        let unspanned = faulted(|site| {
            let at = pit(site, GroundKind::Ramp);
            site.grounds[at].depth = Some(1);
        });
        assert!(unspanned.contains("descends one way"), "{unspanned}");
        let built_over = faulted(|site| {
            site.grounds.push(GroundArea {
                depth: Some(1),
                ..ground(GroundKind::Pit, 2, 4, 2, 2)
            });
        });
        assert!(built_over.contains("dug under lots.0"), "{built_over}");
    }

    #[test]
    fn only_a_bridge_stands_on_the_water() {
        let dry = faulted(|site| site.grounds[2].y = 2);
        assert!(dry.contains("over dry ground"), "{dry}");
        let short = faulted(|site| site.grounds[2].d = 1);
        assert!(short.contains("no dry ground"), "{short}");
        let unspanned = faulted(|site| site.grounds[2].span = None);
        assert!(unspanned.contains("grounds.2.span"), "{unspanned}");
        let spanned = faulted(|site| site.grounds[0].span = Some(LayoutSide::East as i32));
        assert!(spanned.contains("none of them"), "{spanned}");
        let drawn = faulted(|site| site.grounds[0].bridge = Some("drawbridge".into()));
        assert!(drawn.contains("grounds.0.bridge"), "{drawn}");
        let wet_lane = faulted(|site| site.grounds.push(ground(GroundKind::Lane, 4, 2, 2, 2)));
        assert!(wet_lane.contains("water of grounds.1"), "{wet_lane}");
        let wet_lot = faulted(|site| site.lots[2].y = 2);
        assert!(wet_lot.contains("water"), "{wet_lot}");
        let wet_prop = faulted(|site| site.props[0].y = 1.5);
        assert!(wet_prop.contains("in the water"), "{wet_prop}");
        let housed_prop = faulted(|site| {
            site.props[0].x = site.lots[0].x as f32 + 0.5;
            site.props[0].y = site.lots[0].y as f32 + 0.5;
        });
        assert!(housed_prop.contains("stands in lots.0"), "{housed_prop}");
        let mut on_bridge = town();
        on_bridge.props[0].x = 8.5;
        on_bridge.props[0].y = 1.5;
        check(&on_bridge).unwrap_or_else(|fault| panic!("{fault}"));
    }

    /// [`town`] with a quay along the river's south bank and a pier run out
    /// from it over the water.
    fn harbour() -> SettlementLayout {
        let mut site = town();
        site.grounds.push(ground(GroundKind::Quay, 14, 3, 6, 1));
        site.grounds.push(GroundArea {
            span: Some(LayoutSide::South as i32),
            ..ground(GroundKind::Pier, 16, 2, 2, 1)
        });
        site
    }

    fn harbour_faulted(change: impl FnOnce(&mut SettlementLayout)) -> String {
        let mut site = harbour();
        change(&mut site);
        match check(&site) {
            Ok(()) => panic!("a broken harbour passed"),
            Err(fault) => format!("{}: {}", fault.field, fault.why),
        }
    }

    #[test]
    fn a_quay_lies_along_the_water_and_a_pier_runs_out_over_it() {
        check(&harbour()).unwrap_or_else(|fault| panic!("{fault}"));
        let mut barge = harbour();
        barge.props.push(GroundProp {
            piece: "crate".into(),
            x: 16.5,
            y: 2.5,
            z: None,
        });
        check(&barge).unwrap_or_else(|fault| panic!("a crate on the pier: {fault}"));
        let steps = |y: f32| GroundProp {
            piece: "quay_steps_s".into(),
            x: 15.5,
            y,
            z: Some(-1.5),
        };
        let mut landing = harbour();
        landing.props.push(steps(3.0));
        check(&landing).unwrap_or_else(|fault| panic!("steps down the quay: {fault}"));
        let inland = harbour_faulted(|site| site.props.push(steps(3.5)));
        assert!(inland.contains("off the water's edge"), "{inland}");

        let ashore = harbour_faulted(|site| site.grounds[4].y = 3);
        assert!(ashore.starts_with("grounds.4"), "{ashore}");
        assert!(ashore.contains("a pier stands over water"), "{ashore}");
        let adrift = harbour_faulted(|site| site.grounds[4].span = Some(LayoutSide::North as i32));
        assert!(
            adrift.contains("reached from the land or a quay"),
            "{adrift}"
        );
        let unspanned = harbour_faulted(|site| site.grounds[4].span = None);
        assert!(unspanned.contains("grounds.4.span"), "{unspanned}");

        let inland = harbour_faulted(|site| site.grounds[3].y = 10);
        assert!(inland.starts_with("grounds.3"), "{inland}");
        assert!(inland.contains("borders no water"), "{inland}");
        let afloat = harbour_faulted(|site| site.grounds[3].y = 2);
        assert!(afloat.contains("water of grounds.1"), "{afloat}");
        let spanned = harbour_faulted(|site| site.grounds[3].span = Some(LayoutSide::East as i32));
        assert!(spanned.contains("none of them"), "{spanned}");
    }

    #[test]
    fn a_generated_place_carries_its_region_and_a_fixed_one_does_not() {
        let unkeyed = faulted(|site| {
            if let Some(placement) = site.placement.as_mut() {
                placement.mode = PlacementMode::Generated as i32;
            }
        });
        assert!(unkeyed.starts_with("placement.region"), "{unkeyed}");
        let keyed = faulted(|site| {
            if let Some(placement) = site.placement.as_mut() {
                placement.region = Some(PlacementRegion { x: 1, y: -2 });
            }
        });
        assert!(keyed.starts_with("placement.region"), "{keyed}");
        let mut generated = town();
        if let Some(placement) = generated.placement.as_mut() {
            placement.mode = PlacementMode::Generated as i32;
            placement.region = Some(PlacementRegion { x: 1, y: -2 });
        }
        check(&generated).unwrap_or_else(|fault| panic!("{fault}"));
    }

    #[test]
    fn a_turned_plan_keeps_its_tiles_inside_its_footprint() {
        let size = (5, 3);
        for facing in TURN {
            let (w, d) = turned_size(size, facing);
            let mut seen = BTreeSet::new();
            for y in 0..size.1 {
                for x in 0..size.0 {
                    let (tx, ty) = turned_tile((x, y), size, facing);
                    assert!((0..w).contains(&tx) && (0..d).contains(&ty), "{facing:?}");
                    seen.insert((tx, ty));
                }
            }
            assert_eq!(seen.len(), 15, "{facing:?} folds two tiles onto one");
        }
    }

    #[test]
    fn a_turned_door_opens_where_its_lot_faces() {
        for facing in TURN {
            assert_eq!(turned_side(LayoutSide::South, facing), facing);
        }
        // A door on the plan's south-west tile, turned east, is on the east
        // side's southmost tile: a quarter turn counter-clockwise.
        let (tile, side) = (
            turned_tile((0, 0), (4, 2), LayoutSide::East),
            turned_side(LayoutSide::South, LayoutSide::East),
        );
        assert_eq!((tile, side), ((1, 0), LayoutSide::East));
    }
}
