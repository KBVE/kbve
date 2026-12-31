//! A plateau's edges drawn as the cliff lab draws them, at three times the ground's detail.
//!
//! The lab's stones are not tiles: a side's band stands out over the drop by a wave read in world
//! pixels, piles two and three deep where the wave says so, and bends round a corner on an arc, so
//! no two stretches of edge are alike. A shared tileset cannot hold that. So each chunk is drawn
//! whole, from a margin of world round it wide enough that the pieces either side of a seam come
//! out the same from both chunks, and the tiles that have stone on them are handed over as that
//! chunk's own tileset.
//!
//! Laid out as the lab is, with `y` running south, so the port can be read against it line for
//! line; and the lab's own names, for the same reason.
//!
//! Nothing draws it at the moment: it was handed to the 2D tilemap, which the isometric view does
//! not draw, and its stones are still to be laid over the iso ground's own rims.
#![allow(
    dead_code,
    reason = "kept to be laid over the isometric ground's rims; drawn by nothing until then"
)]

use std::f32::consts::FRAC_PI_2;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use rareicon_world::height::{height, is_face};
use rareicon_world::noise::{hash, unit};

use crate::world::chunk::{CHUNK_TILES, ChunkCoord};
use crate::world::stonework;
use crate::world::terrain::{CLIFF_DARK, CLIFF_HIGHLIGHT, CLIFF_LIGHT, CLIFF_MID, CLIFF_SHADOW};

/// Pixels to a tile.
const C: i32 = stonework::CELL as i32;

/// How much heavier than the lab the band is laid: it was settled zoomed in, and at the game's
/// own distance its stones did not carry.
const HEAVIER: f32 = 1.8;

const fn heavier(lab: f32) -> f32 {
    lab * HEAVIER
}

/// Pixels a flank's stones stand out over the ground below it, and more where it bulges.
const WANDER: f32 = heavier(12.0);
const BULGE: f32 = heavier(10.0);
/// Pixels the second row of stones always sits inside the first, and more where the edge is heavy.
const DEEP: f32 = heavier(7.0);
const THICK: f32 = heavier(9.0);
/// Pixels of shadow thrown on the ground beside a flank: heavier by half as much, as it is light
/// and not stone.
const SHADE: f32 = 12.0 * (1.0 + (HEAVIER - 1.0) / 2.0);
/// Pixels of a cliff's face seen at the drop, in front of the cobbles on its top.
const FACE_BASE: f32 = heavier(7.0);
const FACE_MORE: f32 = heavier(5.0);
/// A drop of two levels is a taller cliff than one, and its lip is heavier.
const DROP_HEAVIER: f32 = 0.4;
/// A back edge is seen from above its lip with the drop hidden behind it, so its stones stand out
/// less; but they tumble out over the lip onto the ground below, which shows it is a cliff.
const NORTH_SCALE: f32 = 0.8;
const NORTH_PUSH: f32 = 1.8;
/// Pixels an inside corner's stones reach in at most.
const INNER_MOST: i32 = heavier(20.0) as i32;
/// Pixels of radius a plateau's outer corner is rounded to. Under a tile, or the arc is all of it.
const CORNER: i32 = {
    let r = heavier(26.0) as i32;
    if r < C - 1 { r } else { C - 1 }
};
/// Pixels a wall's open end is rounded back by at its top.
const WALL_END: f32 = 14.0;

/// Tiles across a piece of edge: the ground below, the edge's own tile, and one more of the plateau,
/// which the lab's band never reached but a heavier one does.
const WIDE: i32 = 3;

/// Tiles of world drawn round a chunk: further than any piece reaches from the tile it is drawn
/// for, which is a run of four along an edge and one either side of it, and a back diagonal's run.
const MARGIN: i32 = 8;

type Px = [u8; 4];
const CLEAR: Px = [0, 0, 0, 0];

/// An RGBA picture, rows from the top.
#[derive(Clone)]
struct Tex {
    w: i32,
    h: i32,
    px: Vec<Px>,
}

impl Tex {
    fn new(w: i32, h: i32) -> Self {
        Self {
            w,
            h,
            px: vec![CLEAR; (w * h) as usize],
        }
    }

    fn from(w: u32, px: Vec<Px>) -> Self {
        let w = w as i32;
        let h = px.len() as i32 / w;
        Self { w, h, px }
    }

    fn get(&self, x: i32, y: i32) -> Px {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return CLEAR;
        }
        self.px[(y * self.w + x) as usize]
    }

    fn put(&mut self, x: i32, y: i32, p: Px) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        self.px[(y * self.w + x) as usize] = p;
    }

    fn map(&self, w: i32, h: i32, from: impl Fn(i32, i32) -> (i32, i32)) -> Self {
        let mut out = Self::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let (fx, fy) = from(x, y);
                out.put(x, y, self.get(fx, fy));
            }
        }
        out
    }

    fn transpose(&self) -> Self {
        self.map(self.h, self.w, |x, y| (y, x))
    }

    /// Left for right.
    fn mirror(&self) -> Self {
        let w = self.w;
        self.map(self.w, self.h, |x, y| (w - 1 - x, y))
    }

    /// Top for bottom.
    fn flip(&self) -> Self {
        let h = self.h;
        self.map(self.w, self.h, |x, y| (x, h - 1 - y))
    }

    /// A quarter turn clockwise.
    fn rotate_270(&self) -> Self {
        let h = self.h;
        self.map(self.h, self.w, |x, y| (y, h - 1 - x))
    }

    fn crop(&self, x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        self.map(x1 - x0, y1 - y0, |x, y| (x + x0, y + y0))
    }

    /// Laid over this one with its top-left at `(ax, ay)`.
    fn over(&mut self, top: &Tex, ax: i32, ay: i32) {
        for y in 0..top.h {
            for x in 0..top.w {
                let s = top.get(x, y);
                if s[3] == 0 {
                    continue;
                }
                let (tx, ty) = (ax + x, ay + y);
                if tx < 0 || ty < 0 || tx >= self.w || ty >= self.h {
                    continue;
                }
                let d = self.get(tx, ty);
                self.put(tx, ty, blend(s, d));
            }
        }
    }
}

fn blend(s: Px, d: Px) -> Px {
    if s[3] == 255 || d[3] == 0 {
        return s;
    }
    let sa = s[3] as f32 / 255.0;
    let da = d[3] as f32 / 255.0;
    let a = sa + da * (1.0 - sa);
    let c = |i: usize| ((s[i] as f32 * sa + d[i] as f32 * da * (1.0 - sa)) / a).round() as u8;
    [c(0), c(1), c(2), (a * 255.0).round() as u8]
}

fn scaled(p: Px, f: f32) -> Px {
    let c = |i: usize| (p[i] as f32 * f) as u8;
    [c(0), c(1), c(2), 255]
}

fn stone(p: Px) -> bool {
    p[3] != 0 && (p[1] as i32 - p[0] as i32) < 40
}

