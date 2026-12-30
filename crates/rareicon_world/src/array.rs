//! Where an army stands: squads in a line across the way it faces, in each squad
//! two ranks, every soldier on a place of its own, and generals behind the
//! squads they lead. A war's muster, an order and the side nobody commands all
//! stand their soldiers by this one rule, and a client showing where an order
//! lands asks it too.

use bevy_math::{IVec2, Vec2};

use crate::chunk::{TILE_SIZE, world_to_tile};
use crate::height::{face_at, height, walkable};
use crate::line::drawn_in;
use crate::squad::SCOUTS;

/// How an army on the march keeps together, as docs/battledb's march row says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marching {
    /// World pixels a second its point walks.
    pub pace: f32,
    /// The share of its bodies near their places it waits for.
    pub ready: f32,
    /// Seconds it waits on them before it sends every body straight on.
    pub waits: f32,
    /// World pixels from its place a body counts as at it.
    pub near: f32,
    /// World pixels under which a march goes straight.
    pub shortest: f32,
    /// Marches a banner holds after the one it is on.
    pub queue: usize,
}

/// The march row, read once.
pub fn marching() -> Marching {
    static MARCHING: once_cell::race::OnceBox<Marching> = once_cell::race::OnceBox::new();
    *MARCHING.get_or_init(|| {
        let row = crate::stance::battles()
            .march
            .as_ref()
            .expect("docs/battledb has no march row");
        Box::new(Marching {
            pace: row.pace * crate::sheet::WALK_SPEED,
            ready: row.ready,
            waits: row.waits,
            near: row.near as f32,
            shortest: row.shortest as f32,
            queue: row.queue as usize,
        })
    })
}

/// How a wedge stands its squads, as docs/battledb's wedge row says, in world
/// pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wedging {
    /// Between two squads' middles across the way it faces.
    pub across: f32,
    /// How far each squad stands behind the one nearer the middle.
    pub back: f32,
}

/// The wedge row, read once.
pub fn wedging() -> Wedging {
    static WEDGING: once_cell::race::OnceBox<Wedging> = once_cell::race::OnceBox::new();
    *WEDGING.get_or_init(|| {
        let row = crate::stance::battles()
            .wedge
            .as_ref()
            .expect("docs/battledb has no wedge row");
        Box::new(Wedging {
            across: row.across as f32,
            back: row.back as f32,
        })
    })
}

/// How a line stands its squads, as docs/battledb's line row says, in world
/// pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lining {
    /// Between two squads' middles across the way it faces.
    pub across: f32,
}

/// The line row, read once.
pub fn lining() -> Lining {
    static LINING: once_cell::race::OnceBox<Lining> = once_cell::race::OnceBox::new();
    *LINING.get_or_init(|| {
        let row = crate::stance::battles()
            .line
            .as_ref()
            .expect("docs/battledb has no line row");
        Box::new(Lining {
            across: row.across as f32,
        })
    })
}

/// How a column stands its squads, as docs/battledb's column row says, in
/// world pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Columning {
    /// From one squad's point to the next one behind it.
    pub along: f32,
}

/// The column row, read once.
pub fn columning() -> Columning {
    static COLUMNING: once_cell::race::OnceBox<Columning> = once_cell::race::OnceBox::new();
    *COLUMNING.get_or_init(|| {
        let row = crate::stance::battles()
            .column
            .as_ref()
            .expect("docs/battledb has no column row");
        Box::new(Columning {
            along: row.along as f32,
        })
    })
}

/// How a squad stands its soldiers, as docs/battledb's drill row says, in
/// world pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drilled {
    /// Between two soldiers side by side in a rank.
    pub file: f32,
    /// From the front rank to the rear one.
    pub depth: f32,
}

/// The drill row, read once.
pub fn drilled() -> Drilled {
    static DRILLED: once_cell::race::OnceBox<Drilled> = once_cell::race::OnceBox::new();
    *DRILLED.get_or_init(|| {
        let row = crate::stance::battles()
            .drill
            .as_ref()
            .expect("docs/battledb has no drill row");
        Box::new(Drilled {
            file: row.file as f32,
            depth: row.depth as f32,
        })
    })
}

/// What a war's side sees, as docs/battledb's sight row says, in world pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sighting {
    /// How far a soldier sees.
    pub reach: f32,
    /// How much further a body already seen is kept in sight.
    pub slack: f32,
}

/// The sight row, read once.
pub fn sighting() -> Sighting {
    static SIGHTING: once_cell::race::OnceBox<Sighting> = once_cell::race::OnceBox::new();
    *SIGHTING.get_or_init(|| {
        let row = crate::stance::battles()
            .sight
            .as_ref()
            .expect("docs/battledb has no sight row");
        Box::new(Sighting {
            reach: row.reach as f32,
            slack: row.slack as f32,
        })
    })
}

/// Sides a war is fought between.
pub const SIDES: u8 = 2;

/// How a side is raised, as docs/battledb's army row says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Army {
    /// Squads a side raises.
    pub squads: u8,
    /// Generals a side has, who share its squads out evenly.
    pub generals: u8,
}

/// The army row, read once.
pub fn army() -> Army {
    static ARMY: once_cell::race::OnceBox<Army> = once_cell::race::OnceBox::new();
    *ARMY.get_or_init(|| {
        let row = crate::stance::battles()
            .army
            .as_ref()
            .expect("docs/battledb has no army row");
        let byte = |count: u32| u8::try_from(count).expect("the army row is checked to a byte");
        Box::new(Army {
            squads: byte(row.squads),
            generals: byte(row.generals),
        })
    })
}

/// A side's outriders, as docs/battledb's outrider row says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outriding {
    /// How many of a side's squads ride out, counted from its last.
    pub squads: u8,
    /// World pixels an outrider sees.
    pub reach: f32,
    /// World pixels a second an outrider walks.
    pub walk: f32,
    /// An outrider's health as a share of a soldier's.
    pub health: f32,
    /// Seconds between two reports of one sighting that grows.
    pub tells_every: f32,
    /// Seconds a report stays on its commander's screen.
    pub heard_for: f32,
    /// Outriders to each foe in sight before they take a fight of their own.
    pub outnumbers: f32,
    /// The share of their health more than one foe are down to, at most, to
    /// count as weakened.
    pub weakened: f32,
    /// Seconds after a blow an outrider that cannot get away fights back.
    pub struck_for: f32,
}

