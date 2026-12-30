//! A vehicle on its own entity: what it runs to, where that has it this
//! moment, and the deck a body stands on aboard it. Each end spawns its own
//! and places it off its own clock, as it does a tower: a vehicle's whereabouts
//! are a function of the hour both ends hold, so nothing of it is sent.

use bevy_math::Vec2;

use super::airship;
use crate::clock::WorldTime;

/// What a vehicle runs to: for the airship, its timetable between the docks.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[cfg_attr(feature = "bevy", require(Pose))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    /// Between [`airship::docks`], to [`airship::course`]: one ship of one
    /// route.
    Airship(airship::Ship),
}

impl Run {
    /// Where it has the vehicle at `now`.
    pub fn pose(self, now: WorldTime) -> Pose {
        match self {
            Run::Airship(ship) => {
                let course = airship::course(ship, now);
                Pose {
                    at: course.at,
                    heading: course.heading,
                    up: course.up,
                    floor: course.floor,
                    tied: course.docked,
                }
            }
        }
    }

    /// The deck aboard it, in its own frame.
    pub fn deck(self) -> Deck {
        match self {
            Run::Airship(_) => airship::DECK_SHAPE,
        }
    }
}

/// Where a vehicle is this moment.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Pose {
    /// Over this point of the ground, in world units.
    pub at: Vec2,
    /// Which way its bow points, in radians from east, as it moves rather
    /// than as it is drawn.
    pub heading: f32,
    /// How far its deck is above where it ties up, in tiles.
    pub up: f32,
    /// The ground that height is reckoned from, in tiles.
    pub floor: f32,
    /// Which dock it is tied up at, while it is.
    pub tied: Option<usize>,
}

/// What a body aboard stands on: an outline in the vehicle's own frame, `x`
/// toward the bow and `y` to port, in world units from the point the vehicle
/// is placed at, turned with it a facing at a time as its picture is. One per
/// kind of hull, however many of that kind fly.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deck {
    /// Its edge, round in order.
    pub outline: &'static [Vec2],
    /// What on it is not walked on, each a low and a high corner: a hatch
    /// and the rail round it.
    pub blocked: &'static [(Vec2, Vec2)],
    /// How many ways the vehicle is drawn facing, a turn apart in even steps.
    pub facings: u32,
}

impl Deck {
    /// Whether `local` is on it, and not in anything on it.
    pub fn holds(&self, local: Vec2) -> bool {
        self.within(local)
            && !self
                .blocked
                .iter()
                .any(|(low, high)| local.cmpgt(*low).all() && local.cmplt(*high).all())
    }

    fn within(&self, local: Vec2) -> bool {
        let edge = self.outline;
        let mut inside = false;
        for i in 0..edge.len() {
            let (a, b) = (edge[i], edge[(i + edge.len() - 1) % edge.len()]);
            if (a.y > local.y) != (b.y > local.y)
                && local.x < a.x + (local.y - a.y) / (b.y - a.y) * (b.x - a.x)
            {
                inside = !inside;
            }
        }
        inside
    }