/// The stone everything is drawn from, made once.
struct Art {
    rim: Tex,
    inner: Tex,
    /// The walls' face, two courses tall.
    wall: Tex,
    /// The face turned so each stone's lit top is toward the plateau and its face toward the drop,
    /// as a wall is seen from the side it faces.
    wall_side: Tex,
    crevice: [Px; 3],
}

impl Art {
    fn make() -> Self {
        let rim = Tex::from(stonework::CELL, stonework::cobbles(0x1D));
        let inner = Tex::from(stonework::CELL, stonework::cobbles(0x5B));
        let wall = slabs(0x42);
        let wall_side = wall.rotate_270();
        let mut tones: Vec<Px> = rim.px.iter().copied().filter(|p| stone(*p)).collect();
        tones.sort_by_key(|p| p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32);
        let at = |q: f32| tones[(q * (tones.len() - 1) as f32) as usize];
        Self {
            rim,
            inner,
            wall,
            wall_side,
            crevice: [at(0.08), at(0.22), at(0.38)],
        }
    }
}

/// Dark to light.
const TONES: [[u8; 3]; 5] = [
    CLIFF_SHADOW,
    CLIFF_DARK,
    CLIFF_MID,
    CLIFF_LIGHT,
    CLIFF_HIGHLIGHT,
];

/// Slabs across a wall's four tiles and down its two, and how far each strays from its place.
const SLABS_ACROSS: i32 = 13;
const SLABS_DOWN: i32 = 5;
const SLAB_JITTER: f32 = 0.28;

/// How square a slab is: nought round, one a box.
const SLAB_SQUARE: f32 = 0.7;

/// Pixels of a slab's top caught by the sun, of its foot in its own shade, and of its west and
/// east sides lit and shaded.
const BEVEL_TOP: f32 = 6.0;
const BEVEL_FOOT: f32 = 4.0;
const BEVEL_SIDE: f32 = 3.0;

/// A wall's face, as the lab's walls were laid: upright slabs in staggered courses, irregular in
/// size and rounded at the corners, each lit along its top and its west side and shaded along its
/// foot and its east side, with a dark joint round every one, so each reads as a block standing
/// out of the wall. Four tiles across and two down, repeating both ways, so a wall runs on without
/// a seam.
fn slabs(seed: u32) -> Tex {
    let (w, h) = (4 * C, 2 * C);
    let cell = Vec2::new(w as f32 / SLABS_ACROSS as f32, h as f32 / SLABS_DOWN as f32);
    let size = Vec2::new(w as f32, h as f32);
    let roll = |a: i32, b: i32, salt: u32| {
        unit(hash(IVec2::new(a, b) ^ IVec2::splat((seed ^ salt) as i32)))
    };
    let centre = |i: i32, j: i32| {
        let (i, j) = (i.rem_euclid(SLABS_ACROSS), j.rem_euclid(SLABS_DOWN));
        // Every other course set off by half a slab, as laid stone is.
        let offset = if j % 2 == 1 { 0.5 } else { 0.0 };
        let jitter = Vec2::new(roll(i, j, 0x11) - 0.5, roll(i, j, 0x23) - 0.5) * 2.0 * SLAB_JITTER;
        (Vec2::new(i as f32 + 0.5 + offset, j as f32 + 0.5) + jitter) * cell
    };
    let mut out = Tex::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let (ci, cj) = ((p.x / cell.x) as i32, (p.y / cell.y) as i32);
            let mut near = (f32::MAX, IVec2::ZERO, Vec2::ZERO);
            let mut next = (f32::MAX, Vec2::ZERO);
            for dj in -1..=1 {
                for di in -2..=2 {
                    let (i, j) = (ci + di, cj + dj);
                    let mut d = p - centre(i, j);
                    d = (d + size / 2.0).rem_euclid(size) - size / 2.0;
                    let n = d / cell;
                    let metric =
                        SLAB_SQUARE * n.x.abs().max(n.y.abs()) + (1.0 - SLAB_SQUARE) * n.length();
                    let key = IVec2::new(i.rem_euclid(SLABS_ACROSS), j.rem_euclid(SLABS_DOWN));
                    if metric < near.0 {
                        next = (near.0, near.2);
                        near = (metric, key, d);
                    } else if metric < next.0 {
                        next = (metric, d);
                    }
                }
            }
            let (d, own, from_own) = near;
            // How far in from the edge shared with the nearest other slab, in pixels, and which
            // way that edge lies: up the wall is the slab's lit top, down it its foot.
            let edge = (next.0 - d) * cell.y * 0.5;
            let towards = (from_own - next.1).normalize_or_zero();
            let tone = if edge < 1.0 {
                0
            } else {
                // Falling off down the slab from its lit top, as a block's face does.
                let down = from_own.y / cell.y;
                let mut v = 2.7 + (roll(own.x, own.y, 0x4B) - 0.5) * 0.8 - down * 1.2;
                if towards.y < -0.5 && edge < BEVEL_TOP {
                    v = 4.0;
                } else if towards.y > 0.5 && edge < BEVEL_FOOT {
                    v -= 1.6;
                } else if towards.x < -0.5 && edge < BEVEL_SIDE {
                    v += 0.8;
                } else if towards.x > 0.5 && edge < BEVEL_SIDE {
                    v -= 1.2;
                }
                v += (roll(x / 2, y / 2, 0x5D) - 0.5) * 0.5;
                v.round().clamp(1.0, 4.0) as usize
            };
            let [r, g, b] = TONES[tone];
            out.put(x, y, [r, g, b, 255]);
        }
    }
    out
}

/// Smooth noise along a line, continuous across tiles because it is read in world pixels.
fn wave(t: f32, seed: i32) -> f32 {
    let v = |i: i32| unit(hash(IVec2::new(i.wrapping_mul(7919), seed)));
    let i = t.floor();
    let f = t - i;
    let f = f * f * (3.0 - 2.0 * f);
    let i = i as i32;
    v(i) * (1.0 - f) + v(i + 1) * f
}

/// How far the stones stand out over the ground below, and how deep the second row sits. Never in:
/// a gap of grass between the plateau's edge and its stones would read as a ledge, not a drop.
fn edge_of(along: f32, seed: i32, taper: f32) -> (f32, f32) {
    // Mostly the long wave: a short one shifts neighbouring rows of one stone apart and shears it.
    let mut out = WANDER * (0.9 * wave(along / 90.0, seed) + 0.1 * wave(along / 29.0, seed + 1));
    let b = wave(along / 55.0, seed + 2);
    out += BULGE * ((b - 0.6) / 0.4).max(0.0).powf(0.6);
    let heavy = DEEP + THICK * wave(along / 70.0, seed + 3);
    (-out * taper, heavy * (0.4 + 0.6 * taper))
}

/// The world round a chunk, as the lab reads it: `h` a level with water the floor, `y` south.
struct Ground {
    x0: i32,
    y0: i32,
    n: i32,
    level: Vec<i8>,
    face: Vec<bool>,
    flight: Vec<bool>,
}