/// What outriders weigh a fight by.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Odds {
    /// Outriders of the side in it.
    pub ours: u16,
    /// Foes they see.
    pub theirs: u16,
    /// What those foes have left of their health, as a share of all of it.
    pub left: f32,
}

impl Outriding {
    /// Whether outriders take a fight at `odds`. They never start one: an
    /// outrider `cornered`, struck and unable to get away, fights back, and
    /// otherwise they keep riding unless they clearly outnumber a lone foe
    /// or a weakened few.
    pub fn takes_fight(&self, odds: Odds, cornered: bool) -> bool {
        cornered
            || (odds.theirs > 0
                && f32::from(odds.ours) >= self.outnumbers * f32::from(odds.theirs)
                && (odds.theirs == 1 || odds.left <= self.weakened))
    }
}

/// The outrider row, read once.
pub fn outriding() -> Outriding {
    static OUTRIDING: once_cell::race::OnceBox<Outriding> = once_cell::race::OnceBox::new();
    *OUTRIDING.get_or_init(|| {
        let row = crate::stance::battles()
            .outrider
            .as_ref()
            .expect("docs/battledb has no outrider row");
        Box::new(Outriding {
            squads: u8::try_from(row.squads)
                .unwrap_or(0)
                .min(squads().saturating_sub(1)),
            reach: row.reach as f32,
            walk: row.pace * crate::sheet::WALK_SPEED,
            health: row.health,
            tells_every: row.tells_every,
            heard_for: row.heard_for,
            outnumbers: row.outnumbers,
            weakened: row.weakened,
            struck_for: row.struck_for,
        })
    })
}

/// Whether a side's squad `number` rides out: one of its last
/// [`Outriding::squads`], never a general.
pub fn rides_out(number: u8) -> bool {
    number < squads() && number >= squads() - outriding().squads
}

/// World pixels a body of squad `number` sees by day in the open.
pub fn reach_of(number: u8) -> f32 {
    match rides_out(number) {
        true => outriding().reach,
        false => sighting().reach,
    }
}

/// World pixels the furthest-sighted of a side sees by day in the open.
pub fn furthest_reach() -> f32 {
    sighting().reach.max(outriding().reach)
}

/// Squads a side raises.
pub fn squads() -> u8 {
    army().squads
}

/// Generals a side has.
pub fn generals() -> u8 {
    army().generals
}

fn led() -> u8 {
    squads() / generals()
}

/// Which general leads `squad`.
pub fn general_of(squad: u8) -> u8 {
    squad / led()
}

/// The squads `general` leads.
pub fn led_by(general: u8) -> impl Iterator<Item = u8> {
    general * led()..(general + 1) * led()
}

/// The squad number a general answers to: a general is a squad of one to
/// whoever fights them, past the squads an order can name.
pub fn number_of(general: u8) -> u8 {
    squads() + general
}

/// Which general `number` is, if it is one.
pub fn general_numbered(number: u8) -> Option<u8> {
    (squads()..squads() + generals())
        .contains(&number)
        .then(|| number - squads())
}

/// World pixels a general stands behind the middle of their squads' line.
const BEHIND: f32 = 64.0;

/// Where a general stands, whose squads' points middle on `line`.
pub fn behind(line: Vec2, facing: Vec2) -> Vec2 {
    line - facing * BEHIND
}

/// World pixels from one squad's point to the point of the squad it fights. A
/// body settles up to `line::HOLDS_STATION` short of its place, so at 18 two front
/// ranks stopped a pace out of reach of each other and stood there all fight.
pub const MEET: f32 = 12.0;

/// Where a squad with its point at `here` puts it to fight one at `there`, and
/// the way it then faces: `both`, if that one is coming to it too, halves the
/// ground between them, or each overruns the place the other left.
pub fn meeting(here: Vec2, there: Vec2, both: bool, otherwise: Vec2) -> (Vec2, Vec2) {
    let way = (there - here).normalize_or(otherwise);
    let point = match both {
        true => (here + there) / 2.0 - way * MEET / 2.0,
        false => there - way * MEET,
    };
    (point, way)
}

/// Where the `nth` of `count` squads coming at one foe at `there` stands, and the
/// way it faces, from where one alone would put its point coming along `way`.
/// The first meets it head on, the next two take its flanks and the fourth its
/// back, each facing in: side by side, most of a squad stood out of reach of a
/// foe one squad wide. Any more stand beside the first.
pub fn pressing(there: Vec2, point: Vec2, way: Vec2, nth: usize, count: usize) -> (Vec2, Vec2) {
    let side = way.perp();
    let Drilled { file, depth } = drilled();
    // A flank's point is past the foe's outer file and a back's past its rear
    // rank, each by as much as two squads meeting stand apart; past the four
    // that surround it, the rest stand three files apart.
    match nth {
        0 => (point, way),
        1 => (there + side * (file + MEET), -side),
        2 => (there - side * (file + MEET), side),
        3 => (there + way * (depth + MEET), -way),
        _ => {
            let along = (nth - 3) as f32 - (count.saturating_sub(3) as f32 - 1.0) / 2.0;
            (point + side * along * file * 3.0, way)
        }
    }
}

/// Where the `nth` of `count` squads guarding a general at `general` has its
/// point: as far ahead of them as a general stands behind their own squads, so a
/// general who stands behind their guard does not walk it forward.
pub fn guarding(general: Vec2, facing: Vec2, nth: usize, count: usize) -> Vec2 {
    across(Shape::Line, general + facing * BEHIND, facing, nth, count)
}

/// How a march stands its squads.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    /// Side by side across the way it faces: the widest front, to fight.
    #[default]
    Line,
    /// One behind another along it: a squad's front, to go through a gap.
    Column,
    /// Across it with the middle leading and the flanks drawn back.
    Wedge,
}