    /// Where to head from `from` for `to`, both on it: straight there, or
    /// first to the corner of whatever blocked lies across the way that gets
    /// round it shortest, `clear` out from its edge.
    pub fn way(&self, from: Vec2, to: Vec2, clear: f32) -> Vec2 {
        let crosses = |a: Vec2, b: Vec2, low: Vec2, high: Vec2| {
            let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
            let d = b - a;
            for (p, q) in [
                (-d.x, a.x - low.x),
                (d.x, high.x - a.x),
                (-d.y, a.y - low.y),
                (d.y, high.y - a.y),
            ] {
                if p == 0.0 {
                    if q < 0.0 {
                        return false;
                    }
                } else {
                    let r = q / p;
                    if p < 0.0 {
                        t0 = t0.max(r);
                    } else {
                        t1 = t1.min(r);
                    }
                }
            }
            t0 < t1
        };
        for (low, high) in self.blocked {
            if !crosses(from, to, *low, *high) {
                continue;
            }
            let (out_low, out_high) = (*low - Vec2::splat(clear), *high + Vec2::splat(clear));
            let corners = [
                out_low,
                Vec2::new(out_high.x, out_low.y),
                out_high,
                Vec2::new(out_low.x, out_high.y),
            ];
            let open = |a: Vec2, b: Vec2| !crosses(a, b, *low, *high);
            // The whole way round, by one corner or two beside each other,
            // not just the corner nearest the line: from where that corner
            // sent it, the best one was the other, and a body went back and
            // forth between them by the hatch until it gave up.
            let mut best: Option<(f32, Vec2, Option<Vec2>)> = None;
            let mut offer = |length: f32, first: Vec2, second: Option<Vec2>| {
                if best.is_none_or(|(shortest, ..)| length < shortest) {
                    best = Some((length, first, second));
                }
            };
            for (k, first) in corners.iter().copied().enumerate() {
                if !open(from, first) {
                    continue;
                }
                if open(first, to) {
                    offer(from.distance(first) + first.distance(to), first, None);
                }
                for second in [corners[(k + 1) % 4], corners[(k + 3) % 4]] {
                    if open(second, to) {
                        let length =
                            from.distance(first) + first.distance(second) + second.distance(to);
                        offer(length, first, Some(second));
                    }
                }
            }
            let Some((_, first, second)) = best else {
                return to;
            };
            // Standing on the corner already, on to the next.
            return match from.distance(first) > 0.5 {
                true => first,
                false => second.unwrap_or(to),
            };
        }
        to
    }

    /// `local` held on it, `feet` in from its edge: where it is, if that is
    /// far enough in already, or else the nearest point of the edge stepped
    /// in by `feet`.
    pub fn keep(&self, local: Vec2, feet: f32) -> Vec2 {
        let edge = self.outline;
        let (mut near, mut gap, mut inward) = (local, f32::INFINITY, Vec2::ZERO);
        for i in 0..edge.len() {
            let (a, b) = (edge[i], edge[(i + 1) % edge.len()]);
            let t = ((local - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
            let on = a + (b - a) * t;
            if on.distance(local) < gap {
                gap = on.distance(local);
                near = on;
                // The outline runs anticlockwise, so in is to the left.
                inward = (b - a).perp().normalize_or_zero();
            }
        }
        let kept = match self.within(local) && gap >= feet {
            true => local,
            false => near + inward * feet,
        };
        self.blocked.iter().fold(kept, |at, (low, high)| {
            let (low, high) = (*low - Vec2::splat(feet), *high + Vec2::splat(feet));
            if !(at.cmpgt(low).all() && at.cmplt(high).all()) {
                return at;
            }
            // Out the nearest side.
            [
                (at.x - low.x, Vec2::new(low.x, at.y)),
                (high.x - at.x, Vec2::new(high.x, at.y)),
                (at.y - low.y, Vec2::new(at.x, low.y)),
                (high.y - at.y, Vec2::new(at.x, high.y)),
            ]
            .into_iter()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(at, |(_, out)| out)
        })
    }
}

#[cfg(feature = "bevy")]
pub use ecs::*;

#[cfg(feature = "bevy")]
mod ecs {
    use bevy_ecs::prelude::*;

    use super::Run;

    /// Marks a world whose vehicles are already out, so a client hosting its
    /// own world, which adds both ends' `Startup`, launches them once.
    #[derive(Resource)]
    struct Launched;

    /// Every vehicle on its own entity: each airship of each route.
    pub fn spawn(world: &mut World) {
        if world.contains_resource::<Launched>() {
            return;
        }
        world.insert_resource(Launched);
        for ship in super::airship::ships() {
            let run = Run::Airship(ship);
            world.spawn((run, run.deck()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_airship_is_where_its_course_has_it() {
        for (ship, seconds) in airship::ships().flat_map(|ship| {
            [0.0, airship::HOLD + 10.0, airship::leg() + 5.0].map(|seconds| (ship, seconds))
        }) {
            let now = WorldTime { elapsed: seconds };
            let pose = Run::Airship(ship).pose(now);
            let course = airship::course(ship, now);
            assert_eq!(pose.at, course.at);
            assert_eq!(pose.tied, course.docked);
        }
    }
}
