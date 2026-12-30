//! Where each of several bodies headed for one place stands, so twenty sent
//! to one tower's foot or after one slime do not all aim at one point and
//! shoulder each other round it for as long as they are there.

use std::f32::consts::{PI, TAU};

use bevy_math::Vec2;

/// Rings round a spot before the rest are let stand on it: four is room for
/// fifty or so, past which a crowd is what it is.
const RINGS: usize = 4;

/// A place for each of `n` bodies headed for `spot`, `apart` from one
/// another: the first on it, the rest round it a ring at a time. A place
/// `open` turns down -- through a wall, over an edge -- is passed over, and
/// whoever is left over once the rings are spent shares the spot.
pub fn ring(spot: Vec2, n: usize, apart: f32, open: impl Fn(Vec2) -> bool) -> Vec<Vec2> {
    let mut places = Vec::with_capacity(n);
    places.push(spot);
    for ring in 1..=RINGS {
        let radius = apart * ring as f32;
        let room = ((TAU * radius) / apart).floor() as usize;
        // Each ring turned half a place on from the one inside it, so the
        // rings do not stand in rows.
        let turned = ring as f32 * 0.5 * TAU / room as f32;
        for at in 0..room {
            if places.len() >= n {
                return places;
            }
            let place = spot + Vec2::from_angle(turned + at as f32 * TAU / room as f32) * radius;
            if open(place) {
                places.push(place);
            }
        }
    }
    places.resize(n, spot);
    places.truncate(n);
    places
}

/// Places in a queue before the rest crowd round its tail.
const QUEUED: usize = 16;

/// A place for each of `n` bodies waiting to go through `mouth` -- a door, a
/// stair foot, a gangway -- the way `inward` points: the first on it, the rest
/// in a line back from it `apart`. The line ends at the first place `open`
/// turns down rather than carry on past a wall, and whoever is left over
/// `ring`s its tail, clear of the line. With no `inward` to line up along, they `ring` it.
pub fn queue(
    mouth: Vec2,
    inward: Vec2,
    n: usize,
    apart: f32,
    open: impl Fn(Vec2) -> bool,
) -> Vec<Vec2> {
    let Some(inward) = inward.try_normalize() else {
        return ring(mouth, n, apart, open);
    };
    let mut places = Vec::with_capacity(n);
    places.push(mouth);
    for back in 1..QUEUED.min(n) {
        let place = mouth - inward * apart * back as f32;
        if !open(place) {
            break;
        }
        places.push(place);
    }
    let left = n.saturating_sub(places.len());
    if left > 0 {
        let tail = places[places.len() - 1];
        let clear = |at: Vec2| {
            places
                .iter()
                .all(|place| place.distance(at) >= apart * 0.99)
        };
        let round = ring(tail, left + 1, apart, |at| clear(at) && open(at));
        places.extend(&round[1..]);
    }
    places.truncate(n);
    places
}

