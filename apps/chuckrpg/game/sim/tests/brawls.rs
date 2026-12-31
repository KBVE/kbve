//! Raiders fight in the zone as they do on a page: `brawls.json` is how they
//! did there.

use psx_sim::brawl::{Brawler, Does, Ground, Mark, Point, fight, stride};
use psx_sim::creature::Quarry;

const DT: f64 = 1.0 / 30.0;
const EACH: usize = 6;
/// As src/online/brawls.ts has them.
const STOPS: f64 = 0.07;
const MEETS: f64 = 0.78 + 0.3;
/// How far off its place and way each may be, metres and radians: they are
/// written down to the millimetre.
const OFF: f64 = 0.002;

/// Its tick, whose it is, whom it is for, which in a row, and how far off they are.
type Blow = (usize, u32, usize, u32, f64);

#[derive(serde::Deserialize)]
struct Bout {
    name: String,
    foes: Vec<Foe>,
    preys: Vec<Prey>,
    wall: Option<[Point; 2]>,
    #[serde(default)]
    hits: Vec<(usize, usize, usize)>,
    #[serde(default)]
    turns: Vec<(usize, usize, f64)>,
    #[serde(default)]
    maims: Vec<(usize, usize)>,
    dies: Option<usize>,
    noise: Option<(usize, f64, f64, f64)>,
    does: Vec<String>,
    blows: Vec<Blow>,
    trail: Vec<Vec<[f64; 3]>>,
}

#[derive(serde::Deserialize)]
struct Foe {
    at: Point,
    yaw: f64,
    bound: Option<Point>,
}

#[derive(serde::Deserialize)]
struct Prey {
    at: Point,
    goes: Vec<Point>,
    #[serde(default)]
    guards: bool,
    #[serde(default)]
    up: f64,
}

fn apart(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

struct Walled(Option<[Point; 2]>);

fn cross(a: Point, b: Point, p: Point) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

impl Ground for Walled {
    fn sees(&self, a: Point, b: Point) -> bool {
        self.0.is_none_or(|[p, q]| {
            cross(a, b, p) * cross(a, b, q) >= 0.0 || cross(p, q, a) * cross(p, q, b) >= 0.0
        })
    }

    fn way(&mut self, _: u32, from: Point, to: Point) -> Option<Point> {
        let mut on = to;
        if let Some([p, q]) = self.0.filter(|_| !self.sees(from, to)) {
            let long = apart(p, q) * 2.0;
            let [x, z] = [(q[0] - p[0]) / long, (q[1] - p[1]) / long];
            let ends = [[p[0] - x, p[1] - z], [q[0] + x, q[1] + z]];
            let far = |e: Point| apart(e, from) + apart(e, to);
            on = if far(ends[0]) <= far(ends[1]) {
                ends[0]
            } else {
                ends[1]
            };
        }
        let far = apart(from, on);
        (far > 0.02).then(|| [(on[0] - from[0]) / far, (on[1] - from[1]) / far])
    }
}

fn who(nth: usize) -> Quarry {
    if nth == 0 {
        Quarry {
            player: 1,
            ally: None,
        }
    } else {
        Quarry::villager(nth as u32)
    }
}

/// How far one was off at worst, how far it was turned off, the blows, and what each did.
fn fought(bout: &Bout) -> (f64, f64, Vec<Blow>, Vec<String>) {
    let mut own = 7u64;
    let mut dice = move || {
        own = own * 16_807 % 2_147_483_647;
        own as f64 / 2_147_483_647.0
    };
    let mut ground = Walled(bout.wall);
    let mut all: Vec<Brawler> = bout
        .foes
        .iter()
        .map(|f| {
            let mut one = Brawler::new([f.at[0], 0.0, f.at[1]], f.yaw);
            one.bound = f.bound;
            one
        })
        .collect();
    let mut at: Vec<Point> = bout.preys.iter().map(|p| p.at).collect();
    let mut does = vec![String::new(); all.len()];
    let (mut off, mut turned, mut blows) = (0f64, 0f64, Vec::new());
    for t in 0..bout.does[0].len() {
        for &(_, foe, by) in bout.hits.iter().filter(|h| h.0 == t) {
            all[foe].hurt(who(by));
        }
        for &(_, foe, long) in bout.turns.iter().filter(|h| h.0 == t) {
            all[foe].turned(long);
        }
        for &(_, foe) in bout.maims.iter().filter(|h| h.0 == t) {
            all[foe].armed = false;
        }
        if let Some((_, x, z, far)) = bout.noise.filter(|n| n.0 == t) {
            all.iter_mut().for_each(|b| b.hears([x, 0.0, z], far));
        }
        // The page looks at the player last.
        let mut marks: Vec<Mark> = (0..at.len())
            .filter(|&i| i > 0 || bout.dies.is_none_or(|d| t < d))
            .map(|i| Mark {
                who: who(i),
                foot: [at[i][0], bout.preys[i].up, at[i][1]],
                guards: bout.preys[i].guards,
                fights: false,
            })
            .collect();
        marks.sort_by_key(|m| m.who == who(0));
        let mut fray: Vec<(u32, &mut Brawler)> = (0..).zip(all.iter_mut()).collect();
        for s in fight(DT, &mut fray, &marks, &mut ground, &mut dice) {
            let nth = (0..at.len()).find(|&i| who(i) == s.at).unwrap();
            blows.push((t, s.by, nth, s.step, s.far));
            if s.far < MEETS {
                fray[s.by as usize].1.stops(STOPS);
            }
        }
        for (said, (_, b)) in does.iter_mut().zip(&fray) {
            said.push(match b.does() {
                Does::Idle => 'i',
                Does::Hunt => 'h',
                Does::Guard => 'g',
                Does::Strike => 's',
                Does::Reel => 'r',
            });
        }
        stride(DT, &mut fray);
        if t % EACH == EACH - 1 {
            for (b, trail) in all.iter().zip(&bout.trail) {
                let [x, z, yaw] = trail[t / EACH];
                off = off.max((b.foot[0] - x).hypot(b.foot[2] - z));
                let round = b.yaw - yaw;
                turned = turned.max(round.sin().atan2(round.cos()).abs());
            }
        }
        for (at, p) in at.iter_mut().zip(&bout.preys) {
            let [x, z] = p.goes[t / 30 % p.goes.len()];
            (at[0], at[1]) = (at[0] + x * DT, at[1] + z * DT);
        }
    }
    (off, turned, blows, does)
}

#[test]
fn raiders_fight_in_the_zone_as_they_do_on_a_page() {
    let bouts: Vec<Bout> = serde_json::from_str(include_str!("brawls.json")).unwrap();
    let mut wrong = Vec::new();
    for bout in &bouts {
        let (off, turned, blows, does) = fought(bout);
        let differ = does
            .iter()
            .zip(&bout.does)
            .map(|(a, b)| a.bytes().zip(b.bytes()).filter(|(a, b)| a != b).count())
            .max()
            .unwrap();
        let same = blows.len() == bout.blows.len()
            && blows.iter().zip(&bout.blows).all(|(a, b)| {
                (a.0, a.1, a.2, a.3) == (b.0, b.1, b.2, b.3) && (a.4 - b.4).abs() < OFF
            });
        println!(
            "{:18} {off:.3} m and {turned:.3} rad off, {} blows of {}, {differ} ticks at something else",
            bout.name,
            blows.len(),
            bout.blows.len()
        );
        if off > OFF || turned > OFF || differ > 0 || !same {
            wrong.push(&bout.name);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