impl Shape {
    /// The one after, for a key that goes round them.
    pub fn next(self) -> Shape {
        match self {
            Shape::Line => Shape::Column,
            Shape::Column => Shape::Wedge,
            Shape::Wedge => Shape::Line,
        }
    }

    /// World pixels between two squads' middles across its front.
    fn spacing(self) -> f32 {
        match self {
            Shape::Line => lining().across,
            Shape::Column => 0.0,
            Shape::Wedge => wedging().across,
        }
    }
}

/// A soldier's place in its squad, along its line and back from it. The rear
/// rank stands in the front rank's gaps: at the isometric angle a soldier
/// straight behind another is half a figure. Rank nought is the squad's point.
fn ranks() -> [Vec2; SCOUTS] {
    let Drilled { file, depth } = drilled();
    [
        Vec2::ZERO,
        Vec2::new(-file, 0.0),
        Vec2::new(file, 0.0),
        Vec2::new(-file / 2.0, depth),
        Vec2::new(file / 2.0, depth),
    ]
}

/// A march shorter than this says nothing about which way to face.
const NO_HEADING: f32 = TILE_SIZE as f32;

/// Tiles out from a place that open ground is looked for.
const NEAR_OPEN: i32 = 12;

/// The way `side` faces when it has nothing else to go on: at the other side.
pub fn faces(side: u8) -> Vec2 {
    if side == 0 { Vec2::X } else { Vec2::NEG_X }
}

/// The way an army at `from` faces once sent to `to`: the way it went, or
/// `otherwise` if it hardly went anywhere.
pub fn facing(from: Vec2, to: Vec2, otherwise: Vec2) -> Vec2 {
    let way = to - from;
    match way.length() > NO_HEADING {
        true => way.normalize(),
        false => otherwise,
    }
}

/// Whether an army with its middle at `army` sent to `to` walks there as one
/// shape: under the march row's `shortest`, each body goes straight.
pub fn walks(army: Vec2, to: Vec2) -> bool {
    army.distance(to) >= marching().shortest
}

/// The way an army with its middle at `army` walks to `to`, and the way it
/// faces once there: as it was `told`, or the way it went. One too short a
/// march to walk turns as it was told from the start.
pub fn headings(army: Vec2, to: Vec2, told: Option<Vec2>, side: u8) -> (Vec2, Vec2) {
    let facing = match (walks(army, to), told) {
        (false, Some(told)) => told,
        _ => facing(army, to, faces(side)),
    };
    (facing, told.unwrap_or(facing))
}

/// Where the `nth` of `count` squads sent to `to` in `shape` has its point,
/// whatever the ground: a client marking an order asks nothing of the ground on
/// a frame. A line is centred on `to`; a column's head stands on it; a wedge is
/// centred on it across, with its foremost squads on it.
pub fn across(shape: Shape, to: Vec2, facing: Vec2, nth: usize, count: usize) -> Vec2 {
    let along = nth as f32 - (count as f32 - 1.0) / 2.0;
    match shape {
        Shape::Line => to + facing.perp() * along * shape.spacing(),
        Shape::Column => to - facing * nth as f32 * columning().along,
        Shape::Wedge => {
            let tip = if count.is_multiple_of(2) { 0.5 } else { 0.0 };
            let back = (along.abs() - tip) * wedging().back;
            to + facing.perp() * along * shape.spacing() - facing * back
        }
    }
}

/// [`across`] on open ground, or drawn in toward `to`.
pub fn point(shape: Shape, to: Vec2, facing: Vec2, nth: usize, count: usize) -> Vec2 {
    drawn_in(to, across(shape, to, facing, nth, count), open)
}

/// Where the soldier of `rank` stands of the `nth` of `count` squads sent to
/// `to` in `shape`, on open ground or drawn in toward its squad's point.
pub fn place(shape: Shape, to: Vec2, facing: Vec2, nth: usize, count: usize, rank: usize) -> Vec2 {
    of_rank(&places(shape, to, facing, nth, count), rank)
}

/// [`place`] for every rank of a squad.
pub fn places(shape: Shape, to: Vec2, facing: Vec2, nth: usize, count: usize) -> [Vec2; SCOUTS] {
    stands(point(shape, to, facing, nth, count), facing)
}

/// The place of `rank` among a squad's `places`: one past the last has the last.
pub fn of_rank(places: &[Vec2; SCOUTS], rank: usize) -> Vec2 {
    places[rank.min(SCOUTS - 1)]
}

/// Where `rank` stands of a squad with its point at `point`, whatever the ground.
pub fn slot(point: Vec2, facing: Vec2, rank: usize) -> Vec2 {
    let slot = ranks()[rank.min(SCOUTS - 1)];
    point + facing.perp() * slot.x - facing * slot.y
}

/// Where `rank` stands of a squad with its point at `point`, on open ground or
/// drawn in toward it.
pub fn stand(point: Vec2, facing: Vec2, rank: usize) -> Vec2 {
    of_rank(&stands(point, facing), rank)
}

/// [`stand`] for every rank of a squad.
pub fn stands(point: Vec2, facing: Vec2) -> [Vec2; SCOUTS] {
    let level = |at: Vec2| height(world_to_tile(at));
    spaced(point, facing, open, level)
}

/// Where each rank of a squad with its point at `point` stands: its own slot,
/// or the nearest turn or draw toward the point that is open and clear of
/// the ranks placed before it, on the point's level where one is. Drawn in
/// alone, a squad against rock put its soldiers on one another's feet, each
/// walking at its place while the crowd pushed it off.
fn spaced(
    point: Vec2,
    facing: Vec2,
    open: impl Fn(Vec2) -> bool + Copy,
    level: impl Fn(Vec2) -> i32,
) -> [Vec2; SCOUTS] {
    let mut placed = [point; SCOUTS];
    let on_level = |at: &Vec2| level(*at) == level(point);
    for rank in 0..SCOUTS {
        let off = slot(point, facing, rank) - point;
        let clear = |at: Vec2| {
            placed[..rank]
                .iter()
                .all(|other| other.distance(at) >= SPACED)
        };
        let tried = || {
            SHARES.iter().flat_map(move |share| {
                TURNS
                    .iter()
                    .map(move |turn| point + Vec2::from_angle(*turn).rotate(off) * *share)
            })
        };
        let reached = |at: &Vec2| clear(*at) && drawn_in(point, *at, open).distance(*at) < 0.01;
        placed[rank] = tried()
            .find(|at| on_level(at) && reached(at))
            .or_else(|| tried().find(reached))
            .unwrap_or_else(|| drawn_in(point, point + off, open));
    }
    placed
}

