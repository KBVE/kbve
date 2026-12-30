//! A line a commander draws on the field for squads to walk round and round
//! until told otherwise. What a drawn line is taken as is one rule, here: the
//! server walks squads by it and a client draws what it sent by it.

use std::collections::HashSet;

use bevy_math::{IVec2, Vec2};

/// How squads walk a drawn line.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeatKind {
    /// Together, as one shape, from point to point and from the last back to
    /// the first.
    Patrol,
    /// Each squad its own stretch of an open line, out and back, and the
    /// nearest free one sent at a foe come over it.
    Border,
    /// Each squad on its own through stops taken in order round their middle,
    /// spread evenly round, holding a while at each.
    Route,
}

impl BeatKind {
    /// The fewest points a line of this kind needs.
    pub fn least(self) -> usize {
        match self {
            BeatKind::Patrol | BeatKind::Border => 2,
            BeatKind::Route => 3,
        }
    }

    /// Whether its last point leads back to its first.
    pub fn closed(self) -> bool {
        match self {
            BeatKind::Patrol | BeatKind::Route => true,
            BeatKind::Border => false,
        }
    }
}

/// How a drawn line is walked, as docs/battledb's beat row says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beating {
    /// Points a line keeps.
    pub stops: usize,
    /// World pixels either side of a border a foe counts as over it.
    pub band: f32,
    /// Squads sent at one foe come over a border.
    pub answers: usize,
    /// Seconds between looks along a border.
    pub looks: f32,
    /// Seconds a squad on a route holds at each stop.
    pub stays: f32,
}

/// The beat row, read once.
pub fn beating() -> Beating {
    static BEATING: once_cell::race::OnceBox<Beating> = once_cell::race::OnceBox::new();
    *BEATING.get_or_init(|| {
        let row = crate::stance::battles()
            .beat
            .as_ref()
            .expect("docs/battledb has no beat row");
        Box::new(Beating {
            stops: row.stops as usize,
            band: row.band as f32,
            answers: row.answers as usize,
            looks: row.looks,
            stays: row.stays,
        })
    })
}

/// The outposts a side holds from the muster, as docs/battledb's outpost row
/// says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outposting {
    /// Outposts each side starts with.
    pub count: u8,
    /// World pixels round an outpost a body counts as in it.
    pub radius: f32,
    /// Seconds a foe holds one uncontested to take it.
    pub takes: f32,
}

/// The outpost row, read once.
pub fn outposting() -> Outposting {
    static OUTPOSTING: once_cell::race::OnceBox<Outposting> = once_cell::race::OnceBox::new();
    *OUTPOSTING.get_or_init(|| {
        let row = crate::stance::battles()
            .outpost
            .as_ref()
            .expect("docs/battledb has no outpost row");
        Box::new(Outposting {
            count: u8::try_from(row.count).unwrap_or(u8::MAX / 2),
            radius: row.radius as f32,
            takes: row.takes,
        })
    })
}

/// World pixels within which a point drawn is the one before it again.
const SAME_POINT: f32 = crate::chunk::TILE_SIZE as f32;

/// `points` as a line of `kind` is taken: real points, none on top of the one
/// before, no more than the row keeps; none if too few are left to walk.
pub fn heard(kind: BeatKind, points: &[Vec2]) -> Option<Vec<Vec2>> {
    heard_by(kind, points, |at| *at)
}

/// `items` as a line of `kind` is taken, each where `at` puts it, as
/// [`heard`] takes points.
pub fn heard_by<T: Clone>(kind: BeatKind, items: &[T], at: impl Fn(&T) -> Vec2) -> Option<Vec<T>> {
    let mut line: Vec<T> = Vec::new();
    for item in items.iter().filter(|item| at(item).is_finite()) {
        if line.len() == beating().stops {
            break;
        }
        if line
            .last()
            .is_none_or(|last| at(last).distance(at(item)) > SAME_POINT)
        {
            line.push(item.clone());
        }
    }
    if kind == BeatKind::Route {
        round_by(&mut line, &at, |one, other| {
            let (one, other) = (at(one), at(other));
            one.x.total_cmp(&other.x).then(one.y.total_cmp(&other.y))
        });
    }
    let ends_where_it_began = |line: &[T]| {
        line.len() > 2 && at(&line[0]).distance(at(&line[line.len() - 1])) <= SAME_POINT
    };
    if kind.closed() && ends_where_it_began(&line) {
        line.pop();
    }
    (line.len() >= kind.least()).then_some(line)
}

