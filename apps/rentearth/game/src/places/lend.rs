//! A few lights handed among many sources: each comes on and goes out over
//! [`FADE`], keeps its source while it still counts, and is taken first from
//! what is out of sight.

/// Seconds a lent light takes to come on or go out.
pub const FADE: f32 = 0.5;
/// How many times more a newcomer must count than a held source to take its
/// light.
const HOLD: f32 = 1.5;

/// A source that wants a light: how much it counts, whether what it lights is
/// on screen, and how far it is.
pub struct Wish<K, V> {
    pub key: K,
    pub value: V,
    pub score: f32,
    pub seen: bool,
    pub far: f32,
}

struct Slot<K, V> {
    now: Option<(K, V)>,
    next: Option<(K, V)>,
    weight: f32,
    keep: bool,
    seen: bool,
    far: f32,
}

/// The lights, each with the source it lights and how far on it is.
pub struct Hand<K, V> {
    slots: Vec<Slot<K, V>>,
    fade: f32,
}

impl<K: Copy + PartialEq, V: Copy> Hand<K, V> {
    pub fn new(lights: usize) -> Self {
        Self::fading(lights, FADE)
    }

    /// As [`Hand::new`], each light coming on and going out over `fade`.
    pub fn fading(lights: usize, fade: f32) -> Self {
        Self {
            fade,
            slots: (0..lights)
                .map(|_| Slot {
                    now: None,
                    next: None,
                    weight: 0.0,
                    keep: false,
                    seen: false,
                    far: 0.0,
                })
                .collect(),
        }
    }

    fn holds(&self, key: K) -> bool {
        self.slots.iter().any(|slot| {
            slot.next.is_some_and(|(k, _)| k == key)
                || (slot.next.is_none() && slot.keep && slot.now.is_some_and(|(k, _)| k == key))
        })
    }

    /// The sources to light, from every one that wants a light now.
    pub fn choose(&mut self, wishes: &[Wish<K, V>]) {
        let find = |key: K| wishes.iter().find(|wish| wish.key == key);
        let mut ranked: Vec<(f32, usize)> = wishes
            .iter()
            .enumerate()
            .map(|(n, wish)| {
                let held = if self.holds(wish.key) { HOLD } else { 1.0 };
                (wish.score * held, n)
            })
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        ranked.truncate(self.slots.len());
        let wanted = |key: K| ranked.iter().any(|&(_, n)| wishes[n].key == key);

        for slot in &mut self.slots {
            if let Some((key, _)) = slot.now {
                match find(key) {
                    Some(wish) => {
                        slot.now = Some((key, wish.value));
                        slot.seen = wish.seen;
                        slot.far = wish.far;
                    }
                    None => slot.keep = false,
                }
            }
            if slot.next.is_some_and(|(key, _)| !wanted(key)) {
                slot.next = None;
            }
        }
        let mut entrants: Vec<usize> = ranked
            .iter()
            .map(|&(_, n)| n)
            .filter(|&n| !self.holds(wishes[n].key))
            .collect();
        entrants.reverse();
        let mut free: Vec<usize> = (0..self.slots.len())
            .filter(|&s| self.slots[s].next.is_none() && !self.slots[s].keep)
            .collect();
        let mut losers: Vec<usize> = (0..self.slots.len())
            .filter(|&s| {
                let slot = &self.slots[s];
                slot.keep && slot.next.is_none() && slot.now.is_some_and(|(key, _)| !wanted(key))
            })
            .collect();
        losers.sort_by(|&a, &b| {
            let (a, b) = (&self.slots[a], &self.slots[b]);
            b.seen.cmp(&a.seen).then(a.far.total_cmp(&b.far))
        });
        while let Some(n) = entrants.pop() {
            let Some(s) = free.pop().or_else(|| losers.pop()) else {
                break;
            };
            let wish = &wishes[n];
            let slot = &mut self.slots[s];
            slot.next = Some((wish.key, wish.value));
            if slot.now.is_none() {
                slot.now = slot.next.take();
                slot.keep = true;
                slot.weight = 0.0;
            }
            slot.seen = wish.seen;
            slot.far = wish.far;
        }
    }

