use std::collections::BTreeMap;
use std::fmt::Write;

use super::*;
use crate::actor::Actor;
use crate::clips::Clip;

const NAMES: [&str; 16] = [
    "coat",
    "hips",
    "head",
    "upper arm L",
    "upper arm R",
    "forearm L",
    "forearm R",
    "hand L",
    "hand R",
    "thigh L",
    "thigh R",
    "calf L",
    "calf R",
    "boot L",
    "boot R",
    "sword",
];
const SIDES: usize = 16;
const DT: f32 = 1.0 / 60.0;
const SURE: f32 = 0.08;
const SEEN: usize = 12;

const HIDDEN: usize = 5;
const FLICKERS: usize = 150;
const BONES_APART: usize = 12;
const VERTEBRA: usize = 3;

struct Move {
    name: &'static str,
    speed: f32,
    spin: f32,
    strikes: bool,
    hit: bool,
    build: Build,
}

const STILL: Move = Move {
    name: "swing",
    speed: 0.0,
    spin: 0.0,
    strikes: true,
    hit: false,
    build: Build::FEMALE,
};
const MOVES: [Move; 8] = [
    STILL,
    Move {
        name: "swing of a man",
        build: Build::MALE,
        ..STILL
    },
    Move {
        name: "swing, turning",
        spin: 4.0,
        ..STILL
    },
    Move {
        name: "swing, running",
        speed: 3.4,
        ..STILL
    },
    Move {
        name: "swing, running and turning",
        speed: 3.4,
        spin: -4.0,
        ..STILL
    },
    Move {
        name: "walk",
        speed: 1.0,
        strikes: false,
        ..STILL
    },
    Move {
        name: "sprint",
        speed: 6.6,
        strikes: false,
        ..STILL
    },
    Move {
        name: "hit, running",
        speed: 3.4,
        strikes: false,
        hit: true,
        ..STILL
    },
];

#[derive(Default)]
struct Found {
    pictures: usize,
    hidden: BTreeMap<(usize, usize), (usize, usize, String)>,
    loose: Vec<String>,
    flickers: BTreeMap<(usize, usize), (usize, String)>,
}

struct Laid {
    order: [usize; 16],
    meets: [u16; 16],
    on: Vec<u16>,
}

fn part(stance: &Stance, (_, piece, lay): &(f32, Piece, Lay)) -> usize {
    let trunk = stance.view.trunk();
    if lay.head.is_some() {
        return 2;
    }
    if piece.from == trunk.coat.from || lay.shoulder.is_some() {
        return 0;
    }
    if piece.from == stance.hips.trunk().hips.from {
        return 1;
    }
    let limbs = [&UPPERARM, &FOREARM, &HAND, &THIGH, &CALF, &BOOT];
    for (i, limb) in limbs.into_iter().enumerate() {
        if let Some(own) = limb.iter().position(|p| p.from == piece.from) {
            let left = if i < 3 {
                (own == 1) == stance.view.over
            } else {
                (own == 0) == stance.tread.left_near
            };
            return 3 + i * 2 + usize::from(!left);
        }
    }
    15
}

impl Laid {
    fn new(stance: &Stance) -> Self {
        let mut laid = Self {
            order: [0; 16],
            meets: [0; 16],
            on: vec![0; WIDTH * HEIGHT],
        };
        for (n, piece) in arrange(stance).iter().enumerate() {
            let i = part(stance, piece);
            laid.order[i] = laid.order[i].max(n + 1);
            let mut cell = Cell::default();
            cell.lay(&piece.1, &piece.2);
            for (on, _) in laid.on.iter_mut().zip(&cell.0).filter(|(_, c)| **c > 0) {
                *on |= 1 << i;
            }
        }
        for on in laid.on.iter().filter(|on| on.count_ones() > 1) {
            for i in parts(*on) {
                laid.meets[i] |= on;
            }
        }
        laid
    }

    fn loose(&self) -> usize {
        apart(self.on.iter().map(|on| *on > 0).collect(), 1)
    }
}

