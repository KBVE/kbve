//! The realm drawn from its drainage, and as the ground lays it from that, to
//! `RAREICON_DRAINAGE_MAP`, a directory: `drainage.png` and `world.png`, and
//! the ground laid round the best harbour sites, a tile a pixel, as
//! `harbour-*.png`.
//!
//! `RAREICON_DRAINAGE_MAP=/some/dir cargo test --release -p rareicon_world
//! --lib -- --ignored the_realm_drawn --nocapture`

use bevy_math::{IVec2, Vec2};

use super::{CELL, Drainage, Params, Water};
use crate::settle::{Kind, REGION};

/// Tiles a pixel.
const PX: f32 = 2.0;
/// Tiles either side of a river's edge it is drawn out to, so a river three
/// tiles wide is still a line at two tiles a pixel. The same for both maps.
const WIDEN: f32 = 1.0;
/// How steep the light reads the ground: a level is two tiles of wall.
const STEEP: f32 = 14.0;

const RIVER: [u8; 3] = [38, 92, 190];
const LAKE: [u8; 3] = [56, 118, 196];
const TERMINAL: [u8; 3] = [44, 140, 150];
const SEA: [u8; 3] = [24, 52, 120];
const SHALLOWS: [u8; 3] = [52, 104, 150];
const HARBOUR: [u8; 3] = [255, 80, 200];
const RIDGE: [u8; 3] = [52, 36, 28];

/// What a canvas shows: tiles round its middle either way, and tiles a pixel.
#[derive(Clone, Copy)]
struct View {
    middle: Vec2,
    half: f32,
    px: f32,
}

impl View {
    fn realm(half: i32) -> View {
        View {
            middle: Vec2::ZERO,
            half: half as f32,
            px: PX,
        }
    }

    fn side(&self) -> i32 {
        (2.0 * self.half / self.px) as i32
    }

    fn tile(&self, x: i32, y: i32) -> Vec2 {
        let side = self.side();
        self.middle - Vec2::splat(self.half)
            + Vec2::new(x as f32 + 0.5, (side - 1 - y) as f32 + 0.5) * self.px
    }
}

struct Canvas {
    side: i32,
    view: View,
    rgb: Vec<u8>,
}

impl Canvas {
    fn put(&mut self, x: i32, y: i32, colour: [u8; 3]) {
        if (0..self.side).contains(&x) && (0..self.side).contains(&y) {
            let at = ((y * self.side + x) * 3) as usize;
            self.rgb[at..at + 3].copy_from_slice(&colour);
        }
    }

    fn pixel(&self, tile: Vec2) -> (i32, i32) {
        let at = (tile - self.view.middle + Vec2::splat(self.view.half)) / self.view.px;
        (at.x.floor() as i32, self.side - 1 - at.y.floor() as i32)
    }

