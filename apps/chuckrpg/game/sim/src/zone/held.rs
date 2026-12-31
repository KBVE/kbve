//! Whether whoever comes to a house from outside can get to where nobody gets off from.

use super::slides::gets_off;
use super::*;
use std::collections::{HashMap, HashSet, VecDeque};

/// How far apart the places looked at are, along and up, and in how many ways one goes on from each: about a house, and where it is cramped.
const COARSE: ([f32; 2], usize) = ([0.2, 0.25], 8);
const FINE: ([f32; 2], usize) = ([0.04, 0.05], 24);
/// Where no more than so many of the ways are open it is cramped, and looked at finely this far about, metres.
const OPEN: usize = 4;
const ABOUT: f32 = 0.6;
/// How far out from a house's outline one begins and may go, metres.
const OUT: f32 = 1.5;

type Key = [i32; 3];

fn key(at: Vector, [along, up]: [f32; 2]) -> Key {
    [at.x / along, at.y / up, at.z / along].map(|v| v.round() as i32)
}

struct Search<'a> {
    physics: &'a PhysicsWorld,
    land: &'a Valley,
    ch: CharacterHandle,
}

impl Search<'_> {
    /// Where one is who goes a way from `foot`, walking for some ticks or by a leap.
    fn goes(
        &self,
        foot: Vector,
        way: f32,
        jump: bool,
        shut_in: bool,
        ticks: usize,
    ) -> Option<Vector> {
        let (mut ch, mut rise) = (self.ch, Rise((jump && shut_in).then_some(HEAVE)));
        let mut sweep = self.physics.sweep(&ch);
        sweep.foot = foot;
        for t in 0..TICK_HZ as usize * 3 {
            let input = Input {
                x: way.sin(),
                z: way.cos(),
                jump: jump && t == 0 && !shut_in,
                ..Input::default()
            };
            stride(
                &input,
                &mut rise,
                &mut ch,
                &mut sweep,
                self.physics,
                self.land,
            );
            if rise.0.is_none() && t + 1 >= ticks {
                return Some(sweep.foot);
            }
        }
        None
    }

    /// Every place one comes to from `begin` that is `within`, and in how many ways each is open.
    fn flood(
        &self,
        begin: Vec<Vector>,
        (grain, ways): ([f32; 2], usize),
        ticks: usize,
        within: impl Fn(Vector) -> bool,
    ) -> Vec<(Vector, usize, bool)> {
        let mut seen: HashSet<Key> = begin.iter().map(|&at| key(at, grain)).collect();
        let mut next = VecDeque::from(begin);
        let mut all = vec![];
        while let Some(foot) = next.pop_front() {
            let shut_in = shut(self.physics, self.land, foot);
            let mut open = 0;
            for n in 0..ways * 2 {
                let way = (n / 2) as f32 * std::f32::consts::TAU / ways as f32;
                let Some(at) = self.goes(foot, way, n % 2 == 1, shut_in, ticks) else {
                    continue;
                };
                open += usize::from(n % 2 == 0 && super::gap(at, foot) > RUN * DT * 0.9);
                if within(at) && seen.insert(key(at, grain)) {
                    next.push_back(at);
                }
            }
            all.push((foot, open, shut_in));
        }
        all
    }

    /// How many places one comes to at a house, how many where it is cramped, and those one is held at, half a metre apart.
    fn held(&self, near: impl Fn(Vector) -> bool, begin: Vector) -> (usize, usize, Vec<Vector>) {
        let reached = self.flood(vec![begin], COARSE, 3, near);
        let cramped: Vec<_> = reached
            .iter()
            .filter(|(_, open, shut_in)| *open <= OPEN || *shut_in)
            .map(|&(at, ..)| at)
            .collect();
        let mut about: HashMap<Key, Vec<Vector>> = HashMap::new();
        for &at in &cramped {
            about.entry(key(at, [ABOUT; 2])).or_default().push(at);
        }
        let finely = self.flood(cramped, FINE, 1, |at| {
            let [x, y, z] = key(at, [ABOUT; 2]);
            (0..27).any(|n| {
                about
                    .get(&[x + n % 3 - 1, y + n / 3 % 3 - 1, z + n / 9 - 1])
                    .is_some_and(|all| all.iter().any(|p| (at - *p).length() < ABOUT))
            })
        });
        let mut held: Vec<Vector> = vec![];
        for &(at, _, shut_in) in &finely {
            if shut_in
                && held.iter().all(|p| (at - *p).length() > 0.5)
                && ![false, true]
                    .map(|jump| gets_off(self.physics, self.land, self.ch, at, jump))
                    .contains(&true)
            {
                held.push(at);
            }
        }
        (reached.len(), finely.len(), held)
    }
}

/// Long: `HOUSE=<n>` looks at one of steads.txt alone. To be run by hand for a new house, or one whose solids are others.
#[test]
#[ignore = "takes minutes for each house"]
fn nobody_who_comes_from_outside_is_held_in_a_house() {
    let land = Valley::baked();
    let mut physics = PhysicsWorld::new(config());
    physics.add_colliders((0, 0), land.colliders());
    let ch = physics.spawn_character(Vector::ZERO);
    let search = Search {
        physics: &physics,
        land: &land,
        ch,
    };
    let only: Option<Vec<usize>> = std::env::var("HOUSE")
        .ok()
        .map(|s| s.split(',').map(|n| n.parse().unwrap()).collect());
    let steads: Vec<_> = land
        .houses()
        .into_iter()
        .enumerate()
        .filter(|(i, _)| only.as_ref().is_none_or(|all| all.contains(i)))
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let hands = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(steads.len());
    let held: Vec<String> = std::thread::scope(|scope| {
        let hands: Vec<_> = (0..hands)
            .map(|_| {
                scope.spawn(|| {
                    let mut all = vec![];
                    while let Some(&(i, [mx, mz, corner])) =
                        steads.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                    {
                        let mut begin = (0..64).map(|n| {
                            let way = n as f32 * std::f32::consts::TAU / 64.0;
                            let far = corner + OUT / 2.0;
                            let (x, z) = (mx + way.sin() * far, mz + way.cos() * far);
                            Vector::new(x, land.height(x, z), z)
                        });
                        let begin = begin
                            .find(|&at| {
                                roomy(&physics, at)
                                    && !shut(&physics, &land, at + CARRIED)
                                    && land.storey(at.x, at.z).is_none()
                            })
                            .expect("a place outside");
                        let far = corner + OUT;
                        let (places, finely, held) =
                            search.held(|at| (at.x - mx).hypot(at.z - mz) < far, begin + CARRIED);
                        println!("house {i}: {places} places, {finely} finely, held at {held:?}");
                        all.extend(held.iter().map(|at| format!("house {i}: {at:?}")));
                    }
                    all
                })
            })
            .collect();
        hands
            .into_iter()
            .flat_map(|hand| hand.join().unwrap())
            .collect()
    });
    assert!(held.is_empty(), "held at {held:#?}");
}