/// Pixels a squad's soldiers are stood apart at the least: the crowd's own
/// spacing, so no two are pushed off their places by each other.
const SPACED: f32 = 9.0;

/// How far out along its offset a rank is tried, furthest first.
const SHARES: [f32; 3] = [1.0, 0.75, 0.5];

/// Turns tried round a squad's point, least first.
const TURNS: [f32; 8] = {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
    [
        0.0,
        FRAC_PI_4,
        -FRAC_PI_4,
        FRAC_PI_2,
        -FRAC_PI_2,
        3.0 * FRAC_PI_4,
        -3.0 * FRAC_PI_4,
        PI,
    ]
};

/// Where the point of a squad of `count` bodies is, with its middle at `middle`:
/// more of a squad stands in front than behind, and it is the front that meets.
pub fn point_of(middle: Vec2, facing: Vec2, count: usize) -> Vec2 {
    let count = count.clamp(1, SCOUTS);
    let share: Vec2 = ranks()[..count].iter().copied().sum::<Vec2>() / count as f32;
    middle - facing.perp() * share.x + facing * share.y
}

/// `to`, or the nearest ground to it a body can stand on, on the level clicked
/// if any is in reach: every place of an order is measured from here, and from
/// a point in rock all of them are behind it.
pub fn open_near(to: Vec2) -> Vec2 {
    let tile = world_to_tile(to);
    if walkable(tile) {
        return to;
    }
    let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
    let level = level_clicked(tile);
    let mut nearest = None;
    for ring in 1..=NEAR_OPEN {
        let best = (-ring..=ring)
            .flat_map(|x| {
                (-ring..=ring)
                    .filter(move |y| x.abs() == ring || y.abs() == ring)
                    .map(move |y| tile + IVec2::new(x, y))
            })
            .filter(|at| walkable(*at))
            .min_by_key(|at| (height(*at) != level, (*at - tile).length_squared()));
        match best {
            Some(at) if height(at) == level => return middle(at),
            Some(at) => {
                nearest.get_or_insert(at);
            }
            None => {}
        }
    }
    nearest.map_or(to, middle)
}

/// The level a click on `tile` asks for: the upper half of a wall is the
/// ground on top of it.
fn level_clicked(tile: IVec2) -> i32 {
    match face_at(tile) {
        Some(face) if face.below * 2 < face.total => height(tile + IVec2::Y * (face.below + 1)),
        _ => height(tile),
    }
}

/// Each of `squads`, by where it stands, its place in `shape` facing `facing`:
/// in a line a squad stays on its own side of the others, and in a column the
/// one furthest forward leads, so none cross on the way. The answer is in the
/// order they were given.
pub fn dealt(shape: Shape, squads: &[Vec2], facing: Vec2) -> Vec<usize> {
    let (across, sign) = match shape {
        Shape::Line | Shape::Wedge => (facing.perp(), 1.0),
        Shape::Column => (facing, -1.0),
    };
    let mut order: Vec<usize> = (0..squads.len()).collect();
    order.sort_by(|one, other| {
        (squads[*one].dot(across) * sign)
            .total_cmp(&(squads[*other].dot(across) * sign))
            .then(one.cmp(other))
    });
    let mut places = vec![0; squads.len()];
    for (place, squad) in order.into_iter().enumerate() {
        places[squad] = place;
    }
    places
}

/// Share of a line's front that may be rock and the line still walk as one:
/// a stone under a squad only draws it in, but a wall with a gap in it makes
/// every squad past the gap pile onto the one in it.
const CROWDED: f32 = 0.25;

/// The shape a march ordered in `shape` walks in with its point at `at` and
/// `ahead` of it: a line or a wedge with no room for its front goes through as
/// a column, and opens out again once there is room here and ahead.
pub fn walks_as(shape: Shape, at: Vec2, ahead: Vec2, facing: Vec2, count: usize) -> Shape {
    // Ground across a change of level from the middle is ground `point` draws
    // a squad in off, so it is as shut as rock: counted open, three squads of
    // a line through a real pass were dealt one place.
    walks_as_on(shape, at, ahead, facing, count, |middle, at| {
        open(at) && !crate::route::blocked(middle, at, &crate::route::Unknown)
    })
}

fn walks_as_on(
    shape: Shape,
    at: Vec2,
    ahead: Vec2,
    facing: Vec2,
    count: usize,
    open: impl Fn(Vec2, Vec2) -> bool,
) -> Shape {
    let room = |middle: Vec2| {
        let half = (count as f32 - 1.0) / 2.0 * shape.spacing() + drilled().file;
        let steps = (half / (TILE_SIZE as f32 / 2.0)).ceil() as i32;
        let shut = (-steps..=steps)
            .filter(|step| {
                !open(
                    middle,
                    middle + facing.perp() * half * *step as f32 / steps as f32,
                )
            })
            .count();
        shut as f32 <= CROWDED * (2 * steps + 1) as f32
    };
    match shape {
        Shape::Line | Shape::Wedge if count > 1 && !(room(at) && room(ahead)) => Shape::Column,
        _ => shape,
    }
}

