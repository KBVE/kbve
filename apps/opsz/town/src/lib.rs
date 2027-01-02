pub const WIDTH: i32 = 96;
pub const HEIGHT: i32 = 64;
/// Where players come in, on the road.
pub const START: (i32, i32) = (23, 15);
pub const STOREY_HEIGHT: f32 = 3.2;
pub const LEVEL_HOUSE: usize = 1;
pub const BASEMENT_WELL: (i32, i32) = (32, 7);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stair {
    pub floor: i32,
    pub tile: (i32, i32),
    pub dest_floor: i32,
    pub dest_tile: (i32, i32),
}

pub const STAIRS: [Stair; 4] = [
    Stair {
        floor: 0,
        tile: (37, 5),
        dest_floor: 1,
        dest_tile: (37, 5),
    },
    Stair {
        floor: 1,
        tile: (37, 5),
        dest_floor: 0,
        dest_tile: (37, 5),
    },
    Stair {
        floor: 0,
        tile: (31, 7),
        dest_floor: -1,
        dest_tile: (31, 7),
    },
    Stair {
        floor: -1,
        tile: (31, 7),
        dest_floor: 0,
        dest_tile: (31, 7),
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Cell {
    Grass = 0,
    Road = 1,
    Pavement = 2,
    Floor = 3,
    Wall = 4,
}

/// A house by its outer walls, with one doorway in them.
#[derive(Clone, Copy, Debug)]
pub struct House {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub door: (i32, i32),
}

impl House {
    pub fn holds(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    fn edge(&self, x: i32, y: i32) -> bool {
        self.holds(x, y)
            && (x == self.x || y == self.y || x == self.x + self.w - 1 || y == self.y + self.h - 1)
    }
}

pub const HOUSES: [House; 10] = [
    House {
        x: 6,
        y: 3,
        w: 9,
        h: 8,
        door: (10, 10),
    },
    House {
        x: 29,
        y: 2,
        w: 11,
        h: 9,
        door: (34, 10),
    },
    House {
        x: 16,
        y: 21,
        w: 11,
        h: 8,
        door: (21, 21),
    },
    House {
        x: 52,
        y: 3,
        w: 11,
        h: 8,
        door: (57, 10),
    },
    House {
        x: 51,
        y: 22,
        w: 12,
        h: 9,
        door: (56, 22),
    },
    House {
        x: 26,
        y: 35,
        w: 12,
        h: 9,
        door: (31, 35),
    },
    House {
        x: 76,
        y: 3,
        w: 11,
        h: 8,
        door: (81, 10),
    },
    House {
        x: 76,
        y: 22,
        w: 12,
        h: 9,
        door: (81, 22),
    },
    House {
        x: 9,
        y: 50,
        w: 10,
        h: 9,
        door: (14, 50),
    },
    House {
        x: 51,
        y: 49,
        w: 12,
        h: 9,
        door: (56, 49),
    },
];

/// Trees are shared scenery: their trunks stop movement and block sight.
pub const TREES: [(i32, i32); 59] = [
    (2, 3),
    (3, 9),
    (19, 4),
    (24, 7),
    (43, 4),
    (45, 10),
    (5, 21),
    (9, 26),
    (12, 30),
    (30, 24),
    (34, 29),
    (42, 22),
    (45, 29),
    (20, 11),
    (27, 12),
    (15, 11),
    (37, 12),
    (6, 12),
    (49, 3),
    (68, 3),
    (64, 8),
    (50, 11),
    (67, 12),
    (54, 19),
    (64, 21),
    (69, 25),
    (46, 29),
    (65, 31),
    (59, 36),
    (69, 39),
    (44, 43),
    (20, 42),
    (9, 40),
    (3, 45),
    (51, 45),
    (29, 46),
    (75, 4),
    (90, 5),
    (70, 10),
    (93, 12),
    (73, 20),
    (91, 21),
    (89, 27),
    (74, 33),
    (84, 35),
    (93, 37),
    (71, 41),
    (78, 42),
    (88, 43),
    (94, 49),
    (70, 53),
    (80, 56),
    (90, 58),
    (6, 53),
    (23, 53),
    (32, 57),
    (42, 52),
    (46, 61),
    (62, 62),
];

pub fn inside(x: i32, y: i32) -> bool {
    x >= 0 && y >= 0 && x < WIDTH && y < HEIGHT
}

pub fn cell(x: i32, y: i32) -> Cell {
    if let Some(house) = HOUSES.iter().find(|h| h.holds(x, y)) {
        return if house.edge(x, y) && house.door != (x, y) {
            Cell::Wall
        } else {
            Cell::Floor
        };
    }
    match y {
        14..=17 => Cell::Road,
        13 | 18 => Cell::Pavement,
        _ => Cell::Grass,
    }
}

pub fn blocked(x: i32, y: i32) -> bool {
    !inside(x, y) || cell(x, y) == Cell::Wall || TREES.contains(&(x, y)) || (x, y) == BASEMENT_WELL
}

pub fn blocked_floor(floor: i32, x: i32, y: i32) -> bool {
    match floor {
        0 => blocked(x, y),
        -1 | 1 => !HOUSES[LEVEL_HOUSE].holds(x, y) || cell(x, y) == Cell::Wall,
        _ => true,
    }
}

/// Whether nothing stands between two tiles. It is the same from either end.
pub fn sees(a: (i32, i32), b: (i32, i32)) -> bool {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let steps = dx.abs().max(dy.abs()) * 4;
    (1..steps).all(|i| {
        let at = |from: i32, by: i32| {
            (from as f32 + by as f32 * i as f32 / steps as f32 + 0.5).floor() as i32
        };
        !blocked(at(a.0, dx), at(a.1, dy))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_house_can_be_entered() {
        for h in HOUSES {
            let (x, y) = h.door;
            assert!(h.edge(x, y) && !blocked(x, y), "{h:?}");
            let out = if y == h.y { y - 1 } else { y + 1 };
            let back = if y == h.y { y + 1 } else { y - 1 };
            assert!(!blocked(x, out) && !blocked(x, back), "{h:?}");
        }
    }

    #[test]
    fn players_come_in_on_the_road() {
        assert_eq!(cell(START.0, START.1), Cell::Road);
    }

    #[test]
    fn walls_hide_and_doorways_do_not() {
        let h = HOUSES[0];
        let (x, y) = h.door;
        assert!(sees((x, y - 2), (x, y + 3)));
        assert!(!sees((x + 2, y - 2), (x + 2, y + 2)));
        assert!(blocked(-1, 4) && blocked(WIDTH, 4));
    }

    #[test]
    fn sight_goes_both_ways() {
        for a in 0..WIDTH * HEIGHT {
            let a = (a % WIDTH, a / WIDTH);
            for b in [(8, 6), (34, 12), START] {
                assert_eq!(sees(a, b), sees(b, a), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn trees_stand_on_grass_and_block_a_tile() {
        for (i, &(x, y)) in TREES.iter().enumerate() {
            assert!(inside(x, y) && cell(x, y) == Cell::Grass);
            assert!(blocked(x, y));
            assert!(!TREES[..i].contains(&(x, y)));
        }
    }

    #[test]
    fn stairs_connect_walkable_rooms_and_return() {
        assert!(blocked(BASEMENT_WELL.0, BASEMENT_WELL.1));
        assert!(!blocked_floor(-1, BASEMENT_WELL.0, BASEMENT_WELL.1));
        for stair in STAIRS {
            assert!(!blocked_floor(stair.floor, stair.tile.0, stair.tile.1));
            assert!(!blocked_floor(
                stair.dest_floor,
                stair.dest_tile.0,
                stair.dest_tile.1
            ));
            assert!(STAIRS.iter().any(|other| {
                other.floor == stair.dest_floor
                    && other.tile == stair.dest_tile
                    && other.dest_floor == stair.floor
                    && other.dest_tile == stair.tile
            }));
        }
        assert!(blocked_floor(1, START.0, START.1));
        assert!(blocked_floor(-1, START.0, START.1));
    }
}