/// The stretches walked from point to point of `line`, from its last back to
/// its first if it closes.
pub fn legs(kind: BeatKind, line: &[Vec2]) -> Vec<(Vec2, Vec2)> {
    let mut legs: Vec<(Vec2, Vec2)> = line.windows(2).map(|pair| (pair[0], pair[1])).collect();
    if kind.closed()
        && let (Some(first), Some(last)) = (line.first(), line.last())
        && line.len() > 2
    {
        legs.push((*last, *first));
    }
    legs
}

/// World pixels across a cell a border is laid into, so a pass asks each foe
/// one cell and not every stretch of every line.
pub const CELL: f32 = 32.0;

/// The cell `at` stands in.
pub fn cell(at: Vec2) -> IVec2 {
    (at / CELL).floor().as_ivec2()
}

/// The cells within `band` of `line`, laid once when it is drawn.
pub fn cells(line: &[Vec2], band: f32) -> HashSet<IVec2> {
    let mut cells = HashSet::new();
    let reach = (band / CELL).ceil() as i32;
    for pair in line.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let steps = (from.distance(to) / (CELL / 2.0)).ceil().max(1.0) as usize;
        for nth in 0..=steps {
            let at = from.lerp(to, nth as f32 / steps as f32);
            let middle = cell(at);
            for x in -reach..=reach {
                for y in -reach..=reach {
                    let one = middle + IVec2::new(x, y);
                    let centre = (one.as_vec2() + Vec2::splat(0.5)) * CELL;
                    if nearest_on(from, to, centre).distance(centre) <= band + CELL * 0.71 {
                        cells.insert(one);
                    }
                }
            }
        }
    }
    cells
}

fn nearest_on(from: Vec2, to: Vec2, at: Vec2) -> Vec2 {
    let way = to - from;
    let share = match way.length_squared() {
        0.0 => 0.0,
        length => ((at - from).dot(way) / length).clamp(0.0, 1.0),
    };
    from + way * share
}

/// How far along `line` the point nearest `at` is.
pub fn along(line: &[Vec2], at: Vec2) -> f32 {
    let mut gone = 0.0;
    let mut best = (f32::INFINITY, 0.0);
    for pair in line.windows(2) {
        let near = nearest_on(pair[0], pair[1], at);
        let apart = near.distance(at);
        if apart < best.0 {
            best = (apart, gone + pair[0].distance(near));
        }
        gone += pair[0].distance(pair[1]);
    }
    best.1
}

/// `line` cut into `shares` stretches of one length, each from its start to
/// its end with every point drawn between.
pub fn sections(line: &[Vec2], shares: usize) -> Vec<Vec<Vec2>> {
    let length: f32 = line.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
    let at = |gone: f32| -> (Vec2, usize) {
        let mut left = gone;
        for (nth, pair) in line.windows(2).enumerate() {
            let leg = pair[0].distance(pair[1]);
            if left <= leg {
                return (pair[0].move_towards(pair[1], left), nth + 1);
            }
            left -= leg;
        }
        (line[line.len() - 1], line.len())
    };
    (0..shares)
        .map(|nth| {
            let (start, after) = at(length * nth as f32 / shares as f32);
            let (end, before) = at(length * (nth + 1) as f32 / shares as f32);
            let mut stretch = vec![start];
            stretch.extend(line[after.min(before)..before].iter().copied());
            if stretch.last().is_none_or(|last| last.distance(end) > 0.5) {
                stretch.push(end);
            }
            stretch.dedup_by(|one, other| one.distance(*other) <= 0.5);
            stretch
        })
        .collect()
}

