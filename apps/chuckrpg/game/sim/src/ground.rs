//! The valley as `src/online/ground.ts` bakes it: heights, and what is built on them.

use simbody3d::rapier3d::prelude::{Collider, ColliderBuilder, Vector};

use crate::woods::Solid;

static BAKED: &[u8] = include_bytes!("valley.bin");
/// What each house covers and how high its ground floor is, a line each.
static STEADS: &str = include_str!("steads.txt");
const MAGIC: u32 = 0x5658_5350;
const VERSION: u32 = 1;

/// The capsule that is swept: how thick, how far the controller holds it off,
/// how tall in all, and how high over the feet it is carried, so that what is
/// low enough to step onto passes under it. Metres.
pub const THICK: f32 = 0.1;
pub const OFF: f32 = 0.02;
pub const HIGH: f32 = THICK * 2.0 + 0.02;
pub const CLIMB: f32 = 0.45;
/// How far walls and trunks are grown, so that it stands off them by the 0.3 m
/// the game's own feet do.
const GROWN: f32 = 0.3 - THICK - OFF;
/// How steep the ground is where feet begin to labour up it and where they get
/// no further up, metres to the metre (31 and 56 degrees), and how far under
/// them it may be and still hold them back. As `src/valley.ts` has them.
pub const STEEP: [f32; 2] = [0.6, 1.5];
const HOPS: f32 = 1.2;
/// Room feet want over them, metres: a floor lower than this overhead is a wall.
const BODY: f32 = 1.6;
/// How far over the ground a floor is at least, metres.
const LAID: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Oblong {
    x: f32,
    z: f32,
    yaw: f32,
    w: f32,
    d: f32,
}

impl Oblong {
    fn holds(&self, x: f32, z: f32, by: f32) -> bool {
        let (s, c) = self.yaw.sin_cos();
        let (dx, dz) = (x - self.x, z - self.z);
        (dx * c - dz * s).abs() <= self.w / 2.0 + by && (dx * s + dz * c).abs() <= self.d / 2.0 + by
    }

    fn between(&self, low: f32, high: f32, grown: f32) -> Collider {
        ColliderBuilder::cuboid(
            self.w / 2.0 + grown,
            (high - low) / 2.0,
            self.d / 2.0 + grown,
        )
        .rotation(Vector::new(0.0, self.yaw, 0.0))
        .translation(Vector::new(self.x, (low + high) / 2.0, self.z))
        .build()
    }
}

/// Everything in the valley that is walked on or into.
pub struct Valley {
    out: f32,
    cell: f32,
    side: usize,
    heights: Vec<f32>,
    trunks: Vec<[f32; 3]>,
    walls: Vec<(Oblong, f32, f32)>,
    tops: Vec<(Oblong, f32)>,
    steads: Vec<(Oblong, f32)>,
}

/// One thing built, as it is drawn: how wide and deep about `x`, `z`, turned by
/// `yaw`, and from how low to how high.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Built {
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub w: f32,
    pub d: f32,
    pub low: f32,
    pub high: f32,
}

impl Built {
    fn of(b: &Oblong, low: f32, high: f32) -> Self {
        let Oblong { x, z, yaw, w, d } = *b;
        Self {
            x,
            z,
            yaw,
            w,
            d,
            low,
            high,
        }
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let (head, rest) = self
            .0
            .split_first_chunk::<N>()
            .ok_or("the valley ends early")?;
        self.0 = rest;
        Ok(*head)
    }

    fn whole(&mut self) -> Result<u32, String> {
        self.take().map(u32::from_le_bytes)
    }

    fn float(&mut self) -> Result<f32, String> {
        self.take().map(f32::from_le_bytes)
    }

    fn oblong(&mut self) -> Result<Oblong, String> {
        Ok(Oblong {
            x: self.float()?,
            z: self.float()?,
            yaw: self.float()?,
            w: self.float()?,
            d: self.float()?,
        })
    }
}