/// Where bodies closing on `to` from `from` each stop, `short` of it and
/// `apart` from one another round it: each on its own side, eased round only
/// as far as it takes to clear the next. `None` for one whose place `open`
/// turns down, which closes on `to` itself as it would have alone.
pub fn surround(
    to: Vec2,
    short: f32,
    from: &[Vec2],
    apart: f32,
    open: impl Fn(Vec2) -> bool,
) -> Vec<Option<Vec2>> {
    let n = from.len();
    if n < 2 || short < apart * 0.5 {
        return vec![None; n];
    }
    let bearing = |at: Vec2| {
        let off = at - to;
        match off.length_squared() > 1e-6 {
            true => off.y.atan2(off.x),
            false => 0.0,
        }
    };
    let bearings: Vec<f32> = from.iter().map(|at| bearing(*at)).collect();
    let summed: Vec2 = bearings.iter().map(|b| Vec2::from_angle(*b)).sum();
    let middle = match summed.length_squared() > 1e-6 {
        true => summed.y.atan2(summed.x),
        false => bearings[0],
    };
    // About the middle of where they come from, so a side is measured from
    // the side they come at rather than across the seam at half a turn.
    let wrapped = |angle: f32| (angle + PI).rem_euclid(TAU) - PI;
    let had: Vec<f32> = bearings.iter().map(|b| wrapped(b - middle)).collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| had[*a].total_cmp(&had[*b]).then(a.cmp(b)));

    let gap = (apart / short).min(TAU / n as f32);
    let mut given = vec![0.0f32; n];
    let mut last = f32::NEG_INFINITY;
    for at in &order {
        given[*at] = had[*at].max(last + gap);
        last = given[*at];
    }
    // Pushed apart only one way, so moved back by however far that carried
    // them on average: still `gap` apart, and as near their own sides as that
    // leaves them.
    let drift = order.iter().map(|at| given[*at] - had[*at]).sum::<f32>() / n as f32;
    given
        .iter()
        .map(|angle| {
            let place = to + Vec2::from_angle(middle + angle - drift) * short;
            open(place).then_some(place)
        })
        .collect()
}

/// Where bodies fighting `to` from `from` each stand, `short` of it and
/// spread evenly all the way round: two come at it from either side, three
/// or more ring it. The ring is turned to sit as near as it can to where each
/// already is, in the order they stand round it, so nobody crosses another to
/// get to its place. A place in somebody else's way, by `free`, is slid a
/// third of the way to either neighbour if that clears it -- one in a second
/// slime beside the first is only a step round from clear of it -- and kept
/// if nothing does, as a crowd is what it is; `None` for one whose place
/// `open` turns down every way.
pub fn flank(
    to: Vec2,
    short: f32,
    from: &[Vec2],
    apart: f32,
    open: impl Fn(Vec2) -> bool,
    free: impl Fn(Vec2) -> bool,
) -> Vec<Option<Vec2>> {
    let n = from.len();
    if n < 2 || short < apart * 0.5 {
        return vec![None; n];
    }
    let bearing = |at: Vec2| {
        let off = at - to;
        match off.length_squared() > 1e-6 {
            true => off.y.atan2(off.x),
            false => 0.0,
        }
    };
    let bearings: Vec<f32> = from.iter().map(|at| bearing(*at)).collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| bearings[*a].total_cmp(&bearings[*b]).then(a.cmp(b)));
    let step = TAU / n as f32;
    let summed: Vec2 = order
        .iter()
        .enumerate()
        .map(|(k, at)| Vec2::from_angle(bearings[*at] - k as f32 * step))
        .sum();
    let turned = match summed.length_squared() > 1e-6 {
        true => summed.y.atan2(summed.x),
        false => bearings[order[0]],
    };
    let mut places = vec![None; n];
    for (k, at) in order.into_iter().enumerate() {
        let slot = turned + k as f32 * step;
        let slid = [0.0, 1.0, -1.0]
            .map(|slide| to + Vec2::from_angle(slot + slide * step / 3.0) * short)
            .map(|place| open(place).then_some(place));
        places[at] = slid
            .iter()
            .flatten()
            .find(|place| free(**place))
            .or(slid.iter().flatten().next())
            .copied();
    }
    places
}

