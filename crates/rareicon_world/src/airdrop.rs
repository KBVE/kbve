//! A city's airborne squads: carried out to a fight by its warship, dropped
//! over it and glided down, and left to walk home once it is won.
//!
//! The warship's flight and each glide are closed forms of the moment they
//! began, for [`crate::clock`]'s reason: one component sent once is every
//! frame of it on every end, where a body moved each tick is a position sent
//! each tick.

use bevy_math::{IVec2, Vec2};

use crate::chunk::{TILE_SIZE, world_to_tile};
use crate::clock::WorldTime;
use crate::noise::smoothstep;
use crate::squad::{self, SCOUTS, Scout};
use crate::structures::{self, Storey};
use crate::transport::airship::{self, CRUISE};
use crate::transport::vehicle::Pose;
use crate::villagers::{Spot, middle, square_of};

/// Squads a city keeps for the warship to carry, besides its watch.
pub const AIRBORNE_SQUADS: usize = 2;

/// How near a hostile creature has to come to a city's edge for its warship
/// to be sent, in world pixels: forty tiles, past what its watch would see.
pub const ALERT: f32 = 640.0;

/// World units a second the warship flies at: twice the liner's, being
/// light and in a hurry.
pub const SPEED: f64 = airship::SPEED * 2.0;

/// Seconds the warship holds over the drop for everyone to be out, past the
/// last jump.
const HOLD_AFTER: f64 = 4.0;

/// Seconds between one trooper's jump and the next: a stick goes out one by
/// one, so nobody lands on anybody.
pub const JUMP_GAP: f64 = 0.8;

/// How far short of the creature the warship holds, in world units: troopers
/// land beside a fight rather than in its middle.
const STANDOFF: f32 = 96.0;

/// Tiles a second a trooper comes down at under its canopy.
pub const SINK: f32 = 3.0;

/// Seconds a trooper is down on one knee where it lands before it gets up to
/// fight. Only how it looks: nothing is spent.
pub const LANDING: f64 = 0.8;

/// How far apart two troopers land, at least, in world units.
const SPACING: f32 = 2.0 * TILE_SIZE as f32;

/// Furthest from the warship a trooper is let land, in tiles: past this the
/// ground is no good and it lands under the ship.
const REACH: i32 = 12;

/// What a body needs of the ground to come down on.
const FEET: f32 = 4.0;

/// The warship sent out from its tower: climbing off it, out over the drop,
/// holding there while its stick jumps, and home again.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sortie {
    /// Where it lies at its tower.
    pub home: Vec2,
    /// Where it holds for the drop.
    pub over: Vec2,
    /// When it cast off.
    pub launched: WorldTime,
    /// How many it carries out.
    pub stick: u8,
}

impl Sortie {
    /// Sent from `home` against a creature at `foe`, with `stick` aboard.
    pub fn against(home: Vec2, foe: Vec2, launched: WorldTime, stick: u8) -> Sortie {
        let short = (foe - home).length().min(STANDOFF);
        Sortie {
            home,
            over: foe - (foe - home).normalize_or_zero() * short,
            launched,
            stick,
        }
    }

    fn flight(&self) -> f64 {
        (2.0 * airship::CLIMB).max(self.home.distance(self.over) as f64 / SPEED)
    }

    fn hold(&self) -> f64 {
        f64::from(self.stick) * JUMP_GAP + HOLD_AFTER
    }

    /// When the `nth` of its stick jumps.
    pub fn jumps_at(&self, nth: usize) -> WorldTime {
        WorldTime {
            elapsed: self.launched.elapsed + self.flight() + nth as f64 * JUMP_GAP,
        }
    }

    /// When it is tied up at its tower again.
    pub fn back_at(&self) -> WorldTime {
        WorldTime {
            elapsed: self.launched.elapsed + 2.0 * self.flight() + self.hold(),
        }
    }