/// A stretch walked as a round: out along it and back the way it came.
pub fn there_and_back(stretch: &[Vec2]) -> Vec<Vec2> {
    let back = stretch
        .iter()
        .rev()
        .skip(1)
        .take(stretch.len().saturating_sub(2));
    stretch.iter().chain(back).copied().collect()
}

/// Which of `keepers`, by number and where each stands, answer something
/// come over at `at`: the nearest not already `busy`, as many as the row
/// sends.
pub fn answering(keepers: &[(u8, Vec2)], busy: &[u8], at: Vec2) -> Vec<u8> {
    let mut free: Vec<(u8, Vec2)> = keepers
        .iter()
        .copied()
        .filter(|(squad, _)| !busy.contains(squad))
        .collect();
    free.sort_by(|(one, here), (other, there)| {
        here.distance_squared(at)
            .total_cmp(&there.distance_squared(at))
            .then(one.cmp(other))
    });
    free.into_iter()
        .take(beating().answers)
        .map(|(squad, _)| squad)
        .collect()
}

/// `items` in order round their middle by where `at` puts each, so a loop
/// through them never crosses itself: west, then south, east and north, as
/// the bearings run, `tie` settling two on one bearing.
pub fn round_by<T>(
    items: &mut [T],
    at: impl Fn(&T) -> Vec2,
    tie: impl Fn(&T, &T) -> std::cmp::Ordering,
) {
    let middle = items.iter().map(&at).sum::<Vec2>() / items.len().max(1) as f32;
    items.sort_by(|one, other| {
        let bearing = |item: &T| (at(item) - middle).to_angle();
        bearing(one)
            .total_cmp(&bearing(other))
            .then(tie(one, other))
    });
}