fn apart(mut left: Vec<bool>, reach: usize) -> usize {
    let mut sizes = Vec::new();
    for start in 0..left.len() {
        let (mut next, mut size) = (vec![start], 0);
        while let Some(i) = next.pop() {
            if !std::mem::take(&mut left[i]) {
                continue;
            }
            size += 1;
            let (x, y) = (i % WIDTH, i / WIDTH);
            for y in y.saturating_sub(reach)..(y + reach + 1).min(HEIGHT) {
                next.extend(
                    (x.saturating_sub(reach)..(x + reach + 1).min(WIDTH)).map(|x| y * WIDTH + x),
                );
            }
        }
        sizes.push(size);
    }
    sizes.iter().sum::<usize>() - sizes.iter().max().unwrap_or(&0)
}

fn parts(on: u16) -> impl Iterator<Item = usize> {
    (0..16).filter(move |i| on >> i & 1 == 1)
}

fn depths(stance: &Stance) -> Vec<[f32; 16]> {
    use Bone::*;
    let camera = Camera::new(stance.yaw);
    let (seen, deep) = (stance.bones(), stance.deep());
    let mut near = vec![[f32::MIN; 16]; WIDTH * HEIGHT];
    let mut ball = |part: usize, at: Vec2, depth: f32, round: f32| {
        let r = round * SCALE;
        for y in (at.y - r).max(0.0) as usize..((at.y + r).max(0.0) as usize + 1).min(HEIGHT) {
            for x in (at.x - r).max(0.0) as usize..((at.x + r).max(0.0) as usize + 1).min(WIDTH) {
                let off = Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance_squared(at) / (r * r);
                if off < 1.0 {
                    let near = &mut near[y * WIDTH + x][part];
                    *near = near.max(depth + round * (1.0 - off).sqrt());
                }
            }
        }
    };
    let mut bone = |part: usize, ends: [&dyn Fn(&Pose) -> Vec3; 2], round: f32| {
        let [a, b] = ends.map(|end| (camera.see(end(&seen)), camera.depth(end(&deep))));
        for i in 0..=12 {
            let t = i as f32 / 12.0;
            ball(part, a.0.lerp(b.0, t), a.1 + (b.1 - a.1) * t, round);
        }
    };
    let past = |p: &Pose, from: Bone, to: Bone, by: f32| {
        p[to] + (p[to] - p[from]).normalize_or(Vec3::Y) * by
    };
    for side in [-0.05, 0.05] {
        let rib =
            |p: &Pose, at: Bone| p[at] + (p[UpperarmL] - p[UpperarmR]).normalize_or(Vec3::X) * side;
        bone(0, [&|p| rib(p, Spine3), &|p| rib(p, Spine5)], 0.09);
        bone(0, [&|p| rib(p, Spine5), &|p| rib(p, Neck)], 0.08);
    }
    bone(1, [&|p| p[ThighL], &|p| p[ThighR]], 0.08);
    let heart = |p: &Pose| p[Head] + (p[Crown] - p[Head]).normalize_or(Vec3::Y) * 0.07;
    bone(2, [&heart, &heart], 0.09);
    for (i, [_, upper, lower, hand]) in ARMS.into_iter().enumerate() {
        bone(3 + i, [&|p| p[upper], &|p| p[lower]], 0.035);
        bone(5 + i, [&|p| p[lower], &|p| p[hand]], 0.03);
        bone(
            7 + i,
            [&|p| p[hand], &|p| past(p, lower, hand, 0.08)],
            0.035,
        );
    }
    for (i, [thigh, calf, foot, ball]) in LEGS.into_iter().enumerate() {
        bone(9 + i, [&|p| p[thigh], &|p| p[calf]], 0.055);
        bone(11 + i, [&|p| p[calf], &|p| p[foot]], 0.04);
        bone(
            13 + i,
            [&|p| p[foot], &|p| past(p, foot, ball, TOES_PAST)],
            0.035,
        );
    }
    if stance.wear.blade {
        let tip = |p: &Pose| p[HandR] + (p[Blade] - p[HandR]).normalize_or(Vec3::Z) * BLADE;
        bone(15, [&|p| p[HandR], &tip], 0.015);
    }
    near
}