    /// Where it is at `now`: smoothed out and home along the straight line,
    /// bow first both ways, climbing off its tower as it goes and settling
    /// back on as it comes in, and up the whole time it holds.
    pub fn pose(&self, now: WorldTime) -> Pose {
        let (flight, hold) = (self.flight(), self.hold());
        let into = (now.elapsed - self.launched.elapsed).max(0.0);
        let out = (self.over - self.home).normalize_or(Vec2::X);
        let climbed =
            |seconds: f64| smoothstep(0.0, 1.0, (seconds / airship::CLIMB) as f32) * CRUISE;
        let along = |flown: f64| smoothstep(0.0, 1.0, (flown / flight) as f32);
        let (at, heading, up) = if into < flight {
            (
                self.home.lerp(self.over, along(into)),
                out.to_angle(),
                climbed(into),
            )
        } else if into < flight + hold {
            (self.over, out.to_angle(), CRUISE)
        } else if into < 2.0 * flight + hold {
            let flown = into - flight - hold;
            (
                self.over.lerp(self.home, along(flown)),
                (-out).to_angle(),
                climbed(flight - flown),
            )
        } else {
            (self.home, out.to_angle(), 0.0)
        };
        Pose {
            at,
            heading,
            up,
            floor: airship::floor_at(self.home),
            tied: None,
        }
    }

    /// How far up its deck is at `now`, in tiles: level with its tower's tied
    /// up, as the liner's is.
    pub fn deck_up(&self, now: WorldTime) -> f32 {
        structures::deck_height() + self.pose(now).up
    }

    /// Where the `nth` of its stick goes out from: along the keel from the
    /// stern, a step apart, so the stick leaves in file.
    pub fn door(&self, nth: usize, now: WorldTime) -> Vec2 {
        let pose = self.pose(now);
        let along = Vec2::from_angle(pose.heading);
        pose.at + along * (nth as f32 - f32::from(self.stick) / 2.0) * FEET * 2.0
    }
}

/// One trooper coming down: out of the door at `from`, `up` tiles over the
/// ground, onto `to`, sinking at [`SINK`] and drifting across as it does.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Descent {
    /// Where it jumped from, over the ground.
    pub from: Vec2,
    /// Where it lands.
    pub to: Vec2,
    /// How far up it jumped from, in tiles.
    pub up: f32,
    /// When it jumped.
    pub jumped: WorldTime,
}

/// Where a [`Descent`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coming {
    /// Under its canopy, hands up on the risers.
    Gliding,
    /// Down, on one knee.
    Landing,
    /// Up and done with it.
    Down,
}

impl Descent {
    /// Seconds under the canopy.
    pub fn glide(&self) -> f64 {
        f64::from(self.up.max(0.0) / SINK)
    }

    fn share(&self, now: WorldTime) -> f32 {
        let glide = self.glide();
        match glide > 0.0 {
            true => ((now.elapsed - self.jumped.elapsed) / glide).clamp(0.0, 1.0) as f32,
            false => 1.0,
        }
    }

    /// Over which point of the ground it is at `now`.
    pub fn at(&self, now: WorldTime) -> Vec2 {
        self.from.lerp(self.to, self.share(now))
    }

    /// How far up it is at `now`, in tiles.
    pub fn up_at(&self, now: WorldTime) -> f32 {
        self.up * (1.0 - self.share(now))
    }

    /// How fast it is going across the ground, in world units a second.
    pub fn drift(&self) -> Vec2 {
        let glide = self.glide();
        match glide > 0.0 {
            true => (self.to - self.from) / glide as f32,
            false => Vec2::ZERO,
        }
    }

    /// What it is doing at `now`.
    pub fn coming(&self, now: WorldTime) -> Coming {
        let since = now.elapsed - self.jumped.elapsed;
        if since < self.glide() {
            Coming::Gliding
        } else if since < self.glide() + LANDING {
            Coming::Landing
        } else {
            Coming::Down
        }
    }
}