impl Ground {
    fn read(x0: i32, y0: i32, n: i32) -> Self {
        let mut level = Vec::with_capacity((n * n) as usize);
        let mut face = Vec::with_capacity(level.capacity());
        let mut flight = Vec::with_capacity(level.capacity());
        for y in y0..y0 + n {
            for x in x0..x0 + n {
                let tile = IVec2::new(x, -y);
                level.push(height(tile) as i8);
                face.push(is_face(tile));
                flight.push(rareicon_world::flight_at(tile).is_some());
            }
        }
        Self {
            x0,
            y0,
            flight,
            n,
            level,
            face,
        }
    }

    fn at(&self, x: i32, y: i32) -> Option<usize> {
        let (i, j) = (x - self.x0, y - self.y0);
        ((0..self.n).contains(&i) && (0..self.n).contains(&j)).then_some((j * self.n + i) as usize)
    }

    fn h(&self, x: i32, y: i32) -> i32 {
        match self.at(x, y) {
            Some(i) => self.level[i] as i32,
            None => height(IVec2::new(x, -y)),
        }
    }

    fn face(&self, x: i32, y: i32) -> bool {
        match self.at(x, y) {
            Some(i) => self.face[i],
            None => is_face(IVec2::new(x, -y)),
        }
    }

    /// A tile of a flight of stairs: the way through an edge, so no edge is drawn into it.
    fn flight(&self, x: i32, y: i32) -> bool {
        match self.at(x, y) {
            Some(i) => self.flight[i],
            None => rareicon_world::flight_at(IVec2::new(x, -y)).is_some(),
        }
    }

    /// Whether the ground falls away from `(x, y)` to `(x + dx, y + dy)`, where a flight does not
    /// carry it down instead.
    fn drops(&self, x: i32, y: i32, dx: i32, dy: i32) -> bool {
        self.h(x + dx, y + dy) < self.h(x, y) && !self.flight(x + dx, y + dy)
    }

    fn face_row(&self, x: i32, y: i32) -> (i32, i32) {
        let up = (1..).take_while(|k| self.face(x, y - k)).count() as i32;
        let down = (1..).take_while(|k| self.face(x, y + k)).count() as i32;
        (up, up + down + 1)
    }

    /// A cliff down the west or east side of `(x, y)`. It goes on through a change of level on its
    /// high side, and past a wall's end beside it, the stones covering the seam.
    fn side_line(&self, x: i32, y: i32, west: bool) -> bool {
        let side = if west { -1 } else { 1 };
        self.h(x, y) > 0
            && self.drops(x, y, side, 0)
            && !self.flight(x, y)
            && !self.face(x, y)
            && !self.face(x, y + 1)
    }

    /// The ground drops away north of `(x, y)` with no wall: a plateau's back edge.
    fn north_line(&self, x: i32, y: i32) -> bool {
        self.h(x, y) > 0
            && self.drops(x, y, 0, -1)
            && !self.flight(x, y)
            && !self.face(x, y)
            && !self.face(x, y - 1)
    }

    /// A plateau tile with a wall under it.
    fn lip(&self, x: i32, y: i32) -> bool {
        self.h(x, y) > 0 && !self.face(x, y) && self.face(x, y + 1)
    }

    /// For a lip: `1` on an edge stepping down to the east at 45 degrees, `-1` to the west, else
    /// nought. A step of the staircase has the next one down and across beside it, or the last up.
    fn slant(&self, x: i32, y: i32) -> i32 {
        let here = self.h(x, y);
        if !self.lip(x, y) {
            return 0;
        }
        for side in [1, -1] {
            if self.h(x + side, y) >= here {
                continue;
            }
            let down = self.lip(x - side, y + 1) && self.h(x, y + 1) < here;
            let up = self.lip(x + side, y - 1) && self.h(x + side * 2, y - 1) < here;
            if down || up {
                return side;
            }
        }
        0
    }

    /// The lip a face tile hangs from.
    fn lip_of(&self, x: i32, y: i32) -> (i32, i32) {
        let (row, _) = self.face_row(x, y);
        (x, y - row - 1)
    }

    /// The ground drops away south of `(x, y)`, a wall under it or not.
    fn south_line(&self, x: i32, y: i32) -> bool {
        self.h(x, y) > 0
            && !self.face(x, y)
            && !self.flight(x, y)
            && (self.face(x, y + 1) || self.drops(x, y, 0, 1))
    }
}

/// Per row, the scale and how far the stones are held back flush, eased across a tile's ends into
/// its neighbours' so a heavier stretch does not start at a tile line.
#[derive(Clone, Copy)]
struct Eased([f32; 3]);

impl Eased {
    fn flat(v: f32) -> Self {
        Self([v; 3])
    }

    fn at(self, row: i32) -> f32 {
        let [a, here, b] = self.0;
        let t = (row as f32 + 0.5) / C as f32;
        here + (a - here) * (0.5 - t).max(0.0) + (b - here) * (t - 0.5).max(0.0)
    }
}

struct Core {
    along0: i32,
    seed: i32,
    up: i32,
    down: i32,
    spot: i32,
    scale: Eased,
    flush: Eased,
    back: bool,
    push: f32,
    face: bool,
}