    fn text(&mut self, x: i32, y: i32, scale: i32, words: &str, colour: [u8; 3]) {
        for (pass, ink) in [(true, [0, 0, 0]), (false, colour)] {
            for (k, letter) in words.chars().enumerate() {
                let rows = glyph(letter.to_ascii_uppercase());
                for (row, bits) in rows.iter().enumerate() {
                    for column in 0..5 {
                        if bits >> (4 - column) & 1 == 0 {
                            continue;
                        }
                        let (px, py) =
                            (x + (k as i32 * 6 + column) * scale, y + row as i32 * scale);
                        for dy in 0..scale {
                            for dx in 0..scale {
                                if pass {
                                    for (ox, oy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                                        self.put(px + dx + ox, py + dy + oy, ink);
                                    }
                                } else {
                                    self.put(px + dx, py + dy, ink);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn glyph(letter: char) -> [u8; 7] {
    match letter {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 17, 25, 21, 19, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 21, 10],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0'..='9' => {
            const DIGITS: [[u8; 7]; 10] = [
                [14, 17, 19, 21, 25, 17, 14],
                [4, 12, 4, 4, 4, 4, 14],
                [14, 17, 1, 2, 4, 8, 31],
                [30, 1, 1, 14, 1, 1, 30],
                [2, 6, 10, 18, 31, 2, 2],
                [31, 16, 30, 1, 1, 17, 14],
                [6, 8, 16, 30, 17, 17, 14],
                [31, 1, 2, 4, 8, 8, 8],
                [14, 17, 17, 14, 17, 17, 14],
                [14, 17, 17, 15, 1, 2, 12],
            ];
            DIGITS[letter as usize - '0' as usize]
        }
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '.' => [0, 0, 0, 0, 0, 12, 12],
        _ => [0; 7],
    }
}

fn ground(level: f32) -> [f32; 3] {
    const STOPS: [(f32, [f32; 3]); 7] = [
        (0.0, [62.0, 104.0, 58.0]),
        (1.5, [96.0, 136.0, 70.0]),
        (3.0, [150.0, 160.0, 96.0]),
        (4.0, [168.0, 146.0, 100.0]),
        (5.0, [132.0, 112.0, 96.0]),
        (6.0, [150.0, 148.0, 146.0]),
        (7.0, [236.0, 236.0, 240.0]),
    ];
    let next = STOPS
        .iter()
        .position(|(at, _)| *at > level)
        .unwrap_or(STOPS.len() - 1)
        .max(1);
    let ((a, low), (b, high)) = (STOPS[next - 1], STOPS[next]);
    let t = ((level - a) / (b - a)).clamp(0.0, 1.0);
    [0, 1, 2].map(|k| low[k] + (high[k] - low[k]) * t)
}

/// Every pixel's ground, lit from the north-west, with its still water and its
/// rivers over it.
fn paint(
    view: View,
    level: impl Fn(Vec2) -> f32 + Sync,
    still: impl Fn(Vec2) -> Option<[u8; 3]> + Sync,
    river: impl Fn(Vec2) -> f32 + Sync,
) -> Canvas {
    let side = view.side();
    let rows: Vec<Vec<u8>> = std::thread::scope(|scope| {
        let bands = 16;
        let tasks: Vec<_> = (0..bands)
            .map(|band| {
                let (level, still, river) = (&level, &still, &river);
                scope.spawn(move || {
                    let mut out = Vec::new();
                    for y in (band * side / bands)..((band + 1) * side / bands) {
                        for x in 0..side {
                            let at = view.tile(x, y);
                            let colour = if river(at) > -WIDEN {
                                RIVER
                            } else if let Some(water) = still(at) {
                                water
                            } else {
                                let gx =
                                    (level(at + Vec2::X * 2.0) - level(at - Vec2::X * 2.0)) / 4.0;
                                let gy =
                                    (level(at + Vec2::Y * 2.0) - level(at - Vec2::Y * 2.0)) / 4.0;
                                let normal =
                                    bevy_math::Vec3::new(-gx * STEEP, -gy * STEEP, 1.0).normalize();
                                let light = bevy_math::Vec3::new(-1.0, 1.0, 1.4).normalize();
                                let lit = (0.45 + 0.75 * normal.dot(light)).clamp(0.25, 1.25);
                                ground(level(at)).map(|c| (c * lit).clamp(0.0, 255.0) as u8)
                            };
                            out.extend(colour);
                        }
                    }
                    out
                })
            })
            .collect();
        tasks.into_iter().map(|task| task.join().unwrap()).collect()
    });
    Canvas {
        side,
        view,
        rgb: rows.concat(),
    }
}

/// The hand-placed settlements, named, Rareford in gold; the generated
/// places as dots by size.
fn settle(canvas: &mut Canvas) {
    let view = canvas.view;
    let low = ((view.middle - Vec2::splat(view.half)) / REGION as f32)
        .floor()
        .as_ivec2();
    let high = ((view.middle + Vec2::splat(view.half)) / REGION as f32)
        .ceil()
        .as_ivec2();
    for y in low.y..high.y {
        for x in low.x..high.x {
            let region = IVec2::new(x, y);
            if crate::settle_gen::site_of(region).is_none() {
                continue;
            }
            let node = crate::settle::node(region);
            if (node.at - view.middle).abs().max_element() >= view.half {
                continue;
            }
            let (radius, colour) = match node.kind {
                Kind::Town => (4, [250, 70, 60]),
                Kind::Village => (2, [250, 160, 60]),
                Kind::Hamlet => (1, [250, 230, 160]),
                Kind::Crossroads => continue,
            };
            let (px, py) = canvas.pixel(node.at);
            for dy in -radius - 1..=radius + 1 {
                for dx in -radius - 1..=radius + 1 {
                    let ring = dx * dx + dy * dy;
                    if ring <= radius * radius {
                        canvas.put(px + dx, py + dy, colour);
                    } else if ring <= (radius + 1) * (radius + 1) {
                        canvas.put(px + dx, py + dy, [0, 0, 0]);
                    }
                }
            }
        }
    }
    for row in crate::settlement::settlements() {
        let rareford = row.slug == "rareford";
        let colour = if rareford {
            [255, 210, 40]
        } else {
            [255, 255, 255]
        };
        let (x0, y1) = canvas.pixel(row.origin.as_vec2());
        let (x1, y0) = canvas.pixel((row.origin + row.extent).as_vec2());
        for x in x0..=x1 {
            canvas.put(x, y0, colour);
            canvas.put(x, y1, colour);
        }
        for y in y0..=y1 {
            canvas.put(x0, y, colour);
            canvas.put(x1, y, colour);
        }
        let scale = if rareford { 2 } else { 1 };
        canvas.text(x1 + 4, y0, scale, &row.name, colour);
    }
}

fn ridgelines(canvas: &mut Canvas, drainage: &Drainage) {
    for y in 1..drainage.side() - 1 {
        for x in 1..drainage.side() - 1 {
            let cell = IVec2::new(x, y);
            let here = drainage.elevation(cell);
            let crest = [IVec2::X, IVec2::Y, IVec2::ONE, IVec2::new(1, -1)]
                .iter()
                .filter(|way| {
                    drainage.elevation(cell + *way) < here && drainage.elevation(cell - *way) < here
                })
                .count()
                >= 2;
            if drainage.relief(cell) > 1.2
                && drainage.flow(cell) <= 1.0
                && crest
                && drainage.water(cell) != Water::Sea
            {
                let (px, py) = canvas.pixel(drainage.middle(cell));
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    canvas.put(px + dx, py + dy, RIDGE);
                }
            }
        }
    }
}

/// Each harbour site, a ring on its shore and a line out to its water.
fn harbours(canvas: &mut Canvas, drainage: &Drainage) {
    for (k, harbour) in drainage.harbours().iter().enumerate() {
        let (px, py) = canvas.pixel(harbour.at);
        let (wx, wy) = canvas.pixel(harbour.water + harbour.facing * 12.0);
        let steps = (wx - px).abs().max((wy - py).abs()).max(1);
        for step in 0..=steps {
            let x = px + (wx - px) * step / steps;
            let y = py + (wy - py) * step / steps;
            canvas.put(x, y, HARBOUR);
            canvas.put(x + 1, y, HARBOUR);
        }
        for dy in -6..=6i32 {
            for dx in -6..=6i32 {
                let ring = dx * dx + dy * dy;
                if (20..=36).contains(&ring) {
                    canvas.put(px + dx, py + dy, HARBOUR);
                } else if (37..=49).contains(&ring) {
                    canvas.put(px + dx, py + dy, [0, 0, 0]);
                }
            }
        }
        let kind = if harbour.river { "R" } else { "B" };
        canvas.text(px + 8, py - 3, 1, &format!("H{k}{kind}"), HARBOUR);
    }
}

fn save(canvas: &Canvas, to: &std::path::Path) {
    std::fs::write(
        to,
        crate::png::encode(canvas.side as u32, canvas.side as u32, &canvas.rgb),
    )
    .unwrap();
}

/// The world as it is laid over `view`: its levels lit, its ponds, rivers,
/// lakes and the sea by depth, and its places.
fn world(view: View) -> Canvas {
    let still = |at: Vec2| {
        let tile = at.floor().as_ivec2();
        match crate::terrain::is_water(tile) {
            false => None,
            true if crate::coast::is_sea(tile) => match crate::coast::is_deep(tile) {
                true => Some(SEA),
                false => Some(SHALLOWS),
            },
            true => Some(LAKE),
        }
    };
    let level = |at: Vec2| crate::height::height(at.floor().as_ivec2()) as f32 + 0.5;
    let mut canvas = paint(view, level, still, crate::river::edge);
    if view.px <= 1.0 {
        let side = canvas.side;
        for y in 0..side {
            for x in 0..side {
                let tile = view.tile(x, y).floor().as_ivec2();
                if crate::height::is_face(tile) {
                    canvas.put(x, y, [120, 112, 100]);
                } else if crate::terrain::footing_at(tile) == crate::terrain::Footing::Sand {
                    canvas.put(x, y, [222, 204, 150]);
                }
            }
        }
    }
    settle(&mut canvas);
    canvas
}

#[test]
#[ignore]
fn the_realm_drawn() {
    let Ok(to) = std::env::var("RAREICON_DRAINAGE_MAP") else {
        return;
    };
    let to = std::path::PathBuf::from(to);
    std::fs::create_dir_all(&to).unwrap();
    let params = Params::realm();
    let half = params.half;

    let started = std::time::Instant::now();
    let drainage = super::realm();
    println!("built in {:?}", started.elapsed());
    let still = |at: Vec2| match drainage.water_at(at) {
        Water::Land => None,
        Water::Lake => Some(LAKE),
        Water::Terminal => Some(TERMINAL),
        Water::Sea => Some(SEA),
    };
    let mut canvas = paint(
        View::realm(half),
        |at| drainage.elevation_at(at),
        still,
        |at| drainage.edge(at),
    );
    ridgelines(&mut canvas, drainage);
    settle(&mut canvas);
    harbours(&mut canvas, drainage);
    canvas.text(
        8,
        8,
        2,
        &format!("DRAINAGE - CELL {CELL} TILES"),
        [255, 255, 255],
    );
    save(&canvas, &to.join("drainage.png"));

    let started = std::time::Instant::now();
    let mut canvas = world(View::realm(half));
    harbours(&mut canvas, drainage);
    canvas.text(8, 8, 2, "THE WORLD - AS IT IS LAID", [255, 255, 255]);
    save(&canvas, &to.join("world.png"));
    println!("the world drawn in {:?}", started.elapsed());

    for (k, harbour) in drainage.harbours().iter().enumerate() {
        println!(
            "harbour {k}: shore {} water {} facing {} shelter {:.2} river {}",
            harbour.at.round(),
            harbour.water.round(),
            harbour.facing,
            harbour.shelter,
            harbour.river
        );
    }
    // The coast where it stands highest over the sea within a walk of the spawn: a cliffed one.
    let cliff = (0..drainage.elevation.len())
        .map(|at| drainage.cell(at))
        .filter(|cell| {
            drainage.water(*cell) == Water::Land
                && drainage.middle(*cell).length() < 1100.0
                && super::AROUND.iter().any(|step| {
                    drainage
                        .index(*cell + *step)
                        .is_some_and(|next| drainage.water[next] == Water::Sea)
                })
        })
        .max_by(|a, b| {
            let high = |cell: &IVec2| drainage.rise_at(drainage.middle(*cell));
            high(a).total_cmp(&high(b))
        });
    if let Some(cell) = cliff {
        let at = drainage.middle(cell);
        println!("cliffed coast at {}", at.round());
        let mut canvas = world(View {
            middle: at,
            half: 200.0,
            px: 1.0,
        });
        canvas.text(
            6,
            6,
            1,
            &format!("CLIFFED COAST AT {}", at.round()),
            [255, 255, 255],
        );
        save(&canvas, &to.join("cliff.png"));
    }
    let mut picked: Vec<(usize, &super::Harbour)> = Vec::new();
    picked.extend(
        drainage
            .harbours()
            .iter()
            .enumerate()
            .find(|(_, h)| h.river),
    );
    picked.extend(
        drainage
            .harbours()
            .iter()
            .enumerate()
            .find(|(_, h)| !h.river),
    );
    for (k, harbour) in picked {
        let view = View {
            middle: harbour.at,
            half: 200.0,
            px: 1.0,
        };
        let mut canvas = world(view);
        harbours(&mut canvas, drainage);
        let kind = if harbour.river { "RIVER MOUTH" } else { "BAY" };
        canvas.text(
            6,
            6,
            1,
            &format!("H{k} {kind} AT {}", harbour.at.round()),
            [255, 255, 255],
        );
        save(&canvas, &to.join(format!("harbour-{k}.png")));
    }
}