    /// Each light brought `seconds` further on toward its source.
    pub fn step(&mut self, seconds: f32) {
        let by = seconds / self.fade;
        for slot in &mut self.slots {
            let on = slot.keep && slot.next.is_none() && slot.now.is_some();
            slot.weight = match on {
                true => (slot.weight + by).min(1.0),
                false => (slot.weight - by).max(0.0),
            };
            if slot.weight > 0.0 {
                continue;
            }
            if let Some(next) = slot.next.take() {
                slot.now = Some(next);
                slot.keep = true;
            } else if !slot.keep {
                slot.now = None;
            }
        }
    }

    /// Each light's source, and how far on it is.
    pub fn lights(&self) -> impl Iterator<Item = Option<(K, V, f32)>> + '_ {
        self.slots.iter().map(|slot| {
            slot.now
                .filter(|_| slot.weight > 0.0)
                .map(|(key, value)| (key, value, slot.weight))
        })
    }

    /// How far on the light of this source is.
    pub fn weight(&self, key: K) -> f32 {
        self.lights()
            .flatten()
            .filter(|(k, ..)| *k == key)
            .map(|(.., weight)| weight)
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(key: u32, score: f32, seen: bool) -> Wish<u32, ()> {
        Wish {
            key,
            value: (),
            score,
            seen,
            far: 100.0 / score,
        }
    }

    /// The most any light's brightness moves in one frame of a walk past a row
    /// of sources, turning as it goes.
    fn worst_step(mut hand: Hand<u32, ()>) -> f32 {
        let dt = 1.0 / 60.0;
        let mut last: Vec<f32> = vec![0.0; 64];
        let mut worst: f32 = 0.0;
        for frame in 0..1200 {
            let walked = frame as f32 * dt * 1.4;
            let facing = frame as f32 * dt * 1.5;
            let wishes: Vec<_> = (0..64u32)
                .filter_map(|n| {
                    let off = n as f32 * 1.7 - walked;
                    let far = (off * off + 9.0).sqrt();
                    let seen = (off.atan2(3.0) - facing.sin()).abs() < 0.9;
                    (far < 30.0).then_some(Wish {
                        key: n,
                        value: (),
                        score: (1.0 + (n % 5) as f32) / (far * far),
                        seen,
                        far,
                    })
                })
                .collect();
            if frame % 15 == 0 {
                hand.choose(&wishes);
            }
            hand.step(dt);
            for n in 0..64u32 {
                let now = hand.weight(n);
                worst = worst.max((now - last[n as usize]).abs());
                last[n as usize] = now;
            }
        }
        worst
    }

    #[test]
    fn a_light_walked_past_never_switches() {
        let worst = worst_step(Hand::new(6));
        assert!(
            worst <= 1.0 / 60.0 / FADE + 1e-4,
            "a light moved {worst} in a frame"
        );
    }

    #[test]
    fn a_light_comes_on_and_goes_out_over_the_fade() {
        let mut hand = Hand::new(1);
        hand.choose(&[wish(1, 1.0, true)]);
        hand.step(FADE / 2.0);
        assert!((hand.weight(1) - 0.5).abs() < 1e-4);
        hand.choose(&[]);
        hand.step(FADE / 4.0);
        assert!((hand.weight(1) - 0.25).abs() < 1e-4);
        hand.step(FADE);
        assert_eq!(hand.weight(1), 0.0);
    }

    #[test]
    fn a_slow_hand_fades_over_its_own_time() {
        let mut hand = Hand::fading(1, 2.0);
        hand.choose(&[wish(1, 1.0, true)]);
        hand.step(1.0);
        assert!((hand.weight(1) - 0.5).abs() < 1e-4);
    }

    #[test]
    fn a_held_light_is_kept_against_a_newcomer_a_little_brighter() {
        let mut hand = Hand::new(1);
        hand.choose(&[wish(1, 1.0, true)]);
        hand.step(FADE);
        hand.choose(&[wish(1, 1.0, true), wish(2, 1.2, true)]);
        hand.step(FADE);
        assert_eq!(hand.weight(1), 1.0);
        assert_eq!(hand.weight(2), 0.0);
    }

    #[test]
    fn the_light_given_up_is_the_one_out_of_sight() {
        let mut hand = Hand::new(2);
        hand.choose(&[wish(1, 2.0, true), wish(2, 1.0, false)]);
        hand.step(FADE);
        hand.choose(&[wish(1, 2.0, true), wish(2, 1.0, false), wish(3, 9.0, true)]);
        hand.step(FADE);
        hand.step(FADE);
        assert_eq!(hand.weight(1), 1.0);
        assert_eq!(hand.weight(2), 0.0);
        assert_eq!(hand.weight(3), 1.0);
    }
}