/// An edge seen as a west flank, [`WIDE`] tiles across: the ground below, then the plateau. Its
/// stones stand out over the drop and pile up two deep in places, and the shadow follows them. `up`
/// and `down` are how many tiles the edge runs on either way, so it thins where it ends.
fn flank_core(art: &Art, c: &Core) -> Tex {
    let (src, inner) = (&art.rim, &art.inner);
    let mut out = Tex::new(WIDE * C, C);
    for row in 0..C {
        let along = c.along0 + row;
        let room = ((c.up * C) as f32 + row as f32 + 0.5)
            .min((c.down * C) as f32 + (C - row) as f32 - 0.5)
            / (1.5 * C as f32);
        let room = room.clamp(0.0, 1.0);
        let (e, heavy) = edge_of(along as f32, c.seed, room * room * (3.0 - 2.0 * room));
        let k = c.scale.at(row);
        let (e, heavy) = (e * k * c.push, heavy * k);
        let e = e * (1.0 - c.flush.at(row));
        // A strip of the cliff's face at the drop, seen at a slant, and the cobbles of its top
        // behind it, seen from above. The face stands out over the drop in front of the plateau's
        // edge rather than on the plateau: what can be stood on is the plateau's tile, and a face
        // drawn there was wall a walker stood on.
        let strip = if c.face {
            (FACE_BASE + FACE_MORE * wave(along as f32 / 40.0, c.seed + 11)).round() as i32
        } else {
            0
        };
        let e = C + e.round() as i32;
        let face_at = e - strip;
        let heavy_px = heavy.round() as i32;
        let e2 = e + heavy_px;
        for u in 0..WIDE * C {
            if c.face && face_at <= u && u < e {
                let m = u - face_at;
                let tex = &art.wall_side;
                let q = tex.get(
                    (m + 2).min(C - 1) + c.spot.div_euclid(C).rem_euclid(2) * C,
                    along.rem_euclid(tex.h),
                );
                let f = if m == 0 {
                    0.6
                } else if m < 3 {
                    0.82
                } else {
                    0.92
                };
                out.put(u, row, scaled(q, f));
                continue;
            }
            if u >= e {
                let m = u - e;
                let mut pixel = if m < C { src.get(m, row) } else { CLEAR };
                let m2 = u - e2;
                let m3 = u - e2 - heavy_px;
                // The third row comes in as the pile grows rather than all at once, which cut a
                // square step into its inner edge.
                let third = (heavy - (DEEP + THICK * 0.5) * k) * 3.0;
                let packed = m2 < 0 || (third > 0.0 && (m3 as f32) < third.min(6.0));
                if packed && m < C && !stone(pixel) {
                    // Packed between the rows with more of the rim's own stones, offset so they do
                    // not line up with the row in front, so the flank is one mass and not strands.
                    let mut found = false;
                    for tries in 0..5 {
                        pixel = src.get(
                            (u - e + tries * 3).rem_euclid(11),
                            (row + 23 + (u / 11) * 17 + tries * 13).rem_euclid(C),
                        );
                        if stone(pixel) {
                            found = true;
                            break;
                        }
                    }
                    if !found {
                        // A crevice between stones, darker toward the drop where it is deeper,
                        // dithered between two tones so it is not a flat hole.
                        let depth = (m as f32 / 18.0).min(1.0);
                        let lo = art.crevice[0];
                        let hi = if depth < 0.5 {
                            art.crevice[1]
                        } else {
                            art.crevice[2]
                        };
                        pixel = if (u + row) % 2 == 1 && depth > 0.25 {
                            hi
                        } else {
                            lo
                        };
                    }
                }
                if (0..C).contains(&m2) && !stone(pixel) {
                    let p2 = inner.get(m2, row);
                    if stone(p2) {
                        pixel = p2;
                    }
                }
                if m3 >= 0 && (m3 as f32) < (C as f32).min(third) && !stone(pixel) {
                    let p3 = src.get(m3, (row + 19).rem_euclid(C));
                    if stone(p3) {
                        pixel = p3;
                    }
                }
                out.put(u, row, pixel);
            } else {
                let d = (face_at - u) as f32;
                if !c.back && d <= SHADE {
                    let a = (90.0 * (1.0 - d / (SHADE + 1.0)).powf(1.5)) as u8;
                    if a > 45 || (u + row) % 2 == 0 {
                        out.put(u, row, [10, 22, 18, a]);
                    }
                }
            }
        }
    }
    if c.back {
        // The stones of a back edge roll away from the eye toward the drop: darker the nearer it
        // they are, and the lip itself a dark line, which is what says the ground falls away.
        for row in 0..C {
            let Some(first) = (0..WIDE * C).find(|u| {
                let p = out.get(*u, row);
                p[3] == 255 && stone(p)
            }) else {
                continue;
            };
            for u in first..(first + 10).min(WIDE * C) {
                let p = out.get(u, row);
                if !stone(p) {
                    continue;
                }
                let m = u - first;
                let f = if m == 0 {
                    0.8
                } else if m < 4 {
                    0.9
                } else {
                    1.0
                };
                out.put(u, row, scaled(p, f));
            }
        }
    }
    // The stones sit on the grass behind them: a pixel or two of it in their shade, on the side
    // away from the sun, so the pile has a back and is not a stain on the ground.
    for row in 0..C {
        for u in C + 1..WIDE * C {
            let p = out.get(u, row);
            if p[3] != 255 || stone(p) {
                continue;
            }
            let near = stone(out.get(u - 1, row)) || (row > 0 && stone(out.get(u, row - 1)));
            let far = stone(out.get(u - 2, row)) || (row > 1 && stone(out.get(u, row - 2)));
            if near || (far && (u + row) % 2 == 1) {
                out.put(u, row, scaled(p, 0.72));
            }
        }
    }
    out
}

struct Painter<'a> {
    art: &'a Art,
    g: Ground,
    img: Tex,
}