/// The next spot a body at `at` makes for on its way to `place` round a
/// quarry at `to` whose body, with its own, takes up `clear`: `place` itself
/// when the line there keeps clear of it, and otherwise the edge of it the
/// way round is shorter -- along the line that just grazes it, from afar, and
/// a stride round it once there -- so a body sent to the far side walks round
/// its quarry rather than through it.
pub fn round_to(to: Vec2, at: Vec2, place: Vec2, clear: f32) -> Vec2 {
    let off = at - to;
    let away = off.length();
    let line = place - at;
    let along = (-off).dot(line) / line.length_squared().max(1e-6);
    if (at + line * along.clamp(0.0, 1.0)).distance(to) >= clear {
        return place;
    }
    // Round an orbit a little outside `clear`, a long stride at a time: the
    // straight line to a spot that far round, from anywhere on or near the
    // orbit, never cuts inside `clear`. From inside it, straight out first.
    let orbit = clear * ROUNDS_WIDE;
    let from = match away > 1e-3 {
        true => off.to_angle(),
        false => 0.0,
    };
    if away < orbit * ORBIT_DIPS {
        return to + Vec2::from_angle(from) * orbit;
    }
    let reach = match away > orbit {
        true => (orbit / away).acos().max(ORBIT_STRIDE),
        false => ORBIT_STRIDE,
    };
    let turn = ((place - to).to_angle() - from + PI).rem_euclid(TAU) - PI;
    to + Vec2::from_angle(from + turn.clamp(-reach, reach)) * orbit
}

/// How far outside the room a quarry takes up a body going round it walks,
/// how far round it strides at a time, in radians, and how far inside its
/// orbit the line to the next stride dips: a stride from no deeper than that
/// keeps clear.
const ROUNDS_WIDE: f32 = 1.25;
const ORBIT_STRIDE: f32 = 1.03;
const ORBIT_DIPS: f32 = 0.87;

#[cfg(test)]
mod tests {
    use super::*;

    /// Sent to the far side of its quarry, a body goes round it, never
    /// inside it, and gets there.
    #[test]
    fn a_body_walks_round_its_quarry_not_through_it() {
        let to = Vec2::new(40.0, -10.0);
        let clear = 15.5;
        let place = to + Vec2::new(-19.5, 0.0);
        let mut at = to + Vec2::new(19.0, 1.0);
        for _ in 0..60 {
            let next = round_to(to, at, place, clear);
            let step = (next - at).clamp_length_max(1.5);
            at += step;
            assert!(at.distance(to) >= clear - 0.6, "walked into it at {at}");
        }
        assert!(at.distance(place) < 1.0, "never got round, at {at}");
        // From afar it makes for the edge, not round at the distance it is.
        let far = to + Vec2::new(60.0, 0.0);
        let next = round_to(to, far, place, clear);
        assert!(
            next.distance(to) < clear * ROUNDS_WIDE + 0.01,
            "went round wide, to {next}"
        );
    }

    /// A clear line is walked straight, and a body inside is put out first.
    #[test]
    fn a_clear_line_is_walked_straight() {
        let place = Vec2::new(20.0, 0.0);
        assert_eq!(
            round_to(Vec2::ZERO, Vec2::new(40.0, 5.0), place, 15.0),
            place
        );
        let out = round_to(Vec2::ZERO, Vec2::new(-3.0, 0.0), place, 15.0);
        assert!(out.length() > 15.0, "left inside, at {out}");
    }

    /// Two come at one quarry from one side: one is sent round to its far
    /// side, and each keeps the half it came from.
    #[test]
    fn two_closers_take_a_quarry_from_either_side() {
        let to = Vec2::ZERO;
        let from = [Vec2::new(100.0, 10.0), Vec2::new(100.0, -10.0)];
        let places: Vec<Vec2> = flank(to, 18.0, &from, 12.0, |_| true, |_| true)
            .into_iter()
            .map(|place| place.expect("closed"))
            .collect();
        assert!((places[0] + places[1]).length() < 0.01, "not opposite");
        assert!(places[0].y > 0.0 && places[1].y < 0.0, "they crossed");
    }