fn open(at: Vec2) -> bool {
    walkable(world_to_tile(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A side's squads, for the shapes below: the army row's, held to it.
    const SQUADS: usize = 6;

    #[test]
    fn the_army_row_holds_what_the_constants_did() {
        assert_eq!(
            super::army(),
            Army {
                squads: SQUADS as u8,
                generals: 3
            }
        );
    }

    #[test]
    fn outriders_take_a_fight_only_cornered_or_clearly_on_top() {
        let rule = outriding();
        let enough = |theirs: u16| (rule.outnumbers * f32::from(theirs)).ceil() as u16;
        let odds = |ours, theirs, left| Odds { ours, theirs, left };
        let takes = |odds| rule.takes_fight(odds, false);

        assert!(takes(odds(enough(1), 1, 1.0)), "passed up a lone foe");
        assert!(!takes(odds(enough(1) - 1, 1, 0.1)), "too few on a lone foe");
        assert!(!takes(odds(5, 5, 1.0)), "started an even fight");
        assert!(!takes(odds(5, 0, 0.0)), "fought nobody");

        let few = 3;
        let weak = rule.weakened;
        assert!(
            takes(odds(enough(few), few, weak)),
            "passed up a weakened few"
        );
        assert!(
            !takes(odds(enough(few), few, weak + 0.01)),
            "took on a hale few"
        );
        assert!(
            !takes(odds(enough(few) - 1, few, weak)),
            "too few on a weakened few"
        );

        assert!(
            rule.takes_fight(odds(1, 5, 1.0), true),
            "cornered and never fought back"
        );
    }

    #[test]
    fn the_line_column_and_drill_rows_hold_what_the_constants_did() {
        assert_eq!(lining().across, 112.0);
        assert_eq!(columning().along, 64.0);
        assert_eq!(
            drilled(),
            Drilled {
                file: 24.0,
                depth: 22.0
            }
        );
    }

    #[test]
    fn squads_on_one_foe_take_its_front_flanks_and_back_within_reach() {
        let there = Vec2::new(100.0, 0.0);
        let (point, way) = meeting(Vec2::ZERO, there, false, Vec2::Y);
        let reach = crate::sheet::GUARD_REACH + crate::line::HOLDS_STATION * 2.0;
        let mut ways = Vec::new();
        for nth in 0..4 {
            let (at, facing) = pressing(there, point, way, nth, 4);
            // Its front rank's middle against the foe's nearest soldier.
            let foe_nearest = (0..SCOUTS)
                .map(|rank| stand(there, -way, rank))
                .min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)))
                .unwrap();
            assert!(
                at.distance(foe_nearest) <= reach,
                "squad {nth} at {at} is out of reach"
            );
            assert!(
                facing.dot((there - at).normalize()) > 0.9,
                "squad {nth} faces away"
            );
            ways.push(facing);
        }
        assert!(ways[1].dot(ways[2]) < -0.99, "the flanks face each other");
        assert!(ways[0].dot(ways[3]) < -0.99, "the back faces the front");
    }

    #[test]
    fn a_column_stands_its_squads_one_behind_another_from_its_head() {
        let to = Vec2::new(40.0, -20.0);
        let head = across(Shape::Column, to, Vec2::X, 0, 3);
        let tail = across(Shape::Column, to, Vec2::X, 2, 3);
        assert_eq!(head, to);
        assert_eq!(tail, to - Vec2::X * columning().along * 2.0);
        let at = [
            Vec2::new(-50.0, 0.0),
            Vec2::new(30.0, 9.0),
            Vec2::new(-10.0, -9.0),
        ];
        assert_eq!(
            dealt(Shape::Column, &at, Vec2::X),
            vec![2, 0, 1],
            "the foremost leads"
        );
    }

    #[test]
    fn a_march_walks_under_a_body_s_pace_and_waits_on_some_of_it() {
        let march = marching();
        assert!(march.pace > 0.0 && march.pace < crate::sheet::WALK_SPEED);
        assert!(march.ready > 0.0 && march.ready <= 1.0);
        assert!(
            march.near >= crate::sheet::GUARD_REACH,
            "a body at its place never counted"
        );
    }

    #[test]
    fn every_squad_has_one_general_and_each_general_an_equal_share() {
        let mut led: Vec<u8> = (0..generals()).flat_map(led_by).collect();
        led.sort_unstable();
        assert_eq!(led, (0..squads()).collect::<Vec<u8>>());
        for general in 0..generals() {
            assert_eq!(led_by(general).count(), usize::from(squads() / generals()));
            assert!(led_by(general).all(|squad| general_of(squad) == general));
        }
    }

    #[test]
    fn a_general_answers_to_a_number_no_order_can_name() {
        for general in 0..generals() {
            assert!(number_of(general) >= squads());
            assert_eq!(general_numbered(number_of(general)), Some(general));
        }
        assert_eq!(general_numbered(0), None);
        assert_eq!(general_numbered(number_of(generals())), None);
    }

    #[test]
    fn two_squads_coming_to_each_other_meet_halfway_at_arm_s_length() {
        let (one, other) = (Vec2::new(-100.0, 0.0), Vec2::new(100.0, 0.0));
        let (mine, way) = meeting(one, other, true, Vec2::Y);
        let (theirs, back) = meeting(other, one, true, Vec2::Y);
        assert_eq!(way, -back);
        assert!((mine.distance(theirs) - MEET).abs() < 0.01);
        const { assert!(MEET + crate::line::HOLDS_STATION * 2.0 <= crate::sheet::GUARD_REACH) };
    }

    #[test]
    fn a_squad_comes_up_to_one_that_stands() {
        let there = Vec2::new(100.0, 0.0);
        let (point, way) = meeting(Vec2::ZERO, there, false, Vec2::Y);
        assert_eq!(way, Vec2::X);
        assert!((point.distance(there) - MEET).abs() < 0.01);
    }

    #[test]
    fn squads_on_one_spot_face_the_way_they_did() {
        let (_, way) = meeting(Vec2::ZERO, Vec2::ZERO, true, Vec2::Y);
        assert_eq!(way, Vec2::Y);
    }

    #[test]
    fn a_squad_s_point_is_ahead_of_its_middle_by_what_stands_behind() {
        let places: Vec<Vec2> = (0..SCOUTS)
            .map(|rank| slot(Vec2::ZERO, Vec2::X, rank))
            .collect();
        let middle = places.iter().copied().sum::<Vec2>() / SCOUTS as f32;
        assert!(point_of(middle, Vec2::X, SCOUTS).length() < 0.01);
        assert_eq!(point_of(Vec2::ONE, Vec2::X, 1), Vec2::ONE);
    }

    #[test]
    fn a_general_behind_their_guard_stays_where_they_are() {
        let general = Vec2::new(40.0, 0.0);
        let guard = guarding(general, Vec2::X, 0, 1);
        assert_eq!(behind(guard, Vec2::X), general);
    }

    #[test]
    fn a_general_stands_behind_the_line_they_lead() {
        let spot = behind(Vec2::new(100.0, 0.0), Vec2::X);
        assert!(spot.x < 100.0);
        assert_eq!(spot.y, 0.0);
    }

    /// Open ground a whole army's width across.
    fn open_field() -> Vec2 {
        let reach = (lining().across * SQUADS as f32 / TILE_SIZE as f32) as i32;
        (0..4000)
            .map(|at| Vec2::new((at % 60) as f32 * 256.0, (at / 60) as f32 * 256.0) + 640.0)
            .find(|at| {
                let middle = world_to_tile(*at);
                (-reach..=reach).all(|x| {
                    (-reach..=reach).all(|y| {
                        let tile = middle + IVec2::new(x, y);
                        let there = tile.as_vec2() * TILE_SIZE as f32;
                        walkable(tile) && !crate::route::blocked(*at, there, &crate::route::Unknown)
                    })
                })
            })
            .expect("no open ground")
    }

    /// A whole army's places, ground aside: a stone or a trunk under one draws
    /// it in, which is the ground's doing and not the shape's.
    fn army(shape: Shape, to: Vec2, facing: Vec2) -> Vec<Vec2> {
        (0..SQUADS)
            .flat_map(|nth| {
                (0..SCOUTS)
                    .map(move |rank| slot(across(shape, to, facing, nth, SQUADS), facing, rank))
            })
            .collect()
    }

    fn closest(places: &[Vec2]) -> f32 {
        places
            .iter()
            .enumerate()
            .flat_map(|(nth, one)| {
                places[nth + 1..]
                    .iter()
                    .map(move |other| one.distance(*other))
            })
            .fold(f32::INFINITY, f32::min)
    }

    #[test]
    fn every_soldier_of_an_army_has_a_place_of_its_own() {
        for facing in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::new(0.6, 0.8)] {
            for shape in [Shape::Line, Shape::Wedge] {
                let places = army(shape, Vec2::ZERO, facing);
                assert_eq!(places.len(), SQUADS * SCOUTS);
                assert!(
                    closest(&places) >= drilled().file - 0.01,
                    "{shape:?}: {}",
                    closest(&places)
                );
            }
        }
    }

    #[test]
    fn a_wedge_is_centred_where_a_line_is_with_its_middle_leading() {
        let to = Vec2::new(40.0, -20.0);
        for count in [SQUADS, SQUADS - 1] {
            let wedge: Vec<Vec2> = (0..count)
                .map(|nth| across(Shape::Wedge, to, Vec2::X, nth, count))
                .collect();
            let line: Vec<Vec2> = (0..count)
                .map(|nth| across(Shape::Line, to, Vec2::X, nth, count))
                .collect();
            let middle = |places: &[Vec2]| places.iter().map(|at| at.y).sum::<f32>() / count as f32;
            assert!(
                (middle(&wedge) - middle(&line)).abs() < 0.01,
                "off the line's middle"
            );
            let foremost = wedge.iter().map(|at| at.x).fold(f32::MIN, f32::max);
            assert!((foremost - to.x).abs() < 0.01, "its tip is not on the goal");
            for one in &wedge {
                for other in &wedge {
                    if (one.y - to.y).abs() > (other.y - to.y).abs() + 0.01 {
                        assert!(one.x < other.x, "a flank at {one} is not drawn back");
                    }
                }
            }
        }
    }

    #[test]
    fn squads_of_a_wedge_stand_further_from_each_other_than_across_themselves() {
        let squad = |nth: usize| -> Vec<Vec2> {
            let point = across(Shape::Wedge, Vec2::ZERO, Vec2::X, nth, SQUADS);
            (0..SCOUTS).map(|rank| slot(point, Vec2::X, rank)).collect()
        };
        let widest = squad(0)
            .iter()
            .flat_map(|one| squad(0).into_iter().map(move |other| one.distance(other)))
            .fold(0.0, f32::max);
        for nth in 1..SQUADS {
            for one in squad(nth - 1) {
                for other in squad(nth) {
                    assert!(one.distance(other) > widest, "squads {nth} run together");
                }
            }
        }
    }

    #[test]
    fn f_goes_round_line_column_and_wedge() {
        assert_eq!(Shape::Line.next(), Shape::Column);
        assert_eq!(Shape::Column.next(), Shape::Wedge);
        assert_eq!(Shape::Wedge.next(), Shape::Line);
    }

    #[test]
    fn a_wedge_keeps_its_squads_sides_and_goes_through_a_gap_as_a_column() {
        let at = [
            Vec2::new(0.0, 0.0),
            Vec2::new(5.0, 200.0),
            Vec2::new(0.0, -100.0),
        ];
        assert_eq!(dealt(Shape::Wedge, &at, Vec2::X), vec![1, 2, 0]);
        let ground = walled(lining().across);
        let walk = |at: Vec2| {
            walks_as_on(
                Shape::Wedge,
                at,
                at + Vec2::X * lining().across,
                Vec2::X,
                SQUADS,
                &ground,
            )
        };
        assert_eq!(walk(Vec2::new(-400.0, 0.0)), Shape::Wedge);
        assert_eq!(walk(Vec2::ZERO), Shape::Column);
        assert_eq!(
            walk(Vec2::new(400.0, 0.0)),
            Shape::Wedge,
            "never opened out"
        );
    }

    #[test]
    fn squads_stand_further_from_each_other_than_across_themselves() {
        let to = open_field();
        let squad = |nth: usize| -> Vec<Vec2> {
            (0..SCOUTS)
                .map(|rank| place(Shape::Line, to, Vec2::X, nth, SQUADS, rank))
                .collect()
        };
        let widest = squad(0)
            .iter()
            .flat_map(|one| squad(0).into_iter().map(move |other| one.distance(other)))
            .fold(0.0, f32::max);
        for one in squad(0) {
            for other in squad(1) {
                assert!(one.distance(other) > widest, "squads run together");
            }
        }
    }

    #[test]
    fn a_line_stands_across_the_way_it_faces_with_the_rear_behind() {
        let to = open_field();
        let (first, last) = (
            point(Shape::Line, to, Vec2::X, 0, SQUADS),
            point(Shape::Line, to, Vec2::X, SQUADS - 1, SQUADS),
        );
        assert!(((first + last) / 2.0).distance(to) < 0.01);
        assert!((first.x - last.x).abs() < 0.01, "a line along its heading");
        assert!((first.distance(last) - lining().across * 5.0).abs() < 0.01);
        assert!(
            place(Shape::Line, to, Vec2::X, 0, 1, 3).x < to.x,
            "the rear rank leads"
        );
        assert!(place(Shape::Line, to, Vec2::NEG_X, 0, 1, 3).x > to.x);
    }

    #[test]
    fn one_squad_sent_somewhere_has_its_point_there() {
        let to = open_field();
        assert_eq!(place(Shape::Line, to, Vec2::Y, 0, 1, 0), to);
    }

    #[test]
    fn a_shape_turns_with_its_heading() {
        let to = open_field();
        let one = place(Shape::Line, to, Vec2::X, 0, 2, 3) - to;
        let turned = place(Shape::Line, to, Vec2::Y, 0, 2, 3) - to;
        assert!((one.perp() - turned).length() < 0.01);
    }

    #[test]
    fn a_rank_past_the_last_keeps_the_last_place() {
        let to = open_field();
        assert_eq!(
            place(Shape::Line, to, Vec2::X, 0, 1, SCOUTS + 3),
            place(Shape::Line, to, Vec2::X, 0, 1, SCOUTS - 1),
        );
    }

    #[test]
    fn a_squad_s_places_at_once_are_each_soldier_s_own() {
        let field = open_field();
        let edge = (0..4000)
            .map(|step| field + Vec2::X * step as f32 * 8.0)
            .find(|at| !walkable(world_to_tile(*at)))
            .expect("no edge to the field");
        for to in [field, edge - Vec2::X * 8.0] {
            for shape in [Shape::Line, Shape::Column, Shape::Wedge] {
                for nth in 0..3 {
                    let squad = places(shape, to, Vec2::Y, nth, 3);
                    for rank in 0..=SCOUTS {
                        assert_eq!(
                            of_rank(&squad, rank),
                            stand(point(shape, to, Vec2::Y, nth, 3), Vec2::Y, rank),
                            "rank {rank} of squad {nth} of a {shape:?} at {to}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_long_march_faces_the_way_it_went_until_it_is_there_and_a_short_one_turns_at_once() {
        let told = Some(Vec2::Y);
        let far = Vec2::X * marching().shortest * 2.0;
        assert_eq!(headings(Vec2::ZERO, far, told, 0), (Vec2::X, Vec2::Y));
        assert_eq!(headings(Vec2::ZERO, far, None, 0), (Vec2::X, Vec2::X));
        let near = Vec2::X * marching().shortest / 2.0;
        assert_eq!(headings(Vec2::ZERO, near, told, 0), (Vec2::Y, Vec2::Y));
        assert!(walks(Vec2::ZERO, far) && !walks(Vec2::ZERO, near));
    }

    #[test]
    fn a_short_march_keeps_the_way_it_faced() {
        let at = Vec2::new(100.0, 100.0);
        let near = at + Vec2::new(3.0, 3.0);
        assert_eq!(facing(at, near, Vec2::NEG_X), Vec2::NEG_X);
        assert_eq!(facing(at, at + Vec2::Y * 300.0, Vec2::NEG_X), Vec2::Y);
    }

    #[test]
    fn each_side_faces_the_other() {
        assert_eq!(faces(0), -faces(1));
    }

    #[test]
    fn squads_keep_their_order_across_the_way_they_go() {
        let at = [
            Vec2::new(0.0, 0.0),
            Vec2::new(5.0, 200.0),
            Vec2::new(0.0, -100.0),
        ];
        assert_eq!(dealt(Shape::Line, &at, Vec2::X), vec![1, 2, 0]);
        assert_eq!(dealt(Shape::Line, &at, Vec2::NEG_X), vec![1, 0, 2]);
    }

    #[test]
    fn squads_on_one_spot_are_dealt_in_the_order_named() {
        assert_eq!(dealt(Shape::Line, &[Vec2::ZERO; 3], Vec2::X), vec![0, 1, 2]);
    }

    #[test]
    fn a_point_in_rock_comes_back_to_open_ground() {
        let rock = (0..400)
            .flat_map(|x| (0..400).map(move |y| IVec2::new(x - 200, y - 200)))
            .find(|tile| {
                !walkable(*tile) && (1..=3).any(|near| walkable(*tile + IVec2::new(near, 0)))
            })
            .expect("no rock near the spawn");
        let at = (rock.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
        let open = open_near(at);
        assert!(walkable(world_to_tile(open)));
        assert!(open.distance(at) <= TILE_SIZE as f32 * 5.0, "{open}, {at}");
    }

    #[test]
    fn open_ground_stays_where_it_was_asked() {
        let to = open_field();
        assert_eq!(open_near(to), to);
    }

    fn around_spawn() -> impl Iterator<Item = IVec2> {
        (0..400).flat_map(|x| (0..400).map(move |y| IVec2::new(x - 200, y - 200)))
    }

    fn level_landed(tile: IVec2) -> i32 {
        let at = (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
        height(world_to_tile(open_near(at)))
    }

    #[test]
    fn a_click_on_a_rim_stays_below_the_edge() {
        let rim = around_spawn()
            .find(|tile| {
                let (west, east) = (*tile - IVec2::X, *tile + IVec2::X);
                !walkable(*tile)
                    && face_at(*tile).is_none()
                    && walkable(west)
                    && height(west) > height(*tile)
                    && walkable(east)
                    && height(east) == height(*tile)
            })
            .expect("no rim under an edge to its west near the spawn");
        assert_eq!(level_landed(rim), height(rim));
    }

    #[test]
    fn a_click_on_a_wall_lands_on_the_level_beside_it() {
        let (top, face) = around_spawn()
            .find_map(|tile| {
                face_at(tile)
                    .filter(|face| face.below == 0 && face.total >= 2)
                    .map(|face| (tile, face))
            })
            .expect("no wall near the spawn");
        let bottom = top - IVec2::Y * (face.total - 1);
        let (lip, foot) = (height(top + IVec2::Y), height(bottom - IVec2::Y));
        assert!(lip > foot, "{lip}, {foot}");
        assert_eq!(level_landed(top), lip, "top of the wall at {top}");
        assert_eq!(level_landed(bottom), foot, "foot of the wall at {bottom}");
    }

    #[test]
    fn a_squad_by_a_drop_keeps_to_its_level() {
        let point = Vec2::new(8.0, 8.0);
        let level = |at: Vec2| if at.x > point.x + 4.0 { 0 } else { 1 };
        let placed = spaced(point, Vec2::Y, |_| true, level);
        for (rank, at) in placed.iter().enumerate() {
            assert_eq!(level(*at), 1, "rank {rank} at {at}");
        }
        for (rank, at) in placed.iter().enumerate() {
            for other in &placed[..rank] {
                assert!(
                    other.distance(*at) >= SPACED,
                    "rank {rank} on another's feet"
                );
            }
        }
    }

    /// A wall along x = 0 with a gap `gap` wide round y = 0.
    fn walled(gap: f32) -> impl Fn(Vec2, Vec2) -> bool {
        move |_, at: Vec2| at.x.abs() > TILE_SIZE as f32 || at.y.abs() <= gap / 2.0
    }

    #[test]
    fn a_line_goes_through_a_gap_as_a_column_and_opens_out_past_it() {
        let east = Vec2::X;
        let line = Shape::Line;
        let (gap, file) = (lining().across, drilled().file);
        let ground = walled(gap);
        let far = Vec2::new(-400.0, 0.0);
        let near = Vec2::new(-gap, 0.0);
        let past = Vec2::new(400.0, 0.0);
        let walk = |at: Vec2| walks_as_on(line, at, at + east * gap, east, SQUADS, &ground);
        assert_eq!(walk(far), Shape::Line, "narrowed in open ground");
        assert_eq!(walk(near), Shape::Column, "walked into the gap abreast");
        assert_eq!(walk(Vec2::ZERO), Shape::Column);
        assert_eq!(walk(past), Shape::Line, "never opened out");
        let wide = walled(gap * SQUADS as f32 + file * 2.0);
        let through = walks_as_on(line, Vec2::ZERO, east * gap, east, SQUADS, &wide);
        assert_eq!(through, Shape::Line, "a gap wide enough narrowed it");
    }

    #[test]
    fn a_stone_in_front_of_a_line_does_not_narrow_it() {
        let gap = lining().across;
        let stone = |_, at: Vec2| at.distance(Vec2::new(0.0, 2.0 * gap)) > TILE_SIZE as f32;
        let walks = walks_as_on(
            Shape::Line,
            Vec2::ZERO,
            Vec2::X * 32.0,
            Vec2::X,
            SQUADS,
            stone,
        );
        assert_eq!(walks, Shape::Line);
    }

    #[test]
    fn a_column_or_one_squad_never_narrows() {
        let ground = walled(0.0);
        let at = Vec2::new(-(TILE_SIZE as f32) * 3.0, 0.0);
        for (shape, count) in [(Shape::Column, SQUADS), (Shape::Line, 1)] {
            assert_eq!(
                walks_as_on(shape, at, Vec2::ZERO, Vec2::X, count, &ground),
                shape
            );
        }
    }

    #[test]
    fn a_squad_against_rock_keeps_its_soldiers_off_one_another_s_feet() {
        let start = open_field();
        let mut crowded = 0;
        let mut tried = 0;
        for heading in 0..4 {
            let way = Vec2::from_angle(heading as f32 * std::f32::consts::FRAC_PI_2);
            let Some(edge) = (0..4000)
                .map(|step| start + way * step as f32 * 4.0)
                .find(|at| !walkable(world_to_tile(*at)))
            else {
                continue;
            };
            for back in [4.0, 8.0, 12.0] {
                let point = edge - way * back;
                for facing in [-way, way.perp(), -way.perp()] {
                    let spots: Vec<Vec2> =
                        (0..SCOUTS).map(|rank| stand(point, facing, rank)).collect();
                    tried += 1;
                    for (one, spot) in spots.iter().enumerate() {
                        assert!(walkable(world_to_tile(*spot)), "rank {one} at {spot}");
                        if spots[one + 1..]
                            .iter()
                            .any(|other| other.distance(*spot) < 6.0)
                        {
                            crowded += 1;
                        }
                    }
                }
            }
        }
        assert!(tried > 0, "no edge to stand a squad against");
        assert_eq!(crowded, 0, "crowded soldiers over {tried} squads");
    }

    #[test]
    fn a_place_past_the_ground_is_drawn_in_toward_its_squad() {
        let start = open_field();
        let edge = (0..4000)
            .map(|step| start + Vec2::X * step as f32 * 8.0)
            .find(|at| !walkable(world_to_tile(*at)))
            .expect("no edge to the field");
        let to = edge - Vec2::X * 8.0;
        for rank in 0..SCOUTS {
            let spot = place(Shape::Line, to, Vec2::NEG_Y, 0, 1, rank);
            assert!(walkable(world_to_tile(spot)), "rank {rank} at {spot}");
        }
    }
}