/// A trooper in the warship's hold, carried with it and seen by nobody.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Embarked;

/// Whether a body can come down at `at`: open, level ground, no water, wall,
/// rock or house under it, and nothing on it to be pushed off.
pub fn safe(at: Vec2) -> bool {
    let tile = world_to_tile(at);
    crate::height::walkable(tile)
        && crate::height::fall(at).is_none()
        && !crate::is_water(tile)
        && crate::props::stone_at(tile).is_none()
        && structures::storey_at(at) == Storey::GROUND
        && structures::room_at(at, Storey::GROUND).is_none()
        && structures::clear_of_structures(at, FEET, None).distance(at) < 0.5
}

/// Where each of `stick` troopers lands round `over`: the safe tile middles
/// nearest it, [`SPACING`] apart, ring by ring. Where the ground runs out one
/// lands under the ship, and the walk from there sorts it out.
pub fn landing(over: Vec2, stick: usize) -> Vec<Vec2> {
    let middle = world_to_tile(over);
    let tile = TILE_SIZE as f32;
    let mut spots: Vec<Vec2> = Vec::with_capacity(stick);
    for ring in 0..=REACH {
        for tile_at in ring_of(middle, ring) {
            if spots.len() == stick {
                return spots;
            }
            let at = (tile_at.as_vec2() + Vec2::splat(0.5)) * tile;
            if safe(at) && spots.iter().all(|other| other.distance(at) >= SPACING) {
                spots.push(at);
            }
        }
    }
    spots.resize(stick, over);
    spots
}

/// The tiles `ring` steps out from `middle`, round it.
fn ring_of(middle: IVec2, ring: i32) -> Vec<IVec2> {
    if ring == 0 {
        return vec![middle];
    }
    let mut tiles = Vec::with_capacity(8 * ring as usize);
    for k in -ring..ring {
        tiles.push(middle + IVec2::new(k, -ring));
        tiles.push(middle + IVec2::new(ring, k));
        tiles.push(middle + IVec2::new(-k, ring));
        tiles.push(middle + IVec2::new(-ring, -k));
    }
    tiles
}

/// A city's warship and where its troopers board it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wing {
    /// The dock it lies at.
    pub dock: usize,
    /// Which of the tower's berths it lies at.
    pub face: Vec2,
    /// Where it lies there.
    pub home: Vec2,
    /// Where a trooper goes aboard: at the foot of the tower's lift, where
    /// its riders wait. A body on the ground is not yet walked up a tower's
    /// stair by anything but its keys, and the warship's gangway waits on
    /// the deck being a ship's own rather than the liner's.
    pub boards: Spot,
}

/// Furthest a dock may stand from a city's walls and still be its warship's,
/// in world units: a generated city's stands outside its walls, off a road.
const DOCK_REACH: f32 = 64.0 * TILE_SIZE as f32;

/// How far `at` is from `settlement`'s ground, nought inside it.
pub fn outside(settlement: &crate::settlement::SettlementRow, at: Vec2) -> f32 {
    let tile = TILE_SIZE as f32;
    let low = settlement.origin.as_vec2() * tile;
    let high = low + settlement.extent.as_vec2() * tile;
    at.distance(at.clamp(low, high))
}

/// The faces of dock `dock` the liners tie up at: one a route calling there.
fn liners_at(dock: usize) -> Vec<Vec2> {
    airship::routes()
        .iter()
        .enumerate()
        .filter(|(_, route)| route.stops.iter().any(|row| airship::dock(row) == dock))
        .map(|(route, _)| airship::berth(route, dock).face)
        .collect()
}

