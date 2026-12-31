//! How a robot gets about, and so which of the ship's ways it can take.

use crate::actors::crew::{LINKS, WAYS};

/// The stairs from the hold up to the upper deck: a link of `crew::LINKS`.
pub const STAIRS: (usize, usize) = (6, 7);

/// Its locomotion. Only `TwoWheel` is built; the rest are in
/// `docs/plans/rentearth-robots`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Kind {
    TwoWheel,
    Tracked,
    Legged,
    Hover,
}

impl Kind {
    /// Whether it can take the link from way `a` to way `b`: wheels and
    /// tracks take ramps but not stairs.
    pub fn crosses(self, (a, b): (usize, usize)) -> bool {
        let stairs = (a, b) == STAIRS || (b, a) == STAIRS;
        match self {
            Kind::TwoWheel | Kind::Tracked => !stairs,
            Kind::Legged | Kind::Hover => true,
        }
    }

    /// The ways from `from` to `to` over the links it can take, both ends
    /// in, or none if it cannot get there.
    pub fn route(self, from: usize, to: usize) -> Option<Vec<usize>> {
        let mut came = [usize::MAX; WAYS.len()];
        came[from] = from;
        let mut open = std::collections::VecDeque::from([from]);
        while let Some(at) = open.pop_front() {
            for &(a, b) in LINKS.iter().filter(|link| self.crosses(**link)) {
                let next = match (a == at, b == at) {
                    (true, _) => b,
                    (_, true) => a,
                    _ => continue,
                };
                if came[next] == usize::MAX {
                    came[next] = at;
                    open.push_back(next);
                }
            }
        }
        if came[to] == usize::MAX {
            return None;
        }
        let mut way = vec![to];
        while let Some(&last) = way.last()
            && last != from
        {
            way.push(came[last]);
        }
        way.reverse();
        Some(way)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn climbs(way: &[usize]) -> bool {
        way.windows(2)
            .any(|w| (w[0], w[1]) == STAIRS || (w[1], w[0]) == STAIRS)
    }

    /// Wheels and tracks never route by the stairs, so the upper deck is out
    /// of their reach from below; legs and hovering take them.
    #[test]
    fn wheels_keep_off_the_stairs() {
        for kind in [Kind::TwoWheel, Kind::Tracked] {
            for from in 0..WAYS.len() {
                for to in 0..WAYS.len() {
                    if let Some(way) = kind.route(from, to) {
                        assert!(!climbs(&way), "{kind:?} {from}->{to}: {way:?}");
                    }
                }
            }
            assert_eq!(kind.route(3, 8), None);
            assert_eq!(kind.route(5, 0), Some(vec![5, 4, 3, 2, 1, 0]));
        }
        for kind in [Kind::Legged, Kind::Hover] {
            assert!(climbs(&kind.route(0, 12).unwrap()));
        }
    }
}