/// FNV-1a of the baked valley: two ends that differ in it cannot agree on a walk.
pub fn hash() -> u32 {
    static HASH: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *HASH.get_or_init(|| {
        // A page that runs at another pace is as out of step as one on other ground.
        let run = [crate::zone::RUN, crate::zone::HEAVE].map(f32::to_le_bytes);
        let steep = [STEEP[0], STEEP[1], crate::zone::STAYS].map(f32::to_le_bytes);
        BAKED
            .iter()
            .chain(run.as_flattened())
            .chain(steep.as_flattened())
            .fold(0x811c_9dc5, |h, &b| {
                (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
            })
    })
}

fn steads() -> Result<Vec<(Oblong, f32)>, String> {
    let stead = |line: &str| {
        let all: Vec<f32> = line.split(' ').filter_map(|v| v.parse().ok()).collect();
        let &[x, z, yaw, w, d, floor] = all.as_slice() else {
            return Err(format!("no house: {line}"));
        };
        Ok((Oblong { x, z, yaw, w, d }, floor))
    };
    STEADS.lines().map(stead).collect()
}

impl Valley {
    pub fn baked() -> Self {
        Self::read(BAKED).expect("valley.bin is baked by bake/valley.mjs")
    }

    fn read(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader(bytes);
        if (r.whole()?, r.whole()?) != (MAGIC, VERSION) {
            return Err("not a valley of this version".into());
        }
        let (out, cell) = (r.whole()? as f32, r.whole()? as f32);
        let [trunks, walls, tops] = [r.whole()?, r.whole()?, r.whole()?];
        let (low, step) = (r.float()?, r.float()?);
        let side = (out * 2.0 / cell) as usize + 1;
        let heights = (0..side * side)
            .map(|_| {
                r.take()
                    .map(|b| low + f32::from(u16::from_le_bytes(b)) * step)
            })
            .collect::<Result<_, _>>()?;
        if !(side * side).is_multiple_of(2) {
            r.take::<2>()?;
        }
        Ok(Self {
            out,
            cell,
            side,
            heights,
            trunks: (0..trunks)
                .map(|_| Ok([r.float()?, r.float()?, r.float()?]))
                .collect::<Result<_, String>>()?,
            walls: (0..walls)
                .map(|_| Ok((r.oblong()?, r.float()?, r.float()?)))
                .collect::<Result<_, String>>()?,
            tops: (0..tops)
                .map(|_| Ok((r.oblong()?, r.float()?)))
                .collect::<Result<_, String>>()?,
            steads: steads()?,
        })
    }

    /// How far from the middle anyone may go, metres.
    pub fn reach(&self) -> f32 {
        self.out - self.cell * 2.0
    }

    /// How far apart the heights are, metres.
    pub fn cell(&self) -> f32 {
        self.cell
    }

    pub fn walls(&self) -> impl Iterator<Item = Built> {
        self.walls
            .iter()
            .map(|(b, low, high)| Built::of(b, *low, *high))
    }

    /// What is stood on, each no thicker than its top.
    pub fn floors(&self) -> impl Iterator<Item = Built> {
        self.tops.iter().map(|(b, top)| Built::of(b, *top, *top))
    }

    /// Where each tree is, x and z, and how thick.
    pub fn trunks(&self) -> impl Iterator<Item = [f32; 3]> {
        self.trunks.iter().copied()
    }

    pub fn within(&self, x: f32, z: f32) -> bool {
        x.abs() <= self.reach() && z.abs() <= self.reach()
    }

    /// The ground's height, flat between its corners as it is drawn.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let last = (self.side - 2) as f32;
        let place = |v: f32| {
            let at = (v + self.out) / self.cell;
            let i = at.floor().clamp(0.0, last);
            (i as usize, (at - i).clamp(0.0, 1.0))
        };
        let ((i, a), (j, b)) = (place(x), place(z));
        let at = |di: usize, dj: usize| self.heights[(j + dj) * self.side + i + di];
        if a + b < 1.0 {
            let o = at(0, 0);
            o + (at(1, 0) - o) * a + (at(0, 1) - o) * b
        } else {
            let o = at(1, 1);
            o + (at(0, 1) - o) * (1.0 - a) + (at(1, 0) - o) * (1.0 - b)
        }
    }

    /// Whether one who stands at `foot` is on something built, as a floor is.
    pub fn floored(&self, foot: [f32; 3]) -> bool {
        self.borne(foot, 0.0)
    }

    /// The same for one who may stand as far as `by` off its edge, on the rim of a gap.
    pub fn borne(&self, [x, y, z]: [f32; 3], by: f32) -> bool {
        y > self.height(x, z) + LAID
            && self
                .tops
                .iter()
                .any(|(b, top)| (top - y).abs() < CLIMB && b.holds(x, z, by))
    }

    /// The middle of each house and how far its corners are from there.
    #[cfg(test)]
    pub(crate) fn houses(&self) -> Vec<[f32; 3]> {
        let corners = |b: &Oblong| [b.x, b.z, b.w.hypot(b.d) / 2.0];
        self.steads.iter().map(|(b, _)| corners(b)).collect()
    }

    /// How high the ground floor is of the house whose outline a place is in.
    pub fn storey(&self, x: f32, z: f32) -> Option<f32> {
        self.steads
            .iter()
            .find_map(|(b, floor)| b.holds(x, z, 0.0).then_some(*floor))
    }

    /// Whether one at `foot` is under the ground floor of a house, by more than they step up.
    pub fn sunk(&self, foot: Vector) -> bool {
        self.storey(foot.x, foot.z)
            .is_some_and(|floor| foot.y < floor - CLIMB)
    }

    /// What is left of a wish to go `dx`, `dz` from `foot`: the steeper the
    /// ground there, the less of what goes up it.
    pub fn climb(&self, foot: Vector, dx: f32, dz: f32) -> (f32, f32) {
        let long = dx.hypot(dz);
        if long < 1e-6 || foot.y > self.height(foot.x, foot.z) + HOPS {
            return (dx, dz);
        }
        let (x, z) = (foot.x + dx / long * 0.3, foot.z + dz / long * 0.3);
        let gx = self.height(x + 0.5, z) - self.height(x - 0.5, z);
        let gz = self.height(x, z + 0.5) - self.height(x, z - 0.5);
        let steep = gx.hypot(gz);
        let up = dx * gx + dz * gz;
        if steep <= STEEP[0] || up <= 0.0 {
            return (dx, dz);
        }
        let lost = ((steep - STEEP[0]) / (STEEP[1] - STEEP[0])).min(1.0);
        let by = up * lost / (steep * steep);
        (dx - gx * by, dz - gz * by)
    }

    /// The same from above, for those who walk on the ground alone: whatever
    /// stands higher over it than they step, and lower than they are tall.
    pub fn solids(&self) -> Vec<Solid> {
        let trunks = self.trunks.iter().map(|&[x, z, r]| Solid {
            x,
            z,
            yaw: 0.0,
            w: 0.0,
            d: 0.0,
            r,
            wall: None,
        });
        let walls = self.walls.iter();
        let walls = walls.map(|&(b, low, high)| (b, low, high, Some([low, high])));
        let tops = self.tops.iter();
        let tops = tops.map(|&(b, top)| (b, top - BODY, top, None));
        let built = walls.chain(tops).filter(|(b, low, high, _)| {
            let ground = self.height(b.x, b.z);
            *high > ground + CLIMB && *low < ground + BODY
        });
        trunks
            .chain(built.map(|(b, .., wall)| Solid {
                x: b.x,
                z: b.z,
                yaw: b.yaw,
                w: b.w,
                d: b.d,
                r: 0.0,
                wall,
            }))
            .collect()
    }

    /// What is built and grown, as feet meet it; the ground itself is read
    /// from `height`.
    pub fn colliders(&self) -> Vec<Collider> {
        let trunks = self.trunks.iter().map(|&[x, z, r]| {
            let y = self.height(x, z);
            ColliderBuilder::cylinder(20.0, r + GROWN)
                .translation(Vector::new(x, y + 15.0, z))
                .build()
        });
        let walls = self.walls.iter().map(|(b, low, high)| {
            let (low, high) = (low + CLIMB + HIGH, high + CLIMB);
            b.between(low, high.max(low + 0.05), GROWN)
        });
        // Down as far as nobody has room to stand under it.
        let tops = self
            .tops
            .iter()
            .map(|(b, top)| b.between(top - BODY + CLIMB + HIGH, *top, 0.0));
        trunks.chain(walls).chain(tops).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_within_a_house_is_on_a_floor() {
        let v = Valley::baked();
        // By the doors of houses, as `footing` of `src/valley.ts` has the floor.
        for foot in [
            [-3.05, 2.9, 94.72],
            [-0.89, 2.12, 53.94],
            [16.62, 1.88, 93.56],
            [18.48, 1.84, 81.07],
            [32.28, 1.34, 61.55],
        ] {
            assert!(v.floored(foot), "{foot:?}");
        }
        for [x, z] in [[15.0, 68.0], [16.0, -54.0], [8.4, 97.0], [18.4, 37.0]] {
            assert!(!v.floored([x, v.height(x, z), z]), "{x},{z}");
        }
    }

    #[test]
    fn the_baked_valley_reads_whole() {
        let v = Valley::baked();
        assert!(v.trunks.len() > 1000 && v.walls.len() > 1000 && v.tops.len() > 5000);
        assert!(v.heights.iter().all(|h| (-10.0..600.0).contains(h)));
    }

    #[test]
    fn a_valley_cut_short_is_refused() {
        assert!(Valley::read(&BAKED[..BAKED.len() - 4]).is_err());
        assert!(Valley::read(b"nothing").is_err());
    }
}