    /// Four ring their quarry a quarter apart, each nearest its own side.
    #[test]
    fn four_closers_ring_a_quarry() {
        let to = Vec2::new(50.0, 50.0);
        let from = [
            to + Vec2::new(60.0, 5.0),
            to + Vec2::new(5.0, 60.0),
            to + Vec2::new(-60.0, -5.0),
            to + Vec2::new(-5.0, -60.0),
        ];
        let places: Vec<Vec2> = flank(to, 18.0, &from, 12.0, |_| true, |_| true)
            .into_iter()
            .map(|place| place.expect("closed"))
            .collect();
        for (place, came) in places.iter().zip(&from) {
            assert!((place.distance(to) - 18.0).abs() < 0.01);
            assert!(
                (*place - to).dot(*came - to) > 0.0,
                "sent round the far side"
            );
        }
        assert!(nearest(&places) >= 18.0 * 1.4 * 0.9, "bunched");
    }

    /// A place in the way of something is slid round clear of it, still
    /// on the ring and apart from the rest.
    #[test]
    fn a_place_in_the_way_is_slid_round() {
        let to = Vec2::ZERO;
        let from = [
            Vec2::new(30.0, 0.0),
            Vec2::new(-15.0, 26.0),
            Vec2::new(-15.0, -26.0),
        ];
        let rock = Vec2::new(18.0, 0.0);
        let clear = |at: Vec2| at.distance(rock) > 6.0;
        let places: Vec<Vec2> = flank(to, 18.0, &from, 12.0, |_| true, clear)
            .into_iter()
            .map(|place| place.expect("given up"))
            .collect();
        for place in &places {
            assert!((place.length() - 18.0).abs() < 0.01);
            assert!(clear(*place));
        }
        assert!(nearest(&places) >= 12.0, "slid into a neighbour");
        let kept = flank(to, 18.0, &from, 12.0, |_| true, |_| false);
        assert!(
            kept.iter().all(Option::is_some),
            "a crowded place was given up"
        );
    }

    /// Standing on its places, a ring is given those same places again.
    #[test]
    fn a_ring_on_its_places_holds() {
        let to = Vec2::ZERO;
        let from = [
            Vec2::new(30.0, 0.0),
            Vec2::new(-15.0, 26.0),
            Vec2::new(-15.0, -26.0),
        ];
        let once: Vec<Vec2> = flank(to, 18.0, &from, 12.0, |_| true, |_| true)
            .into_iter()
            .flatten()
            .collect();
        let again: Vec<Vec2> = flank(to, 18.0, &once, 12.0, |_| true, |_| true)
            .into_iter()
            .flatten()
            .collect();
        for (one, other) in once.iter().zip(&again) {
            assert!(one.distance(*other) < 0.01, "{one} moved to {other}");
        }
    }

    fn nearest(places: &[Vec2]) -> f32 {
        let mut least = f32::INFINITY;
        for (n, one) in places.iter().enumerate() {
            for other in &places[n + 1..] {
                least = least.min(one.distance(*other));
            }
        }
        least
    }

    /// Everybody sent to one spot is given a place of their own round it, the
    /// first on it, none further than the rings reach.
    #[test]
    fn a_crowd_at_one_spot_stands_round_it() {
        let spot = Vec2::new(100.0, 50.0);
        let places = ring(spot, 12, 10.0, |_| true);
        assert_eq!(places.len(), 12);
        assert_eq!(places[0], spot);
        assert!(nearest(&places) >= 9.9, "two given one place");
        assert!(
            places
                .iter()
                .all(|at| at.distance(spot) <= 10.0 * 2.0 + 0.01)
        );
    }

    /// A place behind a wall is passed over; once there is nowhere left the
    /// rest share the spot rather than going without.
    #[test]
    fn a_closed_place_is_passed_over() {
        let spot = Vec2::ZERO;
        let places = ring(spot, 6, 10.0, |at| at.x <= 0.1);
        assert!(places.iter().all(|at| at.x <= 0.1));
        assert!(nearest(&places) >= 9.9);
        let none = ring(spot, 3, 10.0, |_| false);
        assert_eq!(none, vec![spot; 3]);
    }