/// `settlement`'s warship: at the dock nearest its walls, on a berth no
/// liner ties up at. `None` where no dock stands near enough or has a berth
/// free.
pub fn wing_of(settlement: &crate::settlement::SettlementRow) -> Option<Wing> {
    let (dock, tower) = structures::all()
        .enumerate()
        .map(|(dock, tower)| (dock, tower, outside(settlement, tower.stands)))
        .filter(|(.., away)| *away <= DOCK_REACH)
        .min_by(|one, other| one.2.total_cmp(&other.2))
        .map(|(dock, tower, _)| (dock, tower))?;
    let liners = liners_at(dock);
    let face = structures::BERTHS
        .into_iter()
        .find(|face| !liners.contains(face))?;
    let foot = tower.gangway_foot(face);
    Some(Wing {
        dock,
        face,
        home: foot + face * (tower.gangway_gap(face) + 4.0 * TILE_SIZE as f32),
        boards: Spot {
            at: tower.boarding(),
            storey: Storey::GROUND,
        },
    })
}

/// Every city's airborne squads, as its watch is raised: scouts of the row
/// tagged `squad`, numbered on after the city's own squads and posted round
/// its square between them. Only a city keeps them, and only one with a dock
/// for its warship to lie at.
pub fn airborne() -> Vec<Scout> {
    let Some((npc, name)) = squad::raised_from() else {
        return Vec::new();
    };
    crate::settlement::settlements()
        .iter()
        .filter(|settlement| squad::kind_of(settlement) == Some("city"))
        .filter(|settlement| wing_of(settlement).is_some())
        .flat_map(|settlement| {
            let square = square_of(settlement);
            let own = squad::squads_in(settlement);
            let watch = own * SCOUTS;
            let carried = AIRBORNE_SQUADS * SCOUTS;
            (0..carried).filter_map(move |at| {
                let between = (2 * at + 1) * square.len() / (2 * (watch + carried));
                let tile = *square.get(between)?;
                Some(Scout {
                    town: settlement.id,
                    squad: (own + at / SCOUTS) as u8,
                    nth: (at % SCOUTS) as u8,
                    npc,
                    name,
                    post: Spot {
                        at: middle(tile),
                        storey: Storey::GROUND,
                    },
                    hall: middle(tile),
                    beat: Vec::new().into(),
                    night: Vec::new().into(),
                    walks: (0, 1),
                })
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_sortie() -> Sortie {
        Sortie::against(
            Vec2::new(1600.0, 1000.0),
            Vec2::new(2400.0, 1400.0),
            WorldTime::from_days(3.5),
            10,
        )
    }

    #[test]
    fn the_warship_holds_short_of_the_creature() {
        let sortie = a_sortie();
        let foe = Vec2::new(2400.0, 1400.0);
        assert!((sortie.over.distance(foe) - STANDOFF).abs() < 0.01);
    }

    #[test]
    fn the_warship_goes_out_holds_and_comes_home() {
        let sortie = a_sortie();
        let at = |seconds: f64| {
            sortie.pose(WorldTime {
                elapsed: sortie.launched.elapsed + seconds,
            })
        };
        assert_eq!(at(0.0).at, sortie.home);
        assert_eq!(at(0.0).up, 0.0);
        let first = sortie.jumps_at(0).elapsed - sortie.launched.elapsed;
        let last = sortie.jumps_at(9).elapsed - sortie.launched.elapsed;
        for seconds in [first, (first + last) / 2.0, last] {
            assert_eq!(
                at(seconds).at,
                sortie.over,
                "not over the drop at {seconds}"
            );
            assert_eq!(at(seconds).up, CRUISE, "not up at {seconds}");
        }
        let back = sortie.back_at().elapsed - sortie.launched.elapsed;
        assert!(at(back).at.distance(sortie.home) < 0.01);
        assert_eq!(at(back).up, 0.0);
    }

    #[test]
    fn nothing_of_the_warship_jumps_from_one_moment_to_the_next() {
        let sortie = a_sortie();
        let step = 0.05;
        let mut was = sortie.pose(sortie.launched);
        let mut seconds = step;
        while seconds < sortie.back_at().elapsed - sortie.launched.elapsed + 1.0 {
            let now = sortie.pose(WorldTime {
                elapsed: sortie.launched.elapsed + seconds,
            });
            assert!(
                now.at.distance(was.at) < (SPEED * step * 2.0) as f32,
                "jumped at {seconds}"
            );
            assert!(
                (now.up - was.up).abs() < 0.05 * CRUISE,
                "lift jumped at {seconds}"
            );
            was = now;
            seconds += step;
        }
    }

    #[test]
    fn a_trooper_glides_down_kneels_and_gets_up() {
        let jumped = WorldTime::from_days(3.5);
        let descent = Descent {
            from: Vec2::new(100.0, 100.0),
            to: Vec2::new(140.0, 100.0),
            up: 15.0,
            jumped,
        };
        let after = |seconds: f64| WorldTime {
            elapsed: jumped.elapsed + seconds,
        };
        assert_eq!(descent.coming(after(0.0)), Coming::Gliding);
        assert_eq!(descent.up_at(after(0.0)), 15.0);
        assert_eq!(descent.at(after(0.0)), descent.from);
        let glide = descent.glide();
        assert!((glide - 5.0).abs() < 1e-6);
        let halfway = descent.up_at(after(glide / 2.0));
        assert!((halfway - 7.5).abs() < 1e-3, "{halfway}");
        assert_eq!(descent.coming(after(glide + 0.1)), Coming::Landing);
        assert_eq!(descent.up_at(after(glide + 0.1)), 0.0);
        assert_eq!(descent.at(after(glide + 0.1)), descent.to);
        assert_eq!(descent.coming(after(glide + LANDING + 0.1)), Coming::Down);
    }

    #[test]
    fn a_stick_lands_apart_on_safe_ground() {
        let city = crate::settlement::settlements()
            .iter()
            .find(|row| row.slug == "rareford")
            .expect("rareford stands");
        let tile = TILE_SIZE as f32;
        // Just outside its south wall, as a creature at the gates would be.
        let over = Vec2::new(
            (city.origin.x as f32 + city.extent.x as f32 / 2.0) * tile,
            (city.origin.y as f32 - 6.0) * tile,
        );
        let spots = landing(over, 10);
        assert_eq!(spots.len(), 10);
        for (at, one) in spots.iter().enumerate() {
            assert!(safe(*one), "{one} is no ground to land on");
            for other in &spots[at + 1..] {
                assert!(one.distance(*other) >= SPACING, "{one} and {other} collide");
            }
        }
    }

    #[test]
    fn rareford_keeps_two_airborne_squads_and_a_village_none() {
        let all = airborne();
        let of = |slug: &str| {
            let town = crate::settlement::RowId::of(slug);
            all.iter().filter(|scout| scout.town == town).count()
        };
        assert_eq!(of("rareford"), AIRBORNE_SQUADS * SCOUTS);
        assert_eq!(of("long-field-village"), 0);
        let rareford = crate::settlement::RowId::of("rareford");
        let own = crate::settlement::settlements()
            .iter()
            .find(|row| row.id == rareford)
            .map_or(0, squad::squads_in);
        for scout in all.iter().filter(|scout| scout.town == rareford) {
            assert!(usize::from(scout.squad) >= own, "{scout:?}");
        }
    }

    #[test]
    fn rareford_has_a_warship_boarded_at_its_towers_lift() {
        let city = crate::settlement::settlements()
            .iter()
            .find(|row| row.slug == "rareford")
            .expect("rareford stands");
        let wing = wing_of(city).expect("rareford has a dock");
        assert_eq!(wing.boards.storey, Storey::GROUND);
        assert!(
            safe(wing.boards.at),
            "nobody can stand where the stick boards"
        );
        assert!(
            !liners_at(wing.dock).contains(&wing.face),
            "the warship lies at a liner's berth"
        );
    }
}