impl Painter<'_> {
    fn h(&self, x: i32, y: i32) -> i32 {
        self.g.h(x, y)
    }

    fn face(&self, x: i32, y: i32) -> bool {
        self.g.face(x, y)
    }

    /// Lays `top` with its top-left on the tile `(x, y)`, offset by `(dx, dy)` pixels.
    fn lay(&mut self, top: &Tex, x: i32, y: i32, dx: i32, dy: i32) {
        let (ax, ay) = ((x - self.g.x0) * C + dx, (y - self.g.y0) * C + dy);
        self.img.over(top, ax, ay);
    }

    fn pixel(&self, gx: i32, gy: i32) -> Px {
        self.img.get(gx - self.g.x0 * C, gy - self.g.y0 * C)
    }

    fn put(&mut self, gx: i32, gy: i32, p: Px) {
        let (x0, y0) = (self.g.x0 * C, self.g.y0 * C);
        self.img.put(gx - x0, gy - y0, p);
    }

    fn runs_side(&self, x: i32, y: i32, west: bool, step: i32) -> i32 {
        let side = if west { -1 } else { 1 };
        let mut n = 0;
        while n < 4 && self.g.side_line(x, y + step * (n + 1), west) {
            n += 1;
        }
        // Where the edge turns in round an inside corner it goes on as the other edge, so it keeps
        // its stones up to the corner, and the two piles meet there.
        let yy = y + step * (n + 1);
        if n < 4 && self.h(x, yy) == self.h(x, y) && self.h(x + side, yy) >= self.h(x, y) {
            n = 4;
        }
        n
    }

    fn runs_along(
        &self,
        x: i32,
        y: i32,
        step: i32,
        line: impl Fn(i32, i32) -> bool,
        beyond: i32,
    ) -> i32 {
        let mut n = 0;
        while n < 4 && line(x + step * (n + 1), y) {
            n += 1;
        }
        let xx = x + step * (n + 1);
        if n < 4 && self.h(xx, y) == self.h(x, y) && self.h(xx, y + beyond) >= self.h(x, y) {
            n = 4;
        }
        n
    }

    /// A west or east flank: see [`flank_core`].
    fn flank(&self, west: bool, x: i32, y: i32) -> Parts {
        let side = if west { -1 } else { 1 };
        let (up, down) = if self.g.side_line(x, y, west) {
            (
                self.runs_side(x, y, west, -1),
                self.runs_side(x, y, west, 1),
            )
        } else {
            (0, 0)
        };
        let weight = |yy: i32| {
            let yy = if self.g.side_line(x, yy, west) { yy } else { y };
            1.0 + DROP_HEAVIER * (self.h(x, yy) - self.h(x + side, yy) - 1) as f32
        };
        let flush = |yy: i32| f32::from(u8::from(self.face(x + side, yy)));
        let out = flank_core(
            self.art,
            &Core {
                along0: y * C,
                seed: if west { 11 } else { 29 },
                up,
                down,
                spot: x * C,
                scale: Eased([weight(y - 1), weight(y), weight(y + 1)]),
                flush: Eased([flush(y - 1), flush(y), flush(y + 1)]),
                back: false,
                push: 1.0,
                face: true,
            },
        );
        let at = |i: i32| out.crop(i * C, 0, (i + 1) * C, C);
        if west {
            Parts {
                low: at(0),
                top: at(1),
                deep: at(2),
            }
        } else {
            let at = |i: i32| at(i).mirror();
            Parts {
                low: at(0),
                top: at(1),
                deep: at(2),
            }
        }
    }

    /// A north edge: the same stones as a flank, laid along it, the ground beyond the edge to the
    /// north and the plateau to the south.
    fn flank_north(&self, x: i32, y: i32) -> Parts {
        let line = |xx: i32, yy: i32| self.g.north_line(xx, yy);
        let (left, right) = if line(x, y) {
            (
                self.runs_along(x, y, -1, line, -1),
                self.runs_along(x, y, 1, line, -1),
            )
        } else {
            (0, 0)
        };
        let out = flank_core(
            self.art,
            &Core {
                along0: x * C,
                seed: 47,
                up: left,
                down: right,
                spot: y * C,
                scale: Eased::flat(NORTH_SCALE),
                flush: Eased::flat(0.0),
                back: true,
                push: NORTH_PUSH,
                face: true,
            },
        )
        .transpose();
        let at = |i: i32| out.crop(0, i * C, C, (i + 1) * C);
        Parts {
            low: at(0),
            top: at(1),
            deep: at(2),
        }
    }

    /// A south edge, where the lab laid the sheet's rim: the same stones again, held flush where a
    /// wall stands under them and its face carries the drop.
    fn flank_south(&self, x: i32, y: i32) -> Parts {
        let line = |xx: i32, yy: i32| self.g.south_line(xx, yy);
        let (left, right) = if line(x, y) {
            (
                self.runs_along(x, y, -1, line, 1),
                self.runs_along(x, y, 1, line, 1),
            )
        } else {
            (0, 0)
        };
        let flush = |xx: i32| f32::from(u8::from(self.face(xx, y + 1)));
        let out = flank_core(
            self.art,
            &Core {
                along0: x * C,
                seed: 61,
                up: left,
                down: right,
                spot: y * C,
                scale: Eased::flat(1.0),
                flush: Eased([flush(x - 1), flush(x), flush(x + 1)]),
                back: false,
                push: 1.0,
                face: !self.face(x, y + 1),
            },
        )
        .transpose()
        .flip();
        // Flipped, the plateau's far side comes first and the ground below last.
        let at = |i: i32| out.crop(0, i * C, C, (i + 1) * C);
        Parts {
            deep: at(0),
            top: at(1),
            low: at(2),
        }
    }

    /// Lays a flank's parts: its own tile, the plateau past it, and the ground below unless a wall
    /// stands there to carry the drop itself.
    fn lay_flank(&mut self, parts: &Parts, west: bool, x: i32, y: i32) {
        let side = if west { -1 } else { 1 };
        self.lay(&parts.top, x, y, 0, 0);
        self.lay(&parts.deep, x - side, y, 0, 0);
        if !self.face(x + side, y) {
            self.lay(&parts.low, x + side, y, 0, 0);
        }
    }

    fn lay_north(&mut self, parts: &Parts, x: i32, y: i32) {
        self.lay(&parts.top, x, y, 0, 0);
        self.lay(&parts.deep, x, y + 1, 0, 0);
        if !self.face(x, y - 1) {
            self.lay(&parts.low, x, y - 1, 0, 0);
        }
    }

    fn lay_south(&mut self, parts: &Parts, x: i32, y: i32) {
        self.lay(&parts.top, x, y, 0, 0);
        self.lay(&parts.deep, x, y - 1, 0, 0);
        if !self.face(x, y + 1) {
            self.lay(&parts.low, x, y + 1, 0, 0);
        }
    }

    /// A plateau's outer corner: the side's own stones bent round a quarter circle into the rim
    /// along its top, or along its foot over a wall, so the corner reads as the same edge turning.
    /// Built as a north-west corner and turned into place.
    fn corner_piece(&self, west: bool, x: i32, y: i32, south: bool) -> Tex {
        let mut side = self.flank(west, x, y).top;
        if !west {
            side = side.mirror();
        }
        let mut north = if south {
            self.flank_south(x, y).top
        } else {
            self.flank_north(x, y).top
        };
        if !west {
            north = north.mirror();
        }
        if south {
            side = side.flip();
            north = north.flip();
        }
        let r = CORNER;
        let mut out = Tex::new(C, C);
        for py in 0..C {
            for px in 0..C {
                let pixel = if px >= r && py < r {
                    north.get(px, py)
                } else if py >= r {
                    side.get(px, py)
                } else {
                    let (dx, dy) = ((r - px) as f32, (r - py) as f32);
                    let d = r as f32 - dx.hypot(dy);
                    if d < 0.0 {
                        CLEAR
                    } else {
                        // The side's stones all the way round: the back edge they turn into is a
                        // lip with no band of its own to meet.
                        let arc = dy.atan2(dx) * r as f32;
                        side.get(
                            (d as i32).min(C - 1),
                            ((r as f32 - arc) as i32).rem_euclid(C),
                        )
                    }
                };
                if pixel[3] != 0 {
                    out.put(px, py, pixel);
                }
            }
        }
        if south {
            out = out.flip();
        }
        if west { out } else { out.mirror() }
    }

    /// The inside of a corner where a north edge turns into a side: a quarter of stones round the
    /// corner's point, as wide at each end as the run that meets it there, so the two join.
    fn inner_corner(&mut self, x: i32, y: i32, west: bool) {
        let side = if west { -1 } else { 1 };
        let (ox, oy) = (x * C + if west { 0 } else { C - 1 }, y * C);
        let extent = |s: &Self, sx: i32, sy: i32, dx: i32, dy: i32| {
            let (mut n, mut seen) = (0, false);
            for i in 0..C {
                if stone(s.pixel(sx + dx * i, sy + dy * i)) {
                    seen = true;
                    n = i + 1;
                } else if seen {
                    break;
                }
            }
            n
        };
        let w_side = extent(self, ox, oy - 1, -side, 0);
        let w_north = extent(self, ox + side, oy, 0, 1);
        if w_side == 0 {
            return;
        }
        // A back edge has no band of stone, only its lip: the side tapers down into that. And no
        // deeper than a band is laid, whatever was drawn out over the drop beside it.
        let w_north = w_north.clamp(2, INNER_MOST) as f32;
        let w_side = w_side.min(INNER_MOST) as f32;
        let src = &self.art.rim;
        let north = src.transpose();
        for yy in 0..C {
            for xx in 0..C {
                let ax = if west { xx } else { C - 1 - xx };
                let (fx, fy) = (ax as f32 + 0.5, yy as f32 + 0.5);
                let r = fx.hypot(fy);
                // Nought along the north run, a quarter turn down the side.
                let phi = fy.atan2(fx);
                let width = w_north + (w_side - w_north) * (phi / FRAC_PI_2);
                let (gx, gy) = (x * C + xx, y * C + yy);
                if r > width {
                    if r < width + 2.0 && (xx + yy) % 2 == 0 {
                        let q = self.pixel(gx, gy);
                        // The lab darkened its own grass here; laid over the game's, it is shade.
                        let shaded = if q[3] == 0 {
                            [10, 22, 18, 70]
                        } else {
                            scaled(q, 0.72)
                        };
                        self.put(gx, gy, shaded);
                    }
                    continue;
                }
                // Each run's own stones carried straight on into the corner: the side's down it,
                // the north's across it, so they meet as the runs do rather than fanning out.
                let mut q = None;
                if (ax as f32) < w_side {
                    q = Some(src.get(ax.min(C - 1), gy.rem_euclid(C)));
                }
                if q.is_none_or(|q| !stone(q)) && (yy as f32) < w_north {
                    q = Some(north.get(gx.rem_euclid(C), yy.min(C - 1)));
                }
                if q.is_none_or(|q| !stone(q)) {
                    q = Some(self.art.inner.get(ax.min(C - 1), (gy + 17).rem_euclid(C)));
                }
                let mut q = q.unwrap_or(CLEAR);
                if !stone(q) {
                    if r > width - 3.0 {
                        continue;
                    }
                    q = self.art.crevice[((xx + yy) % 2) as usize];
                }
                self.put(gx, gy, q);
            }
        }
    }

    /// Staircases of north-west or north-east corners that make one 45 degree back edge. Their
    /// tiles each round a corner and fill the step between, which scallops the line; the whole run
    /// is drawn again as one band along the diagonal.
    fn back_diagonals(&self) -> Vec<(i32, bool, Vec<(i32, i32)>)> {
        let mut runs: HashMap<(i32, bool, i32), Vec<(i32, i32)>> = HashMap::default();
        let g = &self.g;
        for y in g.y0..g.y0 + g.n {
            for x in g.x0..g.x0 + g.n {
                let here = self.h(x, y);
                if here == 0 || self.face(x, y) || self.face(x, y - 1) || self.h(x, y - 1) >= here {
                    continue;
                }
                for (nw, side) in [(true, -1), (false, 1)] {
                    if self.h(x + side, y) < here
                        && !self.face(x + side, y)
                        && self.h(x - side, y) >= here
                    {
                        let key = (here, nw, if nw { x + y } else { x - y });
                        runs.entry(key).or_default().push((x, y));
                    }
                }
            }
        }
        let mut keys: Vec<_> = runs.keys().copied().collect();
        keys.sort_unstable();
        let mut out = Vec::new();
        for key in keys {
            let mut corners = runs.remove(&key).unwrap_or_default();
            corners.sort_unstable();
            // Split into runs of neighbouring steps; a lone corner is only a corner.
            let mut group = vec![corners[0]];
            for c in corners.into_iter().skip(1) {
                if c.0 == group[group.len() - 1].0 + 1 {
                    group.push(c);
                } else {
                    if group.len() >= 2 {
                        out.push((key.0, key.1, std::mem::take(&mut group)));
                    }
                    group = vec![c];
                }
            }
            if group.len() >= 2 {
                out.push((key.0, key.1, group));
            }
        }
        out
    }

    fn draw_back_diagonal(&mut self, here: i32, nw: bool, corners: &[(i32, i32)]) {
        let r2 = std::f32::consts::SQRT_2;
        let (x0, y0) = corners[0];
        let c = C as f32;
        let (n, t, p0) = if nw {
            (
                (1.0 / r2, 1.0 / r2),
                (1.0 / r2, -1.0 / r2),
                ((x0 * C) as f32 + c / 4.0, (y0 * C) as f32 + c / 4.0),
            )
        } else {
            (
                (-1.0 / r2, 1.0 / r2),
                (-1.0 / r2, -1.0 / r2),
                (((x0 + 1) * C) as f32 - c / 4.0, (y0 * C) as f32 + c / 4.0),
            )
        };
        let length = ((corners.len() + 1) as f32 * c * r2) as i32 + C;
        let start = -C;
        let rows: Vec<Tex> = (0..length)
            .step_by(C as usize)
            .map(|chunk| {
                flank_core(
                    self.art,
                    &Core {
                        along0: start + chunk + (x0 + y0) * 97,
                        seed: 53,
                        up: 4,
                        down: 4,
                        spot: 0,
                        scale: Eased::flat(NORTH_SCALE),
                        flush: Eased::flat(0.0),
                        back: true,
                        push: NORTH_PUSH,
                        face: true,
                    },
                )
            })
            .collect();
        let mut strip = Tex::new(WIDE * C, C * rows.len() as i32);
        for (i, piece) in rows.iter().enumerate() {
            strip.over(piece, 0, i as i32 * C);
        }
        // The run's own tiles only: each corner, the step inside it, and the ground outside. Past
        // them the edges it joins draw themselves.
        let inward = if nw { 1 } else { -1 };
        let mut tiles: Vec<(i32, i32)> = corners
            .iter()
            .flat_map(|&(cx, cy)| [(cx, cy), (cx + inward, cy), (cx - inward, cy), (cx, cy - 1)])
            .collect();
        tiles.sort_unstable();
        tiles.dedup();
        for (tx, ty) in tiles {
            if self.face(tx, ty) || self.h(tx, ty) > here {
                continue;
            }
            for py in ty * C..ty * C + C {
                for px in tx * C..tx * C + C {
                    let (dx, dy) = (px as f32 + 0.5 - p0.0, py as f32 + 0.5 - p0.1);
                    let dist = dx * n.0 + dy * n.1;
                    let along = dx * t.0 + dy * t.1;
                    let (u, v) = ((c + dist) as i32, (along - start as f32) as i32);
                    if !(0..strip.h).contains(&v) {
                        continue;
                    }
                    if u >= WIDE * C - 1 {
                        // Past the band, the plateau's own grass, over what the corners drew.
                        if self.h(tx, ty) == here {
                            self.put(px, py, CLEAR);
                        }
                        continue;
                    }
                    if u < 0 {
                        continue;
                    }
                    let q = strip.get(u, v);
                    self.put(px, py, q);
                }
            }
        }
    }

    /// A tile of a wall's face, where the lab cut the sheet's: the walls' own courses, the light
    /// falling off down the face, and an end rounded back where the wall stops.
    fn wall(&self, x: i32, y: i32) -> Tex {
        let (row, total) = self.g.face_row(x, y);
        let here = self.h(x, y);
        // An end is open only onto ground no higher than the wall's foot. Beside higher ground it
        // is the side of the next step up, which the view never sees.
        let west = !self.face(x - 1, y) && self.h(x - 1, y) <= here;
        let east = !self.face(x + 1, y) && self.h(x + 1, y) <= here;
        let tex = &self.art.wall;
        let mut out = Tex::new(C, C);
        for j in 0..C {
            let down = row * C + j;
            let t = down as f32 / (total * C) as f32;
            let mut f = 1.0 - 0.2 * t;
            if row == total - 1 && j >= C - 3 {
                f *= 0.7;
            }
            let rounded = if row == 0 && (j as f32) < WALL_END {
                let k = WALL_END - j as f32;
                WALL_END - (WALL_END * WALL_END - k * k).max(0.0).sqrt()
            } else {
                0.0
            };
            let ragged = |seed: i32| rounded + 2.0 * wave((y * C + j) as f32 / 9.0, seed);
            let cut_west = if west { ragged(x * 31 + 5) } else { -1.0 };
            let cut_east = if east { ragged(x * 31 + 7) } else { -1.0 };
            for i in 0..C {
                let from_west = i as f32;
                let from_east = (C - 1 - i) as f32;
                if from_west < cut_west || from_east < cut_east {
                    continue;
                }
                let mut g = f;
                if from_west < cut_west + 1.5 || from_east < cut_east + 1.5 {
                    g *= 0.55;
                }
                let q = tex.get((x * C + i).rem_euclid(tex.w), down.rem_euclid(tex.h));
                out.put(i, j, scaled(q, g));
            }
        }
        out
    }

    fn render(&mut self) {
        let g = &self.g;
        let (x0, y0, n) = (g.x0, g.y0, g.n);
        // First, so the pieces either side lay their stones over where a slope meets them.
        for y in y0..y0 + n {
            for x in x0..x0 + n {
                let side = self.g.slant(x, y);
                if side != 0 {
                    self.slanted(x, y, side);
                }
            }
        }
        for y in y0..y0 + n {
            for x in x0..x0 + n {
                if self.face(x, y) {
                    let (lx, ly) = self.g.lip_of(x, y);
                    if self.g.slant(lx, ly) == 0 {
                        let wall = self.wall(x, y);
                        self.lay(&wall, x, y, 0, 0);
                    }
                    continue;
                }
                let here = self.h(x, y);
                if here == 0 || self.g.slant(x, y) != 0 || self.g.flight(x, y) {
                    continue;
                }
                // Toward a flight of stairs there is no edge: the flight is the way down.
                let n = self.g.drops(x, y, 0, -1) && !self.face(x, y - 1);
                let s = self.face(x, y + 1) || self.g.drops(x, y, 0, 1);
                let w = self.g.drops(x, y, -1, 0);
                let e = self.g.drops(x, y, 1, 0);
                let r = if n {
                    11
                } else if s {
                    13
                } else {
                    12
                };
                let nx = if w { x - 1 } else { x + 1 };
                if r == 11 && (w ^ e) {
                    if self.g.side_line(x, y - 1, w) {
                        // The cliff runs on past this corner; the step up only meets it, its rim
                        // tucked in behind the side's stones.
                        let mut side = self.flank(w, x, y);
                        let north = self.flank_north(x, y);
                        if !self.face(x, y - 1) {
                            self.lay(&north.low, x, y - 1, 0, 0);
                        }
                        for yy in 0..C {
                            for xx in 0..C {
                                let q = north.top.get(xx, yy);
                                if stone(q) && !stone(side.top.get(xx, yy)) {
                                    side.top.put(xx, yy, q);
                                }
                            }
                        }
                        self.lay_flank(&side, w, x, y);
                        continue;
                    }
                    let corner = self.corner_piece(w, x, y, false);
                    self.lay(&corner, x, y, 0, 0);
                    if !self.face(x, y - 1) {
                        // Past the curve the rim stands out over the drop as it does further on.
                        let above = self.flank_north(x, y).low;
                        let keep = if w { (CORNER, C) } else { (0, C - CORNER) };
                        self.lay(&above.crop(keep.0, 0, keep.1, C), x, y - 1, keep.0, 0);
                    }
                    if !self.face(nx, y) {
                        // Below the curve the side stands out over the drop as it does further down.
                        let outer = self.flank(w, x, y).low;
                        self.lay(&outer.crop(0, CORNER, C, C), nx, y, 0, CORNER);
                    }
                    continue;
                }
                if r == 13 && (w ^ e) && self.face(x, y + 1) {
                    let corner = self.corner_piece(w, x, y, true);
                    self.lay(&corner, x, y, 0, 0);
                    if !self.face(nx, y) {
                        let outer = self.flank(w, x, y).low;
                        self.lay(&outer.crop(0, 0, C, C - CORNER), nx, y, 0, 0);
                    }
                    continue;
                }
                if r == 11 && !w && !e {
                    let north = self.flank_north(x, y);
                    self.lay_north(&north, x, y);
                    continue;
                }
                if r == 12 && (w ^ e) {
                    let side = self.flank(w, x, y);
                    self.lay_flank(&side, w, x, y);
                    continue;
                }
                if r == 12 && !w && !e {
                    for west in [true, false] {
                        let sd = if west { -1 } else { 1 };
                        if self.h(x + sd, y - 1) < here
                            && !self.face(x + sd, y - 1)
                            && self.g.side_line(x, y - 1, west)
                            && self.g.north_line(x + sd, y)
                        {
                            self.inner_corner(x, y, west);
                        }
                    }
                    continue;
                }
                // What the lab cut whole from the sheet: a lip over a wall or a drop, and a tile
                // edged on both sides. Each edge it has, from the pieces above.
                if s {
                    let south = self.flank_south(x, y);
                    self.lay_south(&south, x, y);
                }
                if n {
                    let north = self.flank_north(x, y);
                    self.lay_north(&north, x, y);
                }
                for (west, on) in [(true, w), (false, e)] {
                    if on {
                        let side = self.flank(west, x, y);
                        self.lay_flank(&side, west, x, y);
                    }
                }
            }
        }
        for (here, nw, corners) in self.back_diagonals() {
            self.draw_back_diagonal(here, nw, &corners);
        }
    }

    /// One step of a wall that runs at 45 degrees, where the lab cut the sheet's slanted pieces:
    /// the face as one sloped band between a top line through the middle of each step and a foot
    /// line under it, and the rim's stones laid flush along the top, so the staircase of tiles the
    /// level is made of is drawn as the diagonal it stands for.
    fn slanted(&mut self, x: i32, y: i32, side: i32) {
        let r2 = std::f32::consts::SQRT_2;
        let here = self.h(x, y);
        let (_, total) = self.g.face_row(x, y + 1);
        // Along the edge, and across it into the plateau.
        let t = Vec2::new(-side as f32, 1.0) / r2;
        let n = Vec2::new(-side as f32, -1.0) / r2;
        let corner = Vec2::new(((x + i32::from(side > 0)) * C) as f32, ((y + 1) * C) as f32);
        // Through the staircase's outer corners, and a tile under that at the foot: the widest
        // slope that lies wholly on the wall's own tiles, so none of it is ground to stand on.
        let top = corner;
        let foot = ((total - 1).max(1) * C) as f32 / r2;
        let wall = self.art.wall.clone();
        let mut pieces: HashMap<i32, Tex> = HashMap::default();
        // Each step draws its own column and the low one beside it, which the next step up draws
        // as its own: whole tiles, so no stretch of the slope ends in a cut of its own. A straight
        // wall's tiles are its own to draw.
        // The top step of a run ends the face where the plateau's side comes down to meet it:
        // square across the slope at the side's line, and rounded off at the foot as a straight
        // wall's open end is.
        let top_step = self.g.slant(x + side, y - 1) != side;
        let side_line = ((x + i32::from(side > 0)) * C) as f32;
        let end_along = (side_line - top.x) / t.x;
        let columns: &[i32] = if top_step {
            &[x, x + side, x + 2 * side]
        } else {
            &[x, x + side]
        };
        for ty in y..=y + total + 1 {
            for &tx in columns {
                if self.h(tx, ty) > here {
                    continue;
                }
                if self.face(tx, ty) {
                    let (lx, ly) = self.g.lip_of(tx, ty);
                    if self.g.slant(lx, ly) == 0 {
                        continue;
                    }
                }
                for py in ty * C..ty * C + C {
                    for px in tx * C..tx * C + C {
                        let p = Vec2::new(px as f32 + 0.5, py as f32 + 0.5);
                        let dist = (p - top).dot(n);
                        if dist < -foot {
                            continue;
                        }
                        if dist < 0.0 {
                            let depth = -dist / foot;
                            let mut f = 1.0 - 0.3 * depth;
                            if top_step {
                                let r = WALL_END;
                                let into_foot = -dist - (foot - r);
                                let round = if into_foot > 0.0 {
                                    r - (r * r - into_foot * into_foot).max(0.0).sqrt()
                                } else {
                                    0.0
                                };
                                let along = (p - top).dot(t);
                                if along < end_along + round {
                                    continue;
                                }
                                if along < end_along + round + 1.5 {
                                    f *= 0.55;
                                }
                            }
                            if dist < -foot + 3.0 {
                                f *= 0.7;
                            }
                            let q = wall.get(px.rem_euclid(wall.w), py.rem_euclid(wall.h));
                            self.put(px, py, scaled(q, f));
                            continue;
                        }
                        // The plateau's side of the line: its rim, held flush to the face's top.
                        let world = p.dot(t).floor() as i32;
                        let k = world.div_euclid(C);
                        let piece = pieces.entry(k).or_insert_with(|| {
                            flank_core(
                                self.art,
                                &Core {
                                    along0: k * C,
                                    seed: 67,
                                    up: 4,
                                    down: 4,
                                    spot: 0,
                                    scale: Eased::flat(1.0),
                                    flush: Eased::flat(1.0),
                                    back: false,
                                    push: 1.0,
                                    face: false,
                                },
                            )
                        });
                        let q = piece.get(C + dist as i32, world - k * C);
                        if stone(q) {
                            self.put(px, py, q);
                        }
                    }
                }
            }
        }
    }
}