    /// Those sent through one door stand in a line back from it, outside,
    /// the first on its mouth.
    #[test]
    fn a_crowd_at_a_door_queues_back_from_it() {
        let mouth = Vec2::new(40.0, 20.0);
        let inward = Vec2::new(0.0, 3.0);
        let places = queue(mouth, inward, 5, 10.0, |_| true);
        assert_eq!(places.len(), 5);
        assert_eq!(places[0], mouth);
        for (at, place) in places.iter().enumerate() {
            let back = mouth - Vec2::Y * 10.0 * at as f32;
            assert!(place.distance(back) < 0.01, "{place} out of line");
        }
        assert!(queue(mouth, inward, 0, 10.0, |_| true).is_empty());
    }

    /// A wall behind the door ends the line, and the rest stand round its tail
    /// rather than beyond the wall or on the mouth.
    #[test]
    fn a_queue_stops_at_a_wall() {
        let mouth = Vec2::ZERO;
        let places = queue(mouth, Vec2::X, 7, 10.0, |at| at.x > -25.0);
        assert_eq!(places.len(), 7);
        let line = [mouth, Vec2::new(-10.0, 0.0), Vec2::new(-20.0, 0.0)];
        assert_eq!(places[..3], line);
        assert!(places.iter().all(|at| at.x > -25.0), "beyond the wall");
        assert!(nearest(&places) >= 9.9, "two given one place");
        let long = queue(mouth, Vec2::X, QUEUED + 3, 10.0, |_| true);
        assert_eq!(long.len(), QUEUED + 3);
        assert!(nearest(&long) >= 9.9, "two given one place");
        let tail = long[QUEUED - 1];
        assert!(long[QUEUED..].iter().all(|at| at.distance(tail) < 20.1));
        let shut = queue(mouth, Vec2::X, 3, 10.0, |_| false);
        assert_eq!(shut, [mouth; 3]);
    }

    /// With no way in to line up along, a crowd rings the mouth instead.
    #[test]
    fn a_queue_with_no_way_in_rings_the_mouth() {
        let mouth = Vec2::new(5.0, 5.0);
        assert_eq!(
            queue(mouth, Vec2::ZERO, 6, 10.0, |_| true),
            ring(mouth, 6, 10.0, |_| true)
        );
    }

    /// Three come at one quarry from nearly one side: each stops short of it,
    /// apart from the others, and still on the side it came from.
    #[test]
    fn closers_spread_round_their_quarry_on_their_own_side() {
        let to = Vec2::new(0.0, 0.0);
        let from = [
            Vec2::new(100.0, 2.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(100.0, -2.0),
        ];
        let places: Vec<Vec2> = surround(to, 20.0, &from, 12.0, |_| true)
            .into_iter()
            .map(|place| place.expect("closed"))
            .collect();
        for place in &places {
            assert!((place.distance(to) - 20.0).abs() < 0.01);
            assert!(place.x > 0.0, "sent round to the far side");
        }
        assert!(nearest(&places) >= 11.0, "still in one another");
        assert!(places[0].y > places[1].y && places[1].y > places[2].y);
    }

    /// Two from opposite sides are already apart, and stay where they came.
    #[test]
    fn closers_already_apart_are_left_be() {
        let to = Vec2::ZERO;
        let from = [Vec2::new(80.0, 0.0), Vec2::new(-80.0, 0.0)];
        let places = surround(to, 20.0, &from, 12.0, |_| true);
        assert!(places[0].unwrap().distance(Vec2::new(20.0, 0.0)) < 0.5);
        assert!(places[1].unwrap().distance(Vec2::new(-20.0, 0.0)) < 0.5);
    }

    /// Alone, or stopping too close to go round, nobody is given a place.
    #[test]
    fn one_or_close_in_is_not_spread() {
        assert_eq!(
            surround(Vec2::ZERO, 20.0, &[Vec2::X], 12.0, |_| true),
            [None]
        );
        assert_eq!(
            surround(Vec2::ZERO, 2.0, &[Vec2::X, Vec2::Y], 12.0, |_| true),
            [None, None]
        );
    }
}
