use std::collections::HashMap;
use std::f32::consts::{SQRT_2, TAU};
use std::sync::{Arc, LazyLock, Mutex};

use glam::{Vec2, Vec3};

use crate::draw::SCALE;
use crate::light::sun;

pub const TILE: usize = 80;
pub const FINER: usize = 2;
pub const SHADES: usize = 32;

const FINE: f32 = SCALE * FINER as f32;
const DOT: f32 = 1.0 / FINE;
const KEPT: usize = 2048;
const TURNS: f32 = 60.0;
const TILTS: f32 = 40.0;

pub(crate) const SKIN: u8 = 1;
pub(crate) const HAIR: u8 = 7;
pub(crate) const IRIS: u8 = 12;
pub(crate) const LIP: u8 = 14;
pub(crate) const LASH: u8 = 17;
pub(crate) const DIM: u8 = 18;
pub(crate) const WHITE: u8 = 19;
pub(crate) const BLUSH: u8 = 20;
pub(crate) const MAW: u8 = 26;
pub(crate) const TOOTH: u8 = 27;
pub(crate) const EMBER: u8 = 28;
pub(crate) const SORE: u8 = 30;
const NECK: u8 = 128;

pub const HEART: Vec3 = Vec3::new(0.0, 0.05, 0.01);
pub const EYE: Vec3 = Vec3::new(0.0285, 0.043, 0.0725);
const BALL: f32 = 0.0145;
const REACH: f32 = 0.19;
const DEEP: f32 = 0.17;
const BLOCK: usize = 4;
const CLOSE: f32 = 0.001;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Head {
    pub facing: f32,
    pub pitch: f32,
    pub roll: f32,
    pub glance: f32,
    pub sway: f32,
    pub shut: bool,
    pub lit: bool,
    pub male: bool,
    pub dead: bool,
    pub who: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Pose {
    facing: i16,
    pitch: i16,
    roll: i16,
    glance: i8,
    sway: i8,
    marks: [bool; 4],
    who: u8,
}

pub struct Tile(Vec<u8>);

impl Tile {
    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.0[y * TILE + x] & !NECK
    }

    pub fn neck(&self, x: usize, y: usize) -> bool {
        self.0[y * TILE + x] & NECK > 0
    }
}

static KEEP: LazyLock<Mutex<HashMap<Pose, Arc<Tile>>>> = LazyLock::new(Default::default);

impl Head {
    fn pose(&self) -> Pose {
        let coarse = if self.dead { 2 } else { 1 };
        let step = |angle: f32, steps: f32| {
            (angle / TAU * steps / f32::from(coarse)).round() as i16 * coarse
        };
        let sway = if self.male || self.dead {
            0.0
        } else {
            self.sway
        };
        Pose {
            facing: step(self.facing, TURNS).rem_euclid(TURNS as i16),
            pitch: step(self.pitch, TILTS),
            roll: step(self.roll, TILTS),
            glance: (self.glance * 2.0).round() as i8,
            sway: (sway / 8.0).round().clamp(-2.0, 2.0) as i8 * 2,
            marks: [self.shut, self.lit, self.male, self.dead],
            who: if self.dead { self.who % 4 } else { self.who },
        }
    }

    pub fn tile(&self) -> Arc<Tile> {
        let pose = self.pose();
        let kept = || KEEP.try_lock().ok();
        if let Some(tile) = kept().and_then(|all| all.get(&pose).cloned()) {
            return tile;
        }
        let tile = Arc::new(pose.paint());
        if let Some(mut all) = kept() {
            if all.len() >= KEPT {
                all.clear();
            }
            all.insert(pose, tile.clone());
        }
        tile
    }
}

