//! Drawing a line on the field for squads to walk round and round: a key
//! starts it, each click on the ground is a point, and a right click or the
//! key again sets the chosen squads off on it. What was sent stays drawn on
//! the ground while they walk it, and the enemy come over a border is marked
//! where it came. A route's stop clicked in an outpost of ours is that
//! outpost, and every outpost is marked by the side that holds it.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Beat, BeatKind, Crossed, OutpostRoll};
use rareicon_world::beat;

use super::{Order, lay_road};
use crate::net::war_marks::Marks;

/// The key that draws a patrol.
pub(super) const PATROL: KeyCode = KeyCode::KeyP;

/// The key that draws a border.
pub(super) const BORDER: KeyCode = KeyCode::KeyB;

/// The key that draws a route.
pub(super) const ROUTE: KeyCode = KeyCode::KeyL;

/// The keys that draw a line, by the kind each draws.
const KINDS: [(KeyCode, BeatKind); 3] = [
    (PATROL, BeatKind::Patrol),
    (BORDER, BeatKind::Border),
    (ROUTE, BeatKind::Route),
];

/// Seconds a crossing stays marked on the ground.
const CROSSED_FOR: f32 = 6.0;

/// A line being drawn and not yet sent.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Drawing {
    pub(super) kind: BeatKind,
    /// Each point clicked, and the outpost it is if it is one.
    points: Vec<(Vec2, Option<u8>)>,
}

/// A line sent, as this end said it, and whose squads walk it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Drawn {
    squads: Vec<u8>,
    kind: BeatKind,
    line: Vec<Vec2>,
}

pub(super) fn kind_of(key: KeyCode) -> Option<BeatKind> {
    KINDS
        .iter()
        .find(|(one, _)| *one == key)
        .map(|(_, kind)| *kind)
}

/// What `key` does to a line: starts one, sends the one under way, or drops
/// it.
pub(super) fn key(order: &mut Order, key: KeyCode) -> Option<Beat> {
    if key == KeyCode::Escape {
        order.drawing = None;
        return None;
    }
    let kind = kind_of(key)?;
    match &order.drawing {
        Some(drawing) if drawing.kind == kind => finish(order),
        _ => {
            order.drawing = Some(Drawing {
                kind,
                points: Vec::new(),
            });
            None
        }
    }
}

/// The outposts on the field, as the roll last told.
fn outposts(order: &Order) -> &[OutpostRoll] {
    order.roll.as_ref().map_or(&[], |roll| &roll.outposts)
}

/// The outpost of ours a click at `at` lands in, the nearest if two.
fn ours_at(order: &Order, at: Vec2) -> Option<OutpostRoll> {
    let side = order.tally?.side;
    let radius = beat::outposting().radius;
    outposts(order)
        .iter()
        .filter(|one| one.side == side && one.at.distance(at) <= radius)
        .min_by(|one, other| one.at.distance(at).total_cmp(&other.at.distance(at)))
        .copied()
}

/// A point clicked on the ground for the line under way: on a route, the
/// outpost of ours it lands in, if it does.
pub(super) fn point(order: &mut Order, at: Vec2) {
    let kind = order.drawing.as_ref().map(|drawing| drawing.kind);
    let stop = match kind {
        Some(BeatKind::Route) => ours_at(order, at).map(|one| (one.at, Some(one.nth))),
        _ => None,
    };
    if let Some(drawing) = &mut order.drawing {
        drawing.points.push(stop.unwrap_or((at, None)));
    }
}

/// The line under way as sent, if it is one, to who an order goes to.
pub(super) fn finish(order: &mut Order) -> Option<Beat> {
    let drawing = order.drawing.take()?;
    let squads = order.named();
    let line = beat::heard_by(drawing.kind, &drawing.points, |(at, _)| *at)?;
    let stops = line
        .iter()
        .filter(|(_, outpost)| outpost.is_none())
        .map(|(at, _)| *at)
        .collect();
    let outposts = line.iter().filter_map(|(_, outpost)| *outpost).collect();
    (!squads.is_empty()).then_some(Beat {
        squads,
        stops,
        kind: drawing.kind,
        outposts,
    })
}

