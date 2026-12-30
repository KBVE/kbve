//! Where a body sits: which pieces seat one, where on each, and which ways a
//! sitter may face. The player, a companion and the folk all sit by this, on
//! both ends.

use bevy_math::Vec2;

use kbve_proto::kbve::item::v1::PlaceSeat;

use crate::TILE_SIZE;
use crate::items::placed_as;
use crate::structures::Storey;

/// A place to sit, in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    /// Where the sitter's feet go, in world pixels.
    pub at: Vec2,
    /// The floor it is on.
    pub storey: Storey,
    /// The way the sitter faces along the ground, a unit step.
    pub faces: Vec2,
    /// Every way it may be faced, of which `faces` is one.
    pub ways: &'static [Vec2],
    /// What it is, by its `docs/itemdb` row.
    pub name: &'static str,
}

impl Seat {
    /// Where a body that gets up is put: off the seat the way it faced. A
    /// sitter is inside the piece's footprint, and a body started from inside
    /// one is pushed out wherever is nearest, which may be the far side.
    pub fn rise_to(&self) -> Vec2 {
        self.at + self.faces * RISE
    }

    /// Faced to the side `from` is on, as a body coming from there sits: a
    /// seat found under the cursor is faced from the pointer until then.
    pub fn faced_from(self, from: Vec2) -> Seat {
        Seat {
            faces: facing(self.ways, from - self.at),
            ..self
        }
    }
}

/// Clear of a bench's or a pew's footprint and a body's feet past it.
const RISE: f32 = TILE_SIZE as f32 * 0.5;

/// How far from a seat a body may be and still sit on it, in world pixels.
pub const REACH: f32 = TILE_SIZE as f32;

const ACROSS_X: &[Vec2] = &[Vec2::Y, Vec2::NEG_Y];
const ACROSS_Y: &[Vec2] = &[Vec2::X, Vec2::NEG_X];
const ANY_WAY: &[Vec2] = &[Vec2::NEG_Y, Vec2::X, Vec2::Y, Vec2::NEG_X];

/// Two to a tile's length, either side of its long middle.
const ALONG_X: &[(Vec2, &[Vec2])] = &[
    (Vec2::new(-0.25, 0.0), ACROSS_X),
    (Vec2::new(0.25, 0.0), ACROSS_X),
];
const ALONG_Y: &[(Vec2, &[Vec2])] = &[
    (Vec2::new(0.0, -0.25), ACROSS_Y),
    (Vec2::new(0.0, 0.25), ACROSS_Y),
];
/// Sat facing the wall it is laid against, a little toward it of the middle:
/// north, east, south, west, as `place.turned` lists them.
const BACKED: [&[(Vec2, &[Vec2])]; 4] = [
    &[
        (Vec2::new(-0.25, 0.05), &[Vec2::Y]),
        (Vec2::new(0.25, 0.05), &[Vec2::Y]),
    ],
    &[
        (Vec2::new(0.05, -0.25), &[Vec2::X]),
        (Vec2::new(0.05, 0.25), &[Vec2::X]),
    ],
    &[
        (Vec2::new(-0.25, -0.05), &[Vec2::NEG_Y]),
        (Vec2::new(0.25, -0.05), &[Vec2::NEG_Y]),
    ],
    &[
        (Vec2::new(-0.05, -0.25), &[Vec2::NEG_X]),
        (Vec2::new(-0.05, 0.25), &[Vec2::NEG_X]),
    ],
];
const ROUND: &[(Vec2, &[Vec2])] = &[(Vec2::ZERO, ANY_WAY)];

/// The seats a laid kit piece offers about its origin, in tiles, each with
/// the ways a sitter on it may face: by its `docs/itemdb` row's `place.seat`,
/// at the turn it was laid.
pub fn seats_of(piece: &str) -> &'static [(Vec2, &'static [Vec2])] {
    let Some((row, turn)) = placed_as(piece) else {
        return &[];
    };
    let Some(seat) = row.place.as_ref().and_then(|place| place.seat) else {
        return &[];
    };
    match PlaceSeat::try_from(seat) {
        Ok(PlaceSeat::Across) if turn % 2 == 0 => ALONG_X,
        Ok(PlaceSeat::Across) => ALONG_Y,
        Ok(PlaceSeat::Backed) => BACKED[turn % 4],
        Ok(PlaceSeat::Round) => ROUND,
        _ => &[],
    }
}