/// Where each of `squads` on the round through `stops` sets off from, spread
/// one length apart round it, and the stop it goes to after.
pub fn spaced(stops: &[Vec2], squads: usize) -> Vec<(Vec2, usize)> {
    let count = stops.len();
    let legs: Vec<f32> = (0..count)
        .map(|nth| stops[nth].distance(stops[(nth + 1) % count]))
        .collect();
    let lap: f32 = legs.iter().sum();
    (0..squads)
        .map(|nth| {
            let mut left = lap * nth as f32 / squads.max(1) as f32;
            for (leg, length) in legs.iter().enumerate() {
                let next = (leg + 1) % count;
                if left < *length {
                    return (stops[leg].move_towards(stops[next], left), next);
                }
                left -= length;
            }
            (stops[0], 1 % count.max(1))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_keeps_real_points_none_twice_and_no_more_than_the_row() {
        let drawn = [
            Vec2::new(0.0, 0.0),
            Vec2::new(4.0, 0.0),
            Vec2::new(f32::NAN, 0.0),
            Vec2::new(200.0, 0.0),
        ];
        assert_eq!(
            heard(BeatKind::Patrol, &drawn),
            Some(vec![Vec2::ZERO, Vec2::new(200.0, 0.0)])
        );
        let many: Vec<Vec2> = (0..50)
            .map(|nth| Vec2::new(nth as f32 * 100.0, 0.0))
            .collect();
        assert_eq!(
            heard(BeatKind::Patrol, &many).map(|line| line.len()),
            Some(beating().stops)
        );
        assert_eq!(heard(BeatKind::Patrol, &[Vec2::ZERO]), None);
        assert_eq!(heard(BeatKind::Patrol, &[Vec2::ZERO, Vec2::ONE]), None);
    }

    #[test]
    fn a_patrol_closed_where_it_began_is_not_walked_back_to_its_start_twice() {
        let drawn = [
            Vec2::ZERO,
            Vec2::new(300.0, 0.0),
            Vec2::new(300.0, 300.0),
            Vec2::new(2.0, 2.0),
        ];
        let line = heard(BeatKind::Patrol, &drawn).unwrap();
        assert_eq!(line.len(), 3);
        assert_eq!(legs(BeatKind::Patrol, &line).len(), 3);
        assert_eq!(legs(BeatKind::Patrol, &line)[2], (line[2], line[0]));
    }

    #[test]
    fn a_border_cuts_into_even_sections_each_kept_out_and_back() {
        let line = [Vec2::ZERO, Vec2::new(300.0, 0.0), Vec2::new(300.0, 300.0)];
        let cut = sections(&line, 3);
        assert_eq!(cut.len(), 3);
        for stretch in &cut {
            let length: f32 = stretch
                .windows(2)
                .map(|pair| pair[0].distance(pair[1]))
                .sum();
            assert!((length - 200.0).abs() < 0.01, "{stretch:?}");
        }
        assert_eq!(
            cut[1],
            vec![
                Vec2::new(200.0, 0.0),
                Vec2::new(300.0, 0.0),
                Vec2::new(300.0, 100.0)
            ]
        );
        assert_eq!(
            there_and_back(&cut[1]),
            vec![
                Vec2::new(200.0, 0.0),
                Vec2::new(300.0, 0.0),
                Vec2::new(300.0, 100.0),
                Vec2::new(300.0, 0.0)
            ]
        );
        assert_eq!(there_and_back(&cut[0]).len(), 2);
        assert!((along(&line, Vec2::new(310.0, 150.0)) - 450.0).abs() < 0.01);
    }

    #[test]
    fn a_body_on_a_border_is_over_it_and_one_off_either_side_is_not() {
        let line = [Vec2::ZERO, Vec2::new(600.0, 0.0)];
        let band = beating().band;
        let laid = cells(&line, band);
        let over = |at: Vec2| laid.contains(&cell(at));
        assert!(over(Vec2::new(300.0, 0.0)));
        assert!(over(Vec2::new(300.0, band * 0.9)));
        assert!(over(Vec2::new(300.0, -band * 0.9)));
        assert!(!over(Vec2::new(300.0, band + CELL * 2.0)));
        assert!(!over(Vec2::new(300.0, -band - CELL * 2.0)));
        assert!(!over(Vec2::new(900.0, 0.0)));
    }

    #[test]
    fn the_nearest_squad_not_busy_answers_and_no_more() {
        let keepers = [
            (0, Vec2::ZERO),
            (1, Vec2::new(500.0, 0.0)),
            (2, Vec2::new(900.0, 0.0)),
        ];
        assert_eq!(answering(&keepers, &[], Vec2::new(450.0, 40.0)), vec![1]);
        assert_eq!(answering(&keepers, &[1], Vec2::new(450.0, 40.0)), vec![0]);
        assert!(answering(&keepers, &[0, 1, 2], Vec2::ZERO).is_empty());
    }

    #[test]
    fn a_route_goes_round_its_stops_however_they_were_clicked() {
        let clicked = [
            Vec2::new(0.0, 0.0),
            Vec2::new(400.0, 400.0),
            Vec2::new(400.0, 0.0),
            Vec2::new(0.0, 400.0),
        ];
        let line = heard(BeatKind::Route, &clicked).unwrap();
        let legs = legs(BeatKind::Route, &line);
        assert_eq!(legs.len(), 4);
        for (from, to) in legs {
            assert!((from.distance(to) - 400.0).abs() < 0.01, "a leg cut across");
        }
        assert_eq!(
            heard(BeatKind::Route, &clicked[..2]),
            None,
            "two stops are no round"
        );
    }

    #[test]
    fn squads_on_a_route_spread_evenly_round_it_and_the_last_leg_wraps_to_the_first() {
        let stops = [
            Vec2::ZERO,
            Vec2::new(300.0, 0.0),
            Vec2::new(300.0, 300.0),
            Vec2::new(0.0, 300.0),
        ];
        let starts = spaced(&stops, 3);
        assert_eq!(starts[0], (Vec2::ZERO, 1));
        assert_eq!(starts[1], (Vec2::new(300.0, 100.0), 2));
        assert_eq!(starts[2], (Vec2::new(100.0, 300.0), 3));
        assert_eq!(
            spaced(&stops, 4)[3],
            (Vec2::new(0.0, 300.0), 0),
            "past the last stop is the first"
        );
        assert_eq!(spaced(&stops, 1), vec![(Vec2::ZERO, 1)]);
    }
}