/// Keeps `beat` drawn for its squads, in place of anything they walked.
pub(super) fn sent(order: &mut Order, beat: &Beat) {
    forget(order, &beat.squads);
    let named = beat.outposts.iter().filter_map(|nth| {
        let found = outposts(order).iter().find(|one| one.nth == *nth);
        found.map(|one| one.at)
    });
    let points: Vec<Vec2> = named.chain(beat.stops.iter().copied()).collect();
    order.beats.push(Drawn {
        squads: beat.squads.clone(),
        kind: beat.kind,
        line: beat::heard(beat.kind, &points).unwrap_or(points),
    });
}

/// `squads` told something else walk no line.
pub(super) fn forget(order: &mut Order, squads: &[u8]) {
    for drawn in &mut order.beats {
        drawn.squads.retain(|squad| !squads.contains(squad));
    }
    order.beats.retain(|drawn| !drawn.squads.is_empty());
}

/// Takes in each crossing of our borders, to mark where it came.
pub(super) fn hear(mut links: Query<&mut MessageReceiver<Crossed>>, mut order: ResMut<Order>) {
    for mut link in &mut links {
        for crossed in link.receive() {
            order.crossings.push((crossed.at, CROSSED_FOR));
        }
    }
}

/// Lays the line under way, out to the cursor, and every line sent for those
/// an order would go to.
pub(super) fn show(time: Res<Time<Real>>, mut order: ResMut<Order>, mut marks: ResMut<Marks>) {
    let seconds = time.delta_secs();
    if !order.crossings.is_empty() {
        order.crossings.retain_mut(|(_, left)| {
            *left -= seconds;
            *left > 0.0
        });
    }
    for (at, left) in &order.crossings {
        marks.last_seen(crate::iso::on_the_ground(*at), left / CROSSED_FOR);
    }
    let side = order.tally.map(|tally| tally.side);
    for one in outposts(&order) {
        marks.outpost(crate::iso::on_the_ground(one.at), Some(one.side) == side);
    }
    if let Some(drawing) = &order.drawing {
        let cursor = order.cursor.and_then(crate::iso::from_window);
        let points = drawing.points.iter().map(|(at, _)| *at);
        let mut line: Vec<Vec2> = points.chain(cursor).collect();
        // A route is walked in the order the server takes it, not as clicked.
        if let Some(taken) = beat::heard(drawing.kind, &line) {
            line = taken;
        }
        for (from, to) in beat::legs(drawing.kind, &line) {
            lay_road(&mut marks, from, to, 1.0);
        }
    }
    let shown = order.roads_shown();
    for drawn in &order.beats {
        if drawn.squads.iter().any(|squad| shown.contains(squad)) {
            for (from, to) in beat::legs(drawn.kind, &drawn.line) {
                lay_road(&mut marks, from, to, 0.5);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> [Vec2; 3] {
        [Vec2::ZERO, Vec2::new(300.0, 0.0), Vec2::new(300.0, 300.0)]
    }

    #[test]
    fn the_patrol_key_draws_points_and_again_sends_them_to_the_chosen() {
        let mut order = super::super::tests::with_generals();
        order.chosen = vec![2];
        assert_eq!(key(&mut order, PATROL), None);
        for at in square() {
            point(&mut order, at);
        }
        let beat = key(&mut order, PATROL).expect("a drawn patrol was not sent");
        assert_eq!(
            beat,
            Beat {
                squads: vec![2],
                stops: square().to_vec(),
                kind: BeatKind::Patrol,
                outposts: Vec::new(),
            }
        );
        assert_eq!(order.drawing, None);
    }

    #[test]
    fn the_border_key_draws_an_open_line_and_another_key_starts_over() {
        let mut order = super::super::tests::with_generals();
        order.chosen = vec![0, 1];
        key(&mut order, PATROL);
        point(&mut order, Vec2::ZERO);
        key(&mut order, BORDER);
        assert_eq!(
            order.drawing.as_ref().map(|one| one.kind),
            Some(BeatKind::Border)
        );
        point(&mut order, Vec2::ZERO);
        point(&mut order, Vec2::X * 600.0);
        let beat = key(&mut order, BORDER).expect("a drawn border was not sent");
        assert_eq!((beat.kind, beat.stops.len()), (BeatKind::Border, 2));
        assert_eq!(
            beat::legs(beat.kind, &beat.stops).len(),
            1,
            "a border closed"
        );
    }

    #[test]
    fn a_route_is_sent_round_its_middle_however_it_was_clicked() {
        let mut order = super::super::tests::with_generals();
        order.chosen = vec![0];
        key(&mut order, ROUTE);
        for at in [
            Vec2::ZERO,
            Vec2::new(400.0, 400.0),
            Vec2::new(400.0, 0.0),
            Vec2::new(0.0, 400.0),
        ] {
            point(&mut order, at);
        }
        let beat = key(&mut order, ROUTE).expect("a drawn route was not sent");
        for (from, to) in beat::legs(beat.kind, &beat.stops) {
            assert!((from.distance(to) - 400.0).abs() < 0.01, "a leg cut across");
        }
    }

    fn holding_outposts() -> Order {
        let mut order = super::super::tests::with_generals();
        order.tally = Some(mmorpg_net::dim2::WarTally {
            side: 0,
            ours: 1,
            theirs: 1,
            won: None,
        });
        if let Some(roll) = order.roll.as_mut() {
            roll.outposts = vec![
                OutpostRoll {
                    nth: 0,
                    at: Vec2::new(0.0, 0.0),
                    side: 0,
                },
                OutpostRoll {
                    nth: 1,
                    at: Vec2::new(400.0, 0.0),
                    side: 0,
                },
                OutpostRoll {
                    nth: 3,
                    at: Vec2::new(400.0, 400.0),
                    side: 1,
                },
            ];
        }
        order
    }

    #[test]
    fn a_route_s_stop_clicked_in_an_outpost_of_ours_is_that_outpost() {
        let mut order = holding_outposts();
        order.chosen = vec![0];
        let near = beat::outposting().radius * 0.5;
        key(&mut order, ROUTE);
        for at in [
            Vec2::new(near, 0.0),
            Vec2::new(400.0 - near, 0.0),
            Vec2::new(400.0, 400.0 - near),
            Vec2::new(0.0, 400.0),
        ] {
            point(&mut order, at);
        }
        let beat = key(&mut order, ROUTE).expect("a drawn route was not sent");
        let mut named = beat.outposts.clone();
        named.sort_unstable();
        assert_eq!(named, vec![0, 1], "an outpost of ours was not named");
        assert_eq!(beat.stops.len(), 2, "{:?}", beat.stops);
        assert!(
            beat.stops.contains(&Vec2::new(400.0, 400.0 - near)),
            "a click in the enemy's outpost was taken for it"
        );

        key(&mut order, PATROL);
        point(&mut order, Vec2::new(near, 0.0));
        point(&mut order, Vec2::new(400.0, 400.0));
        let patrol = key(&mut order, PATROL).expect("a drawn patrol was not sent");
        assert!(patrol.outposts.is_empty(), "a patrol named an outpost");
    }

    #[test]
    fn escape_drops_a_line_and_one_too_short_sends_nothing() {
        let mut order = super::super::tests::with_generals();
        order.chosen = vec![2];
        key(&mut order, PATROL);
        point(&mut order, Vec2::ZERO);
        key(&mut order, KeyCode::Escape);
        assert_eq!(order.drawing, None);
        point(&mut order, Vec2::X * 300.0);
        key(&mut order, PATROL);
        point(&mut order, Vec2::ZERO);
        assert_eq!(finish(&mut order), None, "one point is no patrol");
    }

    #[test]
    fn a_line_sent_is_kept_until_its_squads_are_told_otherwise() {
        let mut order = super::super::tests::with_generals();
        let beat = Beat {
            squads: vec![1, 2],
            stops: square().to_vec(),
            kind: BeatKind::Patrol,
            outposts: Vec::new(),
        };
        sent(&mut order, &beat);
        forget(&mut order, &[1]);
        assert_eq!(order.beats.len(), 1);
        forget(&mut order, &[2]);
        assert!(order.beats.is_empty());
    }
}