/// Which of `ways` a body come from `from` of a seat faces: the side it came
/// from, which is the side its legs go.
fn facing(ways: &[Vec2], from: Vec2) -> Vec2 {
    ways.iter()
        .copied()
        .max_by(|a, b| a.dot(from).total_cmp(&b.dot(from)))
        .unwrap_or(Vec2::NEG_Y)
}

/// How far out from a seat a table is looked for, in tiles: over the gap a
/// long table leaves its bench, short of the bench across it.
const TO_THE_TABLE: f32 = 0.75;

/// Whether `piece` is laid as a table, by its `docs/itemdb` row's tags.
fn is_table(piece: &str) -> bool {
    placed_as(piece).is_some_and(|(row, _)| row.tags.iter().any(|tag| tag == "table"))
}

/// One way alone, for a seat a table has decided.
fn only(way: Vec2) -> &'static [Vec2] {
    match (way.x.round() as i32, way.y.round() as i32) {
        (1, _) => &[Vec2::X],
        (-1, _) => &[Vec2::NEG_X],
        (_, 1) => &[Vec2::Y],
        _ => &[Vec2::NEG_Y],
    }
}

/// `ways` narrowed to the one that faces a table, if one is drawn up to the
/// seat: at a table a body sits to eat, whichever side it came from.
fn to_the_table(seat: Vec2, ways: &'static [Vec2], tables: &[(Vec2, Vec2)]) -> &'static [Vec2] {
    let out = TO_THE_TABLE * TILE_SIZE as f32;
    ways.iter()
        .find(|way| {
            let there = seat + **way * out;
            tables
                .iter()
                .any(|(low, high)| there.cmpge(*low).all() && there.cmple(*high).all())
        })
        .map_or(ways, |way| only(*way))
}

/// The nearest seat within [`REACH`] of a body at `at` on `storey` that
/// `taken` does not hold, faced to the table it is drawn up to, or else to
/// the side the body is on.
pub fn near(at: Vec2, storey: Storey, taken: impl Fn(Vec2) -> bool) -> Option<Seat> {
    let tile = TILE_SIZE as f32;
    let tables: Vec<(Vec2, Vec2)> =
        crate::furnished::near(at, storey, REACH + tile * 2.0, is_table)
            .into_iter()
            .filter_map(|(piece, origin)| {
                let (low, high) = crate::items::footprint_of(&piece)?;
                Some((origin + low * tile, origin + high * tile))
            })
            .collect();
    let seats: Vec<(Vec2, &'static [Vec2], &'static str)> =
        crate::furnished::near(at, storey, REACH + tile, |piece| {
            !seats_of(piece).is_empty()
        })
        .into_iter()
        .flat_map(|(piece, origin)| {
            let name = placed_as(&piece).map_or("", |(row, _)| row.name.as_str());
            seats_of(&piece)
                .iter()
                .map(move |(off, ways)| (origin + *off * tile, *ways, name))
        })
        .collect();
    seats
        .into_iter()
        .filter(|(seat, _, _)| seat.distance(at) <= REACH && !taken(*seat))
        .min_by(|(a, _, _), (b, _, _)| a.distance(at).total_cmp(&b.distance(at)))
        .map(|(seat, ways, name)| (seat, to_the_table(seat, ways, &tables), name))
        .map(|(seat, ways, name)| Seat {
            at: seat,
            storey,
            faces: facing(ways, at - seat),
            ways,
            name,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settlement::settlements;
    use crate::structures::houses;
    use bevy_math::IVec2;

    const TILE: f32 = TILE_SIZE as f32;

    #[test]
    fn a_bench_is_sat_facing_the_side_it_was_come_at_from() {
        assert_eq!(facing(ACROSS_X, Vec2::new(3.0, -10.0)), Vec2::NEG_Y);
        assert_eq!(facing(ACROSS_X, Vec2::new(-3.0, 10.0)), Vec2::Y);
        assert_eq!(facing(ACROSS_Y, Vec2::new(10.0, 3.0)), Vec2::X);
    }

    #[test]
    fn a_laid_piece_is_its_itemdb_row_whichever_way_it_was_turned() {
        let row = |piece| placed_as(piece).map(|(row, _)| row.r#ref.as_str());
        assert_eq!(row("bench_x"), Some("bench"));
        assert_eq!(row("bench_y"), Some("bench"));
        assert_eq!(row("ltable_y"), Some("long-table"));
        assert_eq!(row("stool"), Some("stool"));
        assert!(seats_of("ltable_x").is_empty(), "a table is not sat on");
    }

    #[test]
    fn a_bench_at_a_table_is_sat_facing_the_table_from_either_side() {
        let mut checked = 0;
        for house in houses() {
            for bench in house.plan.furnish.iter().filter(|f| f.piece == "bench_x") {
                let toward = [IVec2::Y, IVec2::NEG_Y].into_iter().find(|step| {
                    house.plan.furnish.iter().any(|f| {
                        f.storey == bench.storey
                            && f.tile == bench.tile + *step
                            && f.piece.starts_with("ltable")
                    })
                });
                let Some(toward) = toward else {
                    continue;
                };
                let middle = (bench.tile.as_vec2() + Vec2::splat(0.5)) * TILE;
                let at = house.origin() + middle;
                let storey = Storey(bench.storey);
                for side in [1.0, -1.0] {
                    let from = at + Vec2::new(0.0, side * 0.4 * TILE);
                    let Some(seat) = near(from, storey, |_| false) else {
                        continue;
                    };
                    let faced = seat.faced_from(from);
                    assert_eq!(
                        faced.faces,
                        toward.as_vec2(),
                        "{}: a bench sat facing away from its table",
                        house.id
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 0, "no bench drawn up to a long table anywhere");
    }

    #[test]
    fn a_pew_is_only_sat_facing_west() {
        for (_, ways) in seats_of("pew_y") {
            assert_eq!(facing(ways, Vec2::X), Vec2::NEG_X);
        }
    }

    #[test]
    fn a_body_getting_up_is_put_clear_of_the_bench() {
        let seat = Seat {
            at: Vec2::ZERO,
            storey: Storey::GROUND,
            faces: Vec2::NEG_Y,
            ways: ACROSS_X,
            name: "Bench",
        };
        assert!(seat.rise_to().y < -0.25 * TILE);
    }

    #[test]
    fn a_bench_in_a_square_is_found_beside_it() {
        let (piece, origin) = settlements()
            .iter()
            .flat_map(|settlement| &settlement.props)
            .find(|prop| prop.piece == "bench_x")
            .map(|prop| (prop.piece.as_str(), prop.at * TILE))
            .expect("a bench on some settlement's open ground");
        let from = origin + Vec2::new(0.2 * TILE, -0.6 * TILE);
        let seat = near(from, Storey::GROUND, |_| false).expect("its seat");
        assert_eq!(
            seat.faces,
            Vec2::NEG_Y,
            "{piece} sat facing away from where it was come at"
        );
        assert!(seat.at.distance(origin) < 0.5 * TILE);
        assert_eq!(seat.name, "Bench");
        let far_side = seat.faced_from(seat.at + Vec2::new(0.0, TILE));
        assert_eq!(far_side.faces, Vec2::Y, "re-faced from the far side");
    }

    #[test]
    fn a_taken_seat_is_passed_over_for_the_next() {
        let origin = settlements()
            .iter()
            .flat_map(|settlement| &settlement.props)
            .find(|prop| prop.piece == "bench_x")
            .map(|prop| prop.at * TILE)
            .expect("a bench");
        let from = origin + Vec2::new(0.25 * TILE, -0.4 * TILE);
        let first = near(from, Storey::GROUND, |_| false).expect("a seat").at;
        let next = near(from, Storey::GROUND, |seat| seat == first).expect("the other seat");
        assert_ne!(first, next.at);
    }

    #[test]
    fn a_bench_indoors_is_found_on_its_storey() {
        let (at, storey) = houses()
            .find_map(|house| {
                house
                    .plan
                    .furnish
                    .iter()
                    .find(|furnish| furnish.piece.starts_with("bench_"))
                    .map(|furnish| {
                        let middle = furnish.tile.as_vec2() + Vec2::splat(0.5);
                        (house.origin() + middle * TILE, Storey(furnish.storey))
                    })
            })
            .expect("a house with a bench in it");
        let seat = near(at + Vec2::new(0.0, 0.1), storey, |_| false).expect("its seat");
        assert_eq!(seat.storey, storey);
        assert!(near(at, Storey(storey.0 + 1), |_| false).is_none_or(|other| other.at != seat.at));
    }
}