impl Pose {
    fn paint(&self) -> Tile {
        let scene = Scene::new(self);
        let middle = TILE as f32 / 2.0;
        let on = |x: f32, y: f32| (Vec2::new(x, y) - middle) * DOT;
        let mut all = vec![0; TILE * TILE];
        for block in 0..(TILE / BLOCK).pow(2) {
            let corner = [block % (TILE / BLOCK), block / (TILE / BLOCK)].map(|at| at * BLOCK);
            let half = BLOCK as f32 / 2.0;
            let [x, y] = corner.map(|at| at as f32 + half);
            let Some(near) = scene.reach(on(x, y), half * SQRT_2 * DOT) else {
                continue;
            };
            for i in 0..BLOCK * BLOCK {
                let (x, y) = (corner[0] + i % BLOCK, corner[1] + i / BLOCK);
                if let Some((p, kind)) = scene.hit(on(x as f32 + 0.5, y as f32 + 0.5), near) {
                    all[y * TILE + x] = scene.color(p, kind);
                }
            }
        }
        Tile(all)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cut {
    Bob,
    Long,
    Short,
    Bald,
}

#[derive(Clone, Copy, Debug)]
struct Genes {
    jaw: f32,
    chin: f32,
    cheek: f32,
    soft: f32,
    brow: f32,
    eye: f32,
    tilt: f32,
    nose: f32,
    bridge: f32,
    lips: f32,
    made_up: bool,
    cut: Cut,
    parting: f32,
}

const HER: Genes = Genes {
    jaw: 1.02,
    chin: 0.9,
    cheek: 1.0,
    soft: 1.0,
    brow: 0.8,
    eye: 1.2,
    tilt: 0.45,
    nose: 0.72,
    bridge: 0.8,
    lips: 1.2,
    made_up: true,
    cut: Cut::Bob,
    parting: 0.026,
};

const HIM: Genes = Genes {
    jaw: 1.12,
    chin: 1.3,
    cheek: 1.02,
    soft: 0.4,
    brow: 1.35,
    eye: 1.0,
    tilt: 0.35,
    nose: 1.05,
    bridge: 1.1,
    lips: 0.85,
    made_up: false,
    cut: Cut::Short,
    parting: 0.0,
};

impl Genes {
    fn of(pose: &Pose) -> Self {
        let [_, _, male, dead] = pose.marks;
        let who = u32::from(pose.who);
        let vary = |nth: u32, much: f32| {
            let roll = who.wrapping_mul(0x9e37_79b1).rotate_left(nth * 5) >> 24;
            1.0 + if who == 0 {
                0.0
            } else {
                (roll as f32 / 127.5 - 1.0) * much
            }
        };
        let own = if male { HIM } else { HER };
        let mut genes = Self {
            jaw: own.jaw * vary(0, 0.07),
            chin: own.chin * vary(1, 0.3),
            cheek: own.cheek * vary(2, 0.15),
            brow: own.brow * vary(3, 0.35),
            eye: own.eye * vary(4, 0.12),
            tilt: own.tilt * vary(5, 0.9),
            nose: own.nose * vary(6, 0.45),
            bridge: own.bridge * vary(7, 0.22),
            lips: own.lips * vary(8, 0.3),
            parting: own.parting * if who % 2 == 1 { -1.0 } else { 1.0 },
            cut: match (male, who % 4) {
                (false, 1 | 2) => Cut::Long,
                (true, 3) => Cut::Bald,
                _ => own.cut,
            },
            ..own
        };
        if dead {
            genes.soft = 0.1;
            genes.jaw *= 0.95;
            genes.tilt = 0.9;
            genes.brow *= 1.1;
        }
        genes
    }
}

fn ball(p: Vec3, at: Vec3, r: Vec3) -> f32 {
    let p = (p - at) / r;
    let (a, b) = (p.length(), (p / r).length());
    a * (a - 1.0) / b.max(1e-6)
}

fn rod(p: Vec3, a: Vec3, b: Vec3, [from, to]: [f32; 2]) -> f32 {
    let (off, way) = (p - a, b - a);
    let t = (off.dot(way) / way.length_squared()).clamp(0.0, 1.0);
    (off - way * t).length() - (from + (to - from) * t)
}

fn join(a: f32, b: f32, soft: f32) -> f32 {
    let h = (soft - (a - b).abs()).max(0.0) / soft;
    a.min(b) - h * h * soft * 0.25
}

fn carve(a: f32, b: f32, soft: f32) -> f32 {
    -join(-a, b, soft)
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Skin,
    Eye,
    Hair,
}

struct Scene {
    genes: Genes,
    right: Vec3,
    up: Vec3,
    near: Vec3,
    sun: Vec3,
    glance: f32,
    sway: f32,
    shut: bool,
    lit: bool,
    dead: bool,
    who: u8,
}

impl Scene {
    fn new(pose: &Pose) -> Self {
        let angle = |step: i16, steps: f32| f32::from(step) * TAU / steps;
        let (sin, cos) = angle(pose.facing, TURNS).sin_cos();
        let (low, high) = angle(pose.pitch, TILTS).sin_cos();
        let (right, front) = (Vec3::new(cos, 0.0, sin), Vec3::new(-sin, 0.0, cos));
        let (up, near) = (Vec3::Y * high - front * low, front * high + Vec3::Y * low);
        let (over, upright) = angle(pose.roll, TILTS).sin_cos();
        let (right, up) = (right * upright + up * over, up * upright - right * over);
        let light = sun();
        let [shut, lit, _, dead] = pose.marks;
        Self {
            genes: Genes::of(pose),
            right,
            up,
            near,
            sun: (right * light.x + up * light.y + near * light.z).normalize(),
            glance: f32::from(pose.glance) / 2.0,
            sway: f32::from(pose.sway) * 0.006,
            shut,
            lit,
            dead,
            who: pose.who,
        }
    }

    fn flesh(&self, p: Vec3) -> f32 {
        let g = &self.genes;
        let v = Vec3::new;
        let far = p.distance(v(0.0, 0.025, 0.01)) - 0.135;
        if far > 0.01 && p.y > -0.04 {
            return far;
        }
        let m = v(p.x.abs(), p.y, p.z);
        let skull = ball(m, v(0.0, 0.068, -0.009), v(0.075, 0.088, 0.097));
        let neck = rod(
            m,
            v(0.0, -0.01, -0.022),
            v(0.0, -0.16, -0.03),
            [0.039 * g.jaw, 0.042 * g.jaw],
        );
        if p.z < -0.04 || p.y > 0.11 {
            return join(skull, neck, 0.012);
        }
        let mut d = join(
            skull,
            ball(m, v(0.0, 0.002, 0.036), v(0.053 * g.jaw, 0.072, 0.054)),
            0.03,
        );
        d = join(
            d,
            rod(
                m,
                v(0.046 * g.jaw, -0.018, 0.02),
                v(0.016 * g.chin, -0.056, 0.07),
                [0.014, 0.013],
            ),
            0.022,
        );
        if g.cut == Cut::Short || g.cut == Cut::Bald {
            d = join(
                d,
                ball(m, v(0.077, 0.03, -0.006), v(0.007, 0.026, 0.016)),
                0.006,
            );
        }
        if d > 0.04 {
            return d - 0.022;
        }
        if p.z > 0.02 {
            let chin = ball(m, v(0.0, -0.056, 0.078), v(0.017 * g.chin, 0.014, 0.015));
            d = join(d, chin, 0.014);
            let full = v(0.021, 0.022, 0.021) * (0.55 + 0.45 * g.soft);
            d = join(d, ball(m, v(0.03, -0.014, 0.058), full), 0.025);
            let bone = v(0.017, 0.013, 0.018) * g.cheek;
            d = join(d, ball(m, v(0.039, 0.016, 0.054), bone), 0.02);
            let brow = rod(
                m,
                v(0.01, 0.061, 0.082),
                v(0.044, 0.063, 0.062),
                [0.008, 0.007],
            );
            d = join(d, brow, 0.016 * g.brow);
            d = carve(
                d,
                ball(m, v(0.029, 0.042, 0.096), v(0.019, 0.012, 0.016)),
                0.014,
            );
            if self.dead {
                d = carve(
                    d,
                    ball(m, v(0.05, -0.012, 0.066), v(0.014, 0.018, 0.016)),
                    0.014,
                );
            }
            let tip = v(0.0, 0.01, 0.094 + 0.011 * g.nose);
            let nose = rod(
                m,
                v(0.0, 0.052, 0.086),
                tip,
                [0.0055 * g.bridge, 0.0085 * g.bridge],
            );
            d = join(d, nose, 0.009);
            d = join(
                d,
                ball(
                    m,
                    v(0.0095 * g.bridge, 0.006, 0.093),
                    v(0.007, 0.006, 0.009),
                ),
                0.006,
            );
            d = join(
                d,
                ball(m, v(0.0, -0.0205, 0.084), v(0.021, 0.0055 * g.lips, 0.011)),
                0.006,
            );
            d = join(
                d,
                ball(m, v(0.0, -0.031, 0.083), v(0.017, 0.006 * g.lips, 0.011)),
                0.005,
            );
        }
        join(d, neck, 0.012)
    }

    fn strands(&self, p: Vec3) -> f32 {
        let way = (p.x - self.genes.parting).atan2(p.z + 0.03) + p.y.max(0.03) * 2.0;
        (way * 9.0 + (way * 4.0).sin()).sin() * 0.6 + (way * 23.0 + p.y * 9.0).sin() * 0.4
    }

    fn mane(&self, p: Vec3) -> f32 {
        let g = &self.genes;
        let v = Vec3::new;
        if g.cut == Cut::Bald {
            return f32::INFINITY;
        }
        let over = ball(
            v(p.x.abs(), p.y, p.z),
            v(0.0, 0.07, -0.007),
            v(0.083, 0.096, 0.101),
        );
        if over > 0.014 && (g.cut == Cut::Short || p.y > 0.07) {
            return over - 0.006;
        }
        if g.cut == Cut::Short {
            let strand = self.strands(p);
            let cap = ball(
                v(p.x.abs(), p.y, p.z),
                v(0.0, 0.075, -0.01),
                v(0.082, 0.095, 0.105),
            );
            let line = 0.108 - 0.19 * (0.03 - p.z).max(0.0).sqrt() - 0.005 * strand;
            return (cap - strand * 0.0028).max((line.max(0.0) - p.y) * 0.8);
        }
        let down = (0.07 - p.y).max(0.0);
        let p = p - self.right * self.sway * (down / 0.1).min(1.3);
        let m = v(p.x.abs(), p.y, p.z);
        let end = if g.cut == Cut::Long { -0.115 } else { -0.05 };
        let out = 1.0 + 0.07 * smooth(0.0, 0.06, down)
            - if g.cut == Cut::Bob {
                1.6 * (down - 0.06).max(0.0)
            } else {
                0.0
            };
        let fall = if p.y > 0.07 {
            over
        } else {
            ((m.x / (0.083 * out)).hypot((p.z + 0.007) / (0.101 * out)) - 1.0) * 0.088
        };
        if fall > 0.014 && p.y < 0.07 {
            return fall - 0.006;
        }
        let low = (-0.045 - p.y).max(0.0);
        let window = ball(
            p,
            v(0.003, 0.0, 0.11 + low * 0.3),
            v(0.069, 0.103 + low, 0.108 + low * 0.5),
        );
        if window < -0.02 {
            return -window - 0.014;
        }
        let strand = self.strands(p);
        let tips = 0.012 * strand + 0.16 * p.z.max(0.0);
        let fall = fall.max(end - tips - p.y);
        let all = fall - strand * 0.0022 * smooth(0.17, 0.08, p.y).max(0.35);
        let side = p.x * g.parting.signum();
        let apart = g.parting.abs();
        let fringe =
            0.004 * smooth(apart, -0.05, side) + 0.016 * smooth(apart, 0.07, side) + 0.004 * strand;
        let window = ball(
            p + Vec3::Y * fringe,
            v(0.003, 0.0, 0.11 + low * 0.3),
            v(0.069, 0.103 + low, 0.108 + low * 0.5),
        );
        carve(all, window, 0.006)
    }

    fn all(&self, p: Vec3) -> (f32, Kind) {
        let m = Vec3::new(p.x.abs(), p.y, p.z);
        let mut best = (self.flesh(p), Kind::Skin);
        for other in [
            (m.distance(EYE) - BALL, Kind::Eye),
            (self.mane(p), Kind::Hair),
        ] {
            if other.0 < best.0 {
                best = other;
            }
        }
        best
    }

    fn start(&self, on: Vec2) -> Vec3 {
        HEART + self.right * on.x - self.up * on.y + self.near * DEEP
    }

    fn reach(&self, on: Vec2, wide: f32) -> Option<f32> {
        if on.length() > REACH + wide {
            return None;
        }
        let start = self.start(on);
        let mut t = 0.0;
        while t < DEEP * 2.0 {
            let d = self.all(start - self.near * t).0 - wide;
            if d < CLOSE {
                return Some(t);
            }
            t += d;
        }
        None
    }

    fn hit(&self, on: Vec2, from: f32) -> Option<(Vec3, Kind)> {
        let start = self.start(on);
        let mut t = from;
        for _ in 0..40 {
            let p = start - self.near * t;
            let (d, kind) = self.all(p);
            if d < CLOSE {
                return Some((p, kind));
            }
            t += d * 0.95;
            if t > DEEP * 2.0 {
                return None;
            }
        }
        None
    }

    fn slope(&self, p: Vec3, kind: Kind) -> Vec3 {
        let own = |p: Vec3| match kind {
            Kind::Hair => self.mane(p),
            Kind::Skin => self.flesh(p),
            Kind::Eye => self.all(p).0,
        };
        const WAYS: [Vec3; 4] = [
            Vec3::new(1.0, -1.0, -1.0),
            Vec3::new(-1.0, -1.0, 1.0),
            Vec3::new(-1.0, 1.0, -1.0),
            Vec3::new(1.0, 1.0, 1.0),
        ];
        WAYS.iter()
            .map(|way| *way * own(p + *way * 0.0009))
            .sum::<Vec3>()
            .normalize_or(self.near)
    }

    fn light(&self, p: Vec3, out: Vec3) -> f32 {
        let lit = out.dot(self.sun);
        let mut free = 1.0f32;
        if lit > 0.0 {
            let mut far = 0.007;
            while far < 0.1 && free > 0.0 {
                let d = self.all(p + out * 0.002 + self.sun * far).0;
                free = free.min((d * 14.0 / far).clamp(0.0, 1.0));
                far += d.clamp(0.013, 0.04);
            }
        }
        let open = (self.all(p + out * 0.012).0 / 0.012).clamp(0.0, 1.0);
        lit * (0.5 + 0.5 * free) + 0.25 * (open - 0.8)
    }

    fn color(&self, p: Vec3, kind: Kind) -> u8 {
        if kind != Kind::Hair
            && p.z > 0.03
            && let Some(own) = self.feature(p)
        {
            return own;
        }
        let out = self.slope(p, kind);
        let tone = |from: u8, many: u8, at: f32| from + (at.max(0.0) as u8).min(many - 1);
        if kind == Kind::Hair {
            let strand = self.strands(p);
            let light = out.dot(self.sun);
            let way = (self.sun + self.near * 0.5 + Vec3::Y * 0.5).normalize();
            let band = (out.dot(way) - 0.93).abs() < 0.035 + 0.03 * strand;
            let much = 1.0 + light * 2.1 + strand * 0.8 + if band { 1.3 } else { 0.0 };
            return tone(HAIR, 5, much);
        }
        let light = self.light(p, out);
        let g = &self.genes;
        let m = Vec2::new(p.x.abs(), p.y);
        let within = |x: f32, y: f32, wide: f32, high: f32| {
            ((m - Vec2::new(x, y)) / Vec2::new(wide, high)).length() < 1.0
        };
        let front = p.z > 0.03;
        let socket = front && within(EYE.x, 0.047, 0.022, 0.013);
        let much = 1.35 + g.soft * 1.2 + light * (3.3 - g.soft)
            - if socket { 0.5 } else { 0.0 }
            - if socket && self.dead { 1.0 } else { 0.0 };
        if self.dead && self.sore(p) {
            return SORE + u8::from(light > 0.45);
        }
        let rosy = front && g.made_up && !self.dead && within(0.043, 0.006, 0.017, 0.009);
        let neck = p.y < -0.07 || p.z < 0.02 && p.y < -0.035;
        let from = if rosy { BLUSH } else { SKIN };
        tone(from, 6, much) | if neck { NECK } else { 0 }
    }

    fn sore(&self, p: Vec3) -> bool {
        let side = if self.who % 2 == 0 { 1.0 } else { -1.0 };
        let on = [
            Vec3::new(0.042 * side, -0.004, 0.07),
            Vec3::new(-0.03 * side, 0.088, 0.075),
        ][usize::from(self.who % 3 == 0)];
        let ragged = (p.x * 420.0).sin() * (p.y * 510.0).sin() * 0.004;
        p.distance(on) < 0.0135 + ragged
    }

    fn feature(&self, p: Vec3) -> Option<u8> {
        let g = &self.genes;
        let m = Vec2::new(p.x.abs(), p.y);
        let side = if p.x < 0.0 { -1.0 } else { 1.0 };
        let thin = |wide: f32| wide.max(DOT * 0.55);

        let eye = Vec2::new(m.x - EYE.x, p.y - EYE.y - (m.x - EYE.x) * 0.16 * g.tilt);
        let half = 0.0155 * g.eye;
        let round = 1.0 - (eye.x / half).clamp(-1.0, 1.0).powi(2);
        let (high, low) = (0.0068 * g.eye * round.sqrt(), -0.0052 * g.eye * round);
        let wing = if g.made_up && !self.dead { 1.22 } else { 1.0 };
        let lash = eye.x > -half && eye.x < half * wing;
        if self.shut {
            if lash && (eye.y - low).abs() < thin(0.0018) {
                return Some(LASH);
            }
        } else {
            if eye.x.abs() < half && eye.y > low && eye.y < high {
                let look = Vec2::new(eye.x * side - self.glance * 0.005, eye.y - 0.0005);
                let far = look.length();
                return Some(if self.lit {
                    EMBER + u8::from(far < 0.006)
                } else if far < 0.0026 {
                    LASH
                } else if far < 0.0068 {
                    IRIS + u8::from(look.y > 0.0015)
                } else if high - eye.y < 0.002 {
                    DIM
                } else {
                    WHITE
                });
            }
            if lash && eye.y >= high - 0.001 && eye.y < high + thin(0.0026) {
                return Some(LASH);
            }
        }
        let along = ((m.x - 0.011) / 0.037).clamp(0.0, 1.0);
        let arch = 0.0575 + 0.003 * g.soft - 0.002 * g.brow + 0.011 * (along * 2.2).sin() * g.tilt;
        let thick = thin(0.0034 * g.brow * (1.15 - along * 0.75));
        if (0.011..0.048).contains(&m.x) && (p.y - arch).abs() < thick {
            return Some(HAIR);
        }
        if p.z < 0.07 {
            return None;
        }
        if self.dead {
            let maw = Vec2::new(m.x / 0.0165, (p.y + 0.031) / 0.0125);
            if maw.length() < 1.0 {
                let gap = (p.x * 900.0).sin() > 0.55;
                let teeth = p.y > -0.0255 || p.y < -0.0385;
                return Some(if teeth && !gap { TOOTH } else { MAW });
            }
        } else {
            let wide = 0.021 * (0.8 + 0.2 * g.jaw);
            let round = 1.0 - (m.x / wide).min(1.0).powi(2);
            let line = -0.0242 - 0.0016 * round;
            let bow = 0.0062 * g.lips * round - 0.0018 * (1.0 - m.x / wide * 5.0).max(0.0);
            if m.x < wide && (p.y - line).abs() < thin(0.0012) {
                return Some(LIP);
            }
            if m.x < wide && p.y > line && p.y < line + bow {
                return Some(LIP + 1);
            }
            if m.x < wide * 0.9 && p.y < line && p.y > line - 0.0085 * g.lips * round {
                return Some(LIP + 2);
            }
        }
        let nostril = Vec2::new(m.x - 0.0065 * g.bridge, p.y - 0.0015);
        ((nostril / Vec2::new(0.0042, 0.0026)).length() < 1.0).then_some(SKIN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(head: Head, of: impl Fn(u8) -> bool) -> usize {
        let tile = head.tile();
        (0..TILE * TILE)
            .filter(|i| of(tile.at(i % TILE, i / TILE)))
            .count()
    }

    const SEEN: Head = Head {
        facing: 0.0,
        pitch: 0.42,
        roll: 0.0,
        glance: 0.0,
        sway: 0.0,
        shut: false,
        lit: false,
        male: false,
        dead: false,
        who: 0,
    };

    #[test]
    fn a_face_goes_round_with_the_head() {
        let features = |facing| count(Head { facing, ..SEEN }, |c| (IRIS..BLUSH).contains(&c));
        assert!(features(0.0) > features(1.5) && features(1.5) > 8);
        assert_eq!(features(3.1), 0);
    }

    #[test]
    fn eyes_shut_and_hair_is_cut() {
        let white = |c| c == WHITE || (IRIS..LIP).contains(&c);
        assert!(count(SEEN, white) >= 20);
        assert_eq!(count(Head { shut: true, ..SEEN }, white), 0);
        let hair = |male| count(Head { male, ..SEEN }, |c| (HAIR..IRIS).contains(&c));
        assert!(hair(true) * 4 < hair(false) * 3);
    }

    #[test]
    fn no_head_is_cut_off_by_its_tile_but_at_the_neck() {
        for who in 0..8 {
            for male in [false, true] {
                for i in 0..12 {
                    let tile = Head {
                        facing: i as f32 * TAU / 12.0,
                        male,
                        who,
                        ..SEEN
                    }
                    .tile();
                    for at in 0..TILE {
                        for (x, y) in [(at, 0), (0, at), (TILE - 1, at)] {
                            assert_eq!(tile.at(x, y), 0, "{who} at {x}, {y}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn two_people_do_not_have_one_face() {
        let tiles: Vec<_> = (0..8).map(|who| Head { who, ..SEEN }.tile()).collect();
        for (i, a) in tiles.iter().enumerate() {
            for b in &tiles[..i] {
                let differ = a.0.iter().zip(&b.0).filter(|(a, b)| a != b).count();
                assert!(differ > 60, "{differ}");
            }
        }
    }
}