/// A piece of edge cut into the tiles it covers: the ground below the drop, the edge's own tile,
/// and the plateau past it.
struct Parts {
    low: Tex,
    top: Tex,
    deep: Tex,
}

/// A chunk's edges, as the tiles that have any on them: which tile, and its pixels.
pub struct Baked {
    tiles: Vec<(usize, Vec<u8>)>,
}

fn art() -> &'static Art {
    static ART: std::sync::OnceLock<Art> = std::sync::OnceLock::new();
    ART.get_or_init(Art::make)
}

/// Draws a chunk's edges. Tens of milliseconds; for a worker, not the frame.
pub fn bake(coord: ChunkCoord) -> Baked {
    let origin = coord.origin_tile();
    let span = CHUNK_TILES as i32;
    // The lab's rows run south: the chunk's north row is the lowest `y` it covers.
    let (x0, y0) = (origin.x - MARGIN, -(origin.y + span - 1) - MARGIN);
    let n = span + 2 * MARGIN;
    let mut painter = Painter {
        art: art(),
        g: Ground::read(x0, y0, n),
        img: Tex::new(n * C, n * C),
    };
    painter.render();
    let mut tiles = Vec::new();
    for row in 0..span {
        for column in 0..span {
            let tile = origin + IVec2::new(column, row);
            let at = (row * span + column) as usize;
            // A flight of stairs over whatever edge it cuts through.
            if let Some(stair) = rareicon_world::flight_at(tile) {
                let pixels = crate::world::stairs::paint(stair, C);
                tiles.push((at, pixels.into_iter().flatten().collect()));
                continue;
            }
            let (lx, ly) = (tile.x - x0, -tile.y - y0);
            let mut pixels = Vec::with_capacity((C * C * 4) as usize);
            let mut any = false;
            for j in 0..C {
                for i in 0..C {
                    let p = painter.img.get(lx * C + i, ly * C + j);
                    any |= p[3] != 0;
                    pixels.extend_from_slice(&p);
                }
            }
            if any {
                tiles.push((at, pixels));
            }
        }
    }
    Baked { tiles }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_is_the_turn_pil_makes() {
        // PIL's ROTATE_270 is a quarter turn clockwise: the top-left corner goes to the top-right.
        let mut t = Tex::new(2, 3);
        t.put(0, 0, [9, 0, 0, 255]);
        let r = t.rotate_270();
        assert_eq!((r.w, r.h), (3, 2));
        assert_eq!(r.get(2, 0), [9, 0, 0, 255]);
    }

    #[test]
    fn a_seam_is_drawn_the_same_from_either_chunk() {
        let a = ChunkCoord(IVec2::new(-2, 0));
        let b = ChunkCoord(IVec2::new(-1, 0));
        let one = bake(a);
        let span = CHUNK_TILES as usize;
        let edge = |baked: &Baked, column: usize| -> Vec<(usize, Vec<u8>)> {
            baked
                .tiles
                .iter()
                .filter(|(at, _)| at % span == column)
                .map(|(at, px)| (at / span, px.clone()))
                .collect()
        };
        // Drawn from either side, a tile that both chunks' margins cover is the same picture: so
        // the east column of one and the drawing the other made of it as margin agree.
        let ours = edge(&one, span - 1);
        let mut painter = Painter {
            art: art(),
            g: {
                let origin = b.origin_tile();
                let s = CHUNK_TILES as i32;
                Ground::read(
                    origin.x - MARGIN,
                    -(origin.y + s - 1) - MARGIN,
                    s + 2 * MARGIN,
                )
            },
            img: Tex::new(1, 1),
        };
        let n = painter.g.n;
        painter.img = Tex::new(n * C, n * C);
        painter.render();
        let mut differ = 0;
        for (row, px) in &ours {
            let tile = a.origin_tile() + IVec2::new(span as i32 - 1, *row as i32);
            let (lx, ly) = (tile.x - painter.g.x0, -tile.y - painter.g.y0);
            for j in 0..C {
                for i in 0..C {
                    let p = painter.img.get(lx * C + i, ly * C + j);
                    let at = ((j * C + i) * 4) as usize;
                    if p[..] != px[at..at + 4] {
                        differ += 1;
                    }
                }
            }
        }
        assert!(
            differ < 200,
            "{differ} pixels of the seam differ between the chunks either side of it"
        );
    }
}