impl Found {
    fn look(&mut self, stance: &Stance, laid: &Laid, what: &str) {
        self.pictures += 1;
        let near = depths(stance);
        let mut wrong: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        for (on, near) in laid
            .on
            .iter()
            .zip(&near)
            .filter(|(on, _)| on.count_ones() > 1)
        {
            let top = parts(*on).max_by_key(|i| laid.order[*i]).unwrap();
            for under in parts(*on).filter(|i| near[top] > f32::MIN && near[*i] > near[top] + SURE)
            {
                *wrong.entry((under, top)).or_default() += 1;
            }
        }
        for (pair, pixels) in wrong.into_iter().filter(|(_, n)| *n >= SEEN) {
            let (pictures, worst, at) = self.hidden.entry(pair).or_default();
            *pictures += 1;
            if pixels > *worst {
                (*worst, *at) = (pixels, what.into());
            }
        }
        let loose = laid.loose();
        if loose >= SEEN {
            self.loose.push(format!("{loose} pixels: {what}"));
        }
    }

    fn flicker(&mut self, last: &[Laid; 3], what: &str) {
        for a in 0..16 {
            for b in 0..a {
                let over = last.each_ref().map(|l| l.order[a] > l.order[b]);
                if over[0] == over[2] && over[0] != over[1] && last[1].meets[a] >> b & 1 == 1 {
                    let (times, at) = self.flickers.entry((a, b)).or_default();
                    *times += 1;
                    *at = what.into();
                }
            }
        }
    }

    fn join(mut self, other: Found) -> Self {
        self.pictures += other.pictures;
        for (pair, (pictures, worst, at)) in other.hidden {
            let mine = self.hidden.entry(pair).or_default();
            mine.0 += pictures;
            if worst > mine.1 {
                (mine.1, mine.2) = (worst, at);
            }
        }
        self.loose.extend(other.loose);
        for (pair, (times, at)) in other.flickers {
            let mine = self.flickers.entry(pair).or_default();
            *mine = (mine.0 + times, at);
        }
        self
    }

    fn told(&self) -> String {
        let mut told = format!("{} pictures\n", self.pictures);
        for ((under, top), (pictures, worst, at)) in &self.hidden {
            let (under, top) = (NAMES[*under], NAMES[*top]);
            writeln!(
                told,
                "{under} hidden by {top}: {pictures}, at worst {worst} pixels: {at}"
            )
            .unwrap();
        }
        for ((a, b), (times, at)) in &self.flickers {
            writeln!(
                told,
                "{} and {} flicker: {times}, as in {at}",
                NAMES[*a], NAMES[*b]
            )
            .unwrap();
        }
        for loose in &self.loose {
            writeln!(told, "apart from the rest, {loose}").unwrap();
        }
        told
    }
}

fn from_side(side: usize) -> Found {
    let mut found = Found::default();
    let first = TURN + side as f32 * PI / 8.0;
    for way in &MOVES {
        let mut actor = Actor::new(Look::Operative, 0);
        let (mut yaw, mut at) = (first, Vec2::ZERO);
        let mut last: Vec<Laid> = Vec::new();
        for i in 0..140 {
            if way.strikes && (i == 60 || i == 87) {
                actor.strike();
            }
            if way.hit && i == 64 {
                actor.hit(Vec2::new(yaw.sin(), yaw.cos()));
            }
            if i >= 60 {
                yaw += way.spin * DT;
            }
            at += Vec2::new(yaw.sin(), yaw.cos()) * way.speed * DT;
            actor.step(DT, at, yaw);
            if i < 60 {
                continue;
            }
            let mut stance = actor.stance();
            stance.build = way.build;
            let what = format!("{} from side {side} at {i}", way.name);
            let laid = Laid::new(&stance);
            if i % 8 == 0 {
                found.look(&stance, &laid, &what);
            }
            last.push(laid);
            if let Ok(three) = <&[Laid; 3]>::try_from(last.as_slice()) {
                found.flicker(three, &what);
                last.remove(0);
            }
        }
    }
    for clip in Clip::ALL {
        let name = format!("{clip:?}");
        let look = if name.starts_with("Dead") || clip == Clip::Collapse {
            Look::Zombie
        } else {
            Look::Operative
        };
        for t in 0..6 {
            let mut stance = Stance::new(look, clip.at(t as f32 / 6.0), first);
            if t % 2 == 1 {
                stance.build = Build::MALE;
            }
            let what = format!("{name} from side {side} at {t}/6");
            found.look(&stance, &Laid::new(&stance), &what);
        }
    }
    found
}

#[test]
fn nothing_cuts_through_anything() {
    let found = std::thread::scope(|scope| {
        let sides: Vec<_> = (0..SIDES)
            .map(|side| scope.spawn(move || from_side(side)))
            .collect();
        sides
            .into_iter()
            .map(|side| side.join().unwrap())
            .fold(Found::default(), Found::join)
    });
    let told = found.told();
    println!("{told}");
    assert!(found.loose.is_empty(), "{told}");

    let hidden: usize = found.hidden.values().map(|(pictures, ..)| pictures).sum();
    let flickers: usize = found.flickers.values().map(|(times, _)| times).sum();
    println!("{hidden} hidden, {flickers} flickers");
    assert!(
        hidden * 100 < found.pictures * HIDDEN,
        "{hidden} are hidden in {told}"
    );
    assert!(flickers < FLICKERS, "{flickers} flickers in {told}");
}

#[test]
fn no_bone_of_a_skeleton_comes_away() {
    let told: Vec<String> = std::thread::scope(|scope| {
        let sides: Vec<_> = (0..SIDES)
            .map(|side| scope.spawn(move || bared_from(side)))
            .collect();
        sides.into_iter().flat_map(|s| s.join().unwrap()).collect()
    });
    assert!(told.is_empty(), "{}", told.join("\n"));
}

fn bared_from(side: usize) -> Vec<String> {
    let first = TURN + side as f32 * PI / 8.0;
    let mut told = Vec::new();
    let mut look = |stance: &Stance, what: String| {
        let mut cell = Cell::default();
        let bare = Stance {
            gaze: stance.gaze,
            ..Stance::new(Look::Skeleton, stance.pose, stance.yaw)
        };
        paint(&mut cell, &bare);
        let loose = apart(cell.0.iter().map(|c| *c > 0).collect(), VERTEBRA);
        if loose >= BONES_APART {
            told.push(format!("{loose} pixels: {what}"));
        }
        let off = crate::skeleton::off_joints(&bare.bones());
        if off > 0.001 {
            told.push(format!("{off} m off a joint: {what}"));
        }
    };
    for way in &MOVES {
        let mut actor = Actor::new(Look::Skeleton, 0);
        let (mut yaw, mut at) = (first, Vec2::ZERO);
        for i in 0..140 {
            if way.strikes && (i == 60 || i == 87) {
                actor.strike();
            }
            if way.hit && i == 64 {
                actor.hit(Vec2::new(yaw.sin(), yaw.cos()));
            }
            if i >= 60 {
                yaw += way.spin * DT;
            }
            at += Vec2::new(yaw.sin(), yaw.cos()) * way.speed * DT;
            actor.step(DT, at, yaw);
            if i >= 60 && i % 4 == 0 {
                look(
                    &actor.stance(),
                    format!("{} from side {side} at {i}", way.name),
                );
            }
        }
    }
    for clip in Clip::ALL {
        for t in 0..6 {
            let stance = Stance::new(Look::Skeleton, clip.at(t as f32 / 6.0), first);
            look(&stance, format!("{clip:?} from side {side} at {t}/6"));
        }
    }
    told
}
