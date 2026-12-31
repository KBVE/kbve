//! The city's own beasts: not foes where they live, each at a duty.
//!
//! - The guardians, four in white (the pack's second skin), stand a post in
//!   a square, facing out from it.
//! - The patrol, eight in purple (its third), walks a loop in two files.
//! - The loner, one in black (its first), keeps to itself far off, and now
//!   and then moves a few paces.
//!
//! A group has an anchor (its post, the head of the patrol, the loner's
//! spot) and each member a place about it (its slot, turned with the
//! anchor); a member walks to its place, running if it has fallen well
//! behind, and stands facing the anchor's way. Shoot one and its whole group
//! turns on the shooter (`Foe`), and comes back to its duty a while after
//! the shooter is out of its reach.
//!
//! The places are found round where the player first stands, on the same
//! deck (a top under each, near the player's height), until the city's
//! routes are written down.

use bevy::prelude::*;

use crate::world::anchor::{Carried, Rebased};

use super::ground;
use crate::actors::people::Player;
use crate::places::solid::Solids;

/// What a group does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Guardians,
    Patrol,
    Loner,
}

impl Role {
    /// Its skin: the guardians white, the patrol purple, the loner black.
    pub fn skin(self) -> u8 {
        match self {
            Role::Guardians => 2,
            Role::Patrol => 3,
            Role::Loner => 1,
        }
    }

    /// Its members' places about the anchor, metres right and ahead of it.
    pub fn slots(self) -> Vec<Vec2> {
        match self {
            // A square, three metres a side.
            Role::Guardians => vec![
                Vec2::new(-1.5, 1.5),
                Vec2::new(1.5, 1.5),
                Vec2::new(-1.5, -1.5),
                Vec2::new(1.5, -1.5),
            ],
            // Two files of four, two metres apart, behind the head.
            Role::Patrol => (0..8)
                .map(|i| Vec2::new(if i % 2 == 0 { -1.0 } else { 1.0 }, -2.2 * (i / 2) as f32))
                .collect(),
            Role::Loner => vec![Vec2::ZERO],
        }
    }
}

/// On a city beast: its group, and its place in it.
#[derive(Component, Clone, Copy, Debug)]
pub struct Duty {
    pub group: usize,
    pub slot: Vec2,
}

pub struct Group {
    pub role: Role,
    /// Where it is held from, and which way it faces.
    pub anchor: Vec3,
    pub yaw: f32,
    /// Where it goes, in turn (the patrol's loop, the loner's next spot).
    route: Vec<Vec3>,
    next: usize,
    home: Vec3,
    /// Seconds it stays turned on whoever shot it, once they are out of
    /// reach; nought when calm.
    pub provoked: f32,
    /// The loner's seconds until it moves again.
    wait: f32,
    /// Seconds it has been at its duty: what its members' straying and its
    /// own pace go by.
    clock: f32,
    /// The way to the next point of its loop, and seconds until it is
    /// looked for again; points with no way to them passed over since one
    /// had one.
    way: Vec<Vec3>,
    sought: f32,
    passed: usize,
    /// Where its head has been, oldest first, a stride apart.
    trail: Vec<Vec3>,
    /// How far its files stand apart, of their full width: less where
    /// there is no room abreast.
    wide: f32,
    /// Seconds until its head next halts, and seconds it is halted for.
    halts_in: f32,
    halted: f32,
}

#[derive(Resource, Default)]
pub struct Groups(pub Vec<Group>);

impl Carried for Groups {
    fn carry(&mut self, by: &Rebased) {
        for group in &mut self.0 {
            group.anchor.carry(by);
            group.yaw += by.yaw();
            group.route.carry(by);
            group.home.carry(by);
            group.way.carry(by);
            group.trail.carry(by);
        }
    }
}

/// Metres a second the patrol's head walks at, and the loner when it moves.
const PATROL_PACE: f32 = 1.4;
const LONER_PACE: f32 = 0.9;
/// Of its pace, how much the patrol's head quickens at most.
const PACE_VARIES: f32 = 0.15;
/// Metres apart its head's places are kept, and how many: enough for the
/// last of its files and more.
const STRIDE: f32 = 0.4;
const TRAILED: usize = 90;
/// Metres a member strays from its place, metres its distance behind
/// differs from its file's, and metres to a side there must be room for
/// the files to walk abreast.
const STRAYS: f32 = 0.3;
const LAGS: f32 = 0.5;
const ABREAST: f32 = 1.2;
/// Seconds between the head's halts, at least and at most, and seconds one
/// lasts.
const HALTS: (f32, f32) = (22.0, 48.0);
const HALT: (f32, f32) = (2.5, 6.0);
/// Seconds a provoked group stays so after its shooter is out of its reach.
pub const PROVOKED: f32 = 40.0;
/// Metres off the player's height a place may be and still be their deck:
/// a hovercar's roof a metre up is not.
const SAME_DECK: f32 = 0.4;

impl Groups {
    /// Where a member should be, and which way it should face.
    pub fn place(&self, duty: &Duty) -> Option<(Vec3, f32)> {
        let group = self.0.get(duty.group)?;
        // The patrol's are along the way its head went.
        let seed = duty.slot.x * 12.9898 + duty.slot.y * 78.233;
        let behind =
            -duty.slot.y + LAGS * (seed * 3.1).sin() + 0.4 * (group.clock * 0.17 + seed).sin();
        if group.role == Role::Patrol
            && let Some((at, way)) = group.behind(behind.max(0.0))
        {
            let across = Vec2::new(way.y, -way.x);
            let side = duty.slot.x * group.wide * (0.8 + 0.2 * (group.clock * 0.21 + seed).sin());
            let stray = Vec2::new(
                (group.clock * 0.37 + seed).sin(),
                (group.clock * 0.29 + seed * 1.7).cos(),
            ) * STRAYS;
            let xz = at.xz() + across * side + stray;
            return Some((Vec3::new(xz.x, at.y, xz.y), way.x.atan2(way.y)));
        }
        let turn = Quat::from_rotation_y(group.yaw);
        let right = (turn * Vec3::X).xz();
        let ahead = (turn * Vec3::Z).xz();
        let at = group.anchor.xz() + right * duty.slot.x + ahead * duty.slot.y;
        Some((Vec3::new(at.x, group.anchor.y, at.y), group.yaw))
    }

    /// The group turned on its shooter.
    pub fn provoke(&mut self, group: usize) {
        if let Some(group) = self.0.get_mut(group) {
            group.provoked = PROVOKED;
        }
    }

    pub fn provoked(&self, group: usize) -> bool {
        self.0.get(group).is_some_and(|g| g.provoked > 0.0)
    }
}

impl Group {
    /// A group at its duty, held from `anchor` and facing `yaw`.
    fn at(role: Role, anchor: Vec3, yaw: f32, route: Vec<Vec3>) -> Self {
        Self {
            role,
            anchor,
            yaw,
            route,
            next: 0,
            home: anchor,
            provoked: 0.0,
            wait: 0.0,
            clock: 0.0,
            way: Vec::new(),
            sought: 0.0,
            passed: 0,
            trail: Vec::new(),
            wide: 1.0,
            halts_in: HALTS.0,
            halted: 0.0,
        }
    }

    /// Where its head was `metres` of its way ago, and the way it was
    /// going there; none until it has gone that far.
    fn behind(&self, metres: f32) -> Option<(Vec3, Vec2)> {
        let mut left = metres;
        let mut ahead = self.anchor;
        for at in self.trail.iter().rev() {
            let step = ahead.xz().distance(at.xz());
            if step >= left && step > 1e-3 {
                let way = (ahead.xz() - at.xz()) / step;
                let there = ahead.lerp(*at, left / step);
                return Some((there, way));
            }
            left -= step;
            ahead = *at;
        }
        None
    }
}

/// The way from `from` to `to` round what stands between: over what is
/// built by its navmesh, over the ground by the survey of it.
fn way_to(
    decks: Option<&crate::actors::people::decks::Decks>,
    nav: Option<&crate::actors::people::nav::Nav>,
    from: Vec3,
    to: Vec3,
) -> Option<Vec<Vec3>> {
    decks
        .and_then(|decks| decks.route(from, to))
        .or_else(|| {
            let way = nav?.route(from.xz(), to.xz())?;
            Some(
                way.into_iter()
                    .map(|at| Vec3::new(at.x, from.y, at.y))
                    .collect(),
            )
        })
        .filter(|way: &Vec<Vec3>| !way.is_empty())
}

/// A number from nought to one that differs seed to seed.
fn chance(seed: f32) -> f32 {
    (seed.sin() * 43_758.547).fract().abs()
}

/// A place `metres` from `from` toward `angle` (radians round from +Z) on
/// the same deck as `from`, if there is one.
fn on_deck(solids: &Solids, from: Vec3, angle: f32, metres: f32) -> Option<Vec3> {
    let at = from.xz() + Vec2::new(angle.sin(), angle.cos()) * metres;
    clear(solids, Vec3::new(at.x, from.y, at.y))
}

/// The place on the deck at `at`'s height, if there is deck under it and
/// room for a body over it (no crate, no parked hovercar).
fn clear(solids: &Solids, at: Vec3) -> Option<Vec3> {
    let y = ground(solids, at.xz(), at.y + SAME_DECK + 0.5);
    let feet = Vec3::new(at.x, y, at.z);
    ((y - at.y).abs() < SAME_DECK && solids.stands(feet)).then_some(feet)
}

/// The first of `tries` angles round `from` with deck `metres` off.
fn find(solids: &Solids, from: Vec3, start: f32, metres: f32) -> Option<(Vec3, f32)> {
    (0..16).find_map(|i| {
        let angle = start + i as f32 * std::f32::consts::TAU / 16.0;
        on_deck(solids, from, angle, metres).map(|p| (p, angle))
    })
}

/// Each group's place on the deck round where the player first stands:
/// the guardians' post, the patrol's loop, the loner's spot.
pub fn plan(solids: &Solids, start: Vec3) -> Vec<Group> {
    let mut groups = Vec::new();
    let group = Group::at;
    // The guardians' post: the first with room for the whole square.
    let post = [18.0, 14.0, 24.0, 30.0].into_iter().find_map(|metres| {
        (0..16).find_map(|i| {
            let angle = i as f32 * std::f32::consts::TAU / 16.0;
            let post = on_deck(solids, start, angle, metres)?;
            let turn = Quat::from_rotation_y(angle);
            Role::Guardians
                .slots()
                .iter()
                .all(|slot| {
                    let at = post + turn * Vec3::new(slot.x, 0.0, slot.y);
                    clear(solids, at).is_some()
                })
                .then_some((post, angle))
        })
    });
    if let Some((post, angle)) = post {
        // Facing out from the player's start, the way they look over it.
        groups.push(group(Role::Guardians, post, angle, Vec::new()));
    }
    // A loop of the points of eight that lie on the deck.
    let ring: Vec<Vec3> = (0..8)
        .filter_map(|i| {
            on_deck(
                solids,
                start,
                i as f32 * std::f32::consts::TAU / 8.0 + 0.4,
                35.0,
            )
        })
        .collect();
    if ring.len() >= 3 {
        groups.push(group(Role::Patrol, ring[0], 0.0, ring));
    }
    if let Some((spot, angle)) = find(solids, start, std::f32::consts::PI, 70.0) {
        groups.push(group(
            Role::Loner,
            spot,
            angle + std::f32::consts::PI,
            Vec::new(),
        ));
    }
    groups
}

/// Each group's anchor moved: the patrol's head along its loop, the loner
/// to a near spot now and then; and a provoked group calmed a while after
/// its shooter is out of its reach.
pub fn lead(
    time: Res<Time>,
    mut groups: ResMut<Groups>,
    player: Query<&Transform, With<Player>>,
    decks: Option<Res<crate::actors::people::decks::Decks>>,
    nav: Option<Res<crate::actors::people::nav::Nav>>,
    solids: Solids,
) {
    let dt = time.delta_secs();
    let player = player.single().map(|p| p.translation).ok();
    for (index, group) in groups.0.iter_mut().enumerate() {
        if group.provoked > 0.0
            && player.is_none_or(|p| p.distance(group.anchor) > super::AGGRO * 1.5)
        {
            group.provoked = (group.provoked - dt).max(0.0);
        }
        // A provoked group's anchor waits where it was for it to come back.
        if group.provoked > 0.0 {
            continue;
        }
        match group.role {
            Role::Guardians => {}
            Role::Patrol => {
                let Some(&goal) = group.route.get(group.next) else {
                    continue;
                };
                if group.halted > 0.0 {
                    group.halted -= dt;
                    continue;
                }
                group.clock += dt;
                group.halts_in -= dt;
                if group.halts_in <= 0.0 {
                    let odd = chance(group.clock * 3.7 + index as f32);
                    group.halts_in = HALTS.0 + odd * (HALTS.1 - HALTS.0);
                    group.halted = HALT.0 + chance(odd * 91.0) * (HALT.1 - HALT.0);
                    continue;
                }
                if goal.xz().distance(group.anchor.xz()) < 1.0 {
                    group.next = (group.next + 1) % group.route.len();
                    group.way.clear();
                    continue;
                }
                group.sought -= dt;
                if group.way.is_empty() || group.sought <= 0.0 {
                    group.sought = 2.0;
                    match way_to(decks.as_deref(), nav.as_deref(), group.anchor, goal) {
                        Some(way) => {
                            group.way = way;
                            group.passed = 0;
                        }
                        None if group.passed < group.route.len() => {
                            group.passed += 1;
                            group.next = (group.next + 1) % group.route.len();
                            group.way.clear();
                            group.sought = 0.0;
                            continue;
                        }
                        None => group.way = vec![goal],
                    }
                }
                while group.way.len() > 1 && group.way[0].xz().distance(group.anchor.xz()) < 0.6 {
                    group.way.remove(0);
                }
                let to = group.way[0].xz() - group.anchor.xz();
                if to.length() < 1e-3 {
                    group.way.clear();
                    continue;
                }
                group.yaw = turned(group.yaw, to.x.atan2(to.y), dt);
                let pace = PATROL_PACE * (1.0 + PACE_VARIES * (1.0 + (group.clock * 0.23).sin()));
                let at = group.anchor.xz() + to.normalize() * (pace * dt).min(to.length());
                let y = ground(&solids, at, group.anchor.y + 1.0);
                group.anchor = Vec3::new(at.x, y, at.y);
                if group
                    .trail
                    .last()
                    .is_none_or(|last| last.distance(group.anchor) > STRIDE)
                {
                    group.trail.push(group.anchor);
                    if group.trail.len() > TRAILED {
                        group.trail.remove(0);
                    }
                }
                let across = Vec3::new(to.y, 0.0, -to.x).normalize_or_zero() * ABREAST;
                let roomy = [1.0, -1.0]
                    .into_iter()
                    .all(|side| solids.room(group.anchor + across * side));
                let wanted = if roomy { 1.0 } else { 0.15 };
                group.wide += (wanted - group.wide) * (1.0 - (-2.0 * dt).exp());
            }
            Role::Loner => {
                group.wait -= dt;
                if group.wait > 0.0 {
                    continue;
                }
                match group.route.first().copied() {
                    Some(goal) => {
                        let to = goal.xz() - group.anchor.xz();
                        if to.length() < 0.5 {
                            group.route.clear();
                            group.wait = 20.0 + (index as f32 * 7.3 + time.elapsed_secs()) % 25.0;
                            continue;
                        }
                        group.yaw = turned(group.yaw, to.x.atan2(to.y), dt);
                        let at =
                            group.anchor.xz() + to.normalize() * (LONER_PACE * dt).min(to.length());
                        let y = ground(&solids, at, group.anchor.y + 1.0);
                        group.anchor = Vec3::new(at.x, y, at.y);
                    }
                    None => {
                        // A few paces from home, on the same deck.
                        let angle = (time.elapsed_secs() * 2.39) % std::f32::consts::TAU;
                        match on_deck(&solids, group.home, angle, 6.0) {
                            Some(spot) => group.route.push(spot),
                            None => group.wait = 5.0,
                        }
                    }
                }
            }
        }
    }
}

/// `yaw` round toward `wanted` the short way, at most two radians a second.
fn turned(yaw: f32, wanted: f32, dt: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let gap = (wanted - yaw + PI).rem_euclid(TAU) - PI;
    yaw + gap.clamp(-2.0 * dt, 2.0 * dt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_group_has_its_numbers_and_skin() {
        assert_eq!(Role::Guardians.slots().len(), 4);
        assert_eq!(Role::Patrol.slots().len(), 8);
        assert_eq!(Role::Loner.slots().len(), 1);
        assert_eq!(
            [Role::Guardians, Role::Patrol, Role::Loner].map(Role::skin),
            [2, 3, 1]
        );
    }

    #[test]
    fn a_place_turns_with_its_anchor() {
        let groups = Groups(vec![Group::at(
            Role::Guardians,
            Vec3::new(10.0, 5.0, 0.0),
            std::f32::consts::FRAC_PI_2,
            Vec::new(),
        )]);
        // Facing +X, a slot two ahead is two along +X.
        let (at, _) = groups
            .place(&Duty {
                group: 0,
                slot: Vec2::new(0.0, 2.0),
            })
            .unwrap();
        assert!((at - Vec3::new(12.0, 5.0, 0.0)).length() < 1e-4, "{at}");
    }

    /// A patrol whose head went ten metres along +X and then ten along +Z.
    fn turned_a_corner() -> Groups {
        let mut patrol = Group::at(Role::Patrol, Vec3::new(10.0, 0.0, 10.0), 0.0, Vec::new());
        patrol.trail = (0..=25)
            .map(|n| Vec3::new(n as f32 * STRIDE, 0.0, 0.0))
            .chain((1..=24).map(|n| Vec3::new(10.0, 0.0, n as f32 * STRIDE)))
            .collect();
        Groups(vec![patrol])
    }

    #[test]
    fn the_patrol_comes_round_a_corner_by_the_way_its_head_went() {
        let groups = turned_a_corner();
        // The last of the files are still on the first leg, beside the way
        // and not swung out through whatever the corner is round; the first
        // are on the second.
        for (i, slot) in Role::Patrol.slots().into_iter().enumerate() {
            let (at, _) = groups.place(&Duty { group: 0, slot }).unwrap();
            let off = match at.x < 10.0 - 1.5 {
                true => at.z.abs(),
                false => (at.x - 10.0).abs().min(at.z.abs()),
            };
            assert!(
                off < 1.0 + STRAYS + 0.2,
                "member {i} at {at} is {off} off the way"
            );
        }
        let (first, _) = groups
            .place(&Duty {
                group: 0,
                slot: Vec2::new(-1.0, 0.0),
            })
            .unwrap();
        let (last, _) = groups
            .place(&Duty {
                group: 0,
                slot: Vec2::new(-1.0, -6.6),
            })
            .unwrap();
        assert!(first.z > 8.0 && last.z < 5.0, "{first} {last}");
    }

    #[test]
    fn no_two_of_the_patrol_keep_the_same_place_or_stand_still_in_it() {
        let mut groups = turned_a_corner();
        let places = |groups: &Groups| -> Vec<Vec3> {
            Role::Patrol
                .slots()
                .into_iter()
                .map(|slot| groups.place(&Duty { group: 0, slot }).unwrap().0)
                .collect()
        };
        let before = places(&groups);
        groups.0[0].clock += 4.0;
        let after = places(&groups);
        for (a, b) in before.iter().zip(&after) {
            assert!(a.distance(*b) > 0.02, "{a} did not stray");
        }
        // Each lags by its own amount: the two of a rank are not level.
        let ranks: Vec<f32> = before
            .chunks(2)
            .map(|rank| (rank[0].z - rank[1].z).abs() + (rank[0].x - rank[1].x).abs())
            .collect();
        assert!(ranks.iter().all(|gap| *gap > 0.5), "{ranks:?}");
    }

    #[test]
    fn its_files_close_up_where_there_is_no_room_abreast() {
        let mut groups = turned_a_corner();
        let slot = Vec2::new(1.0, -4.4);
        let abreast = groups.place(&Duty { group: 0, slot }).unwrap().0;
        groups.0[0].wide = 0.15;
        let in_file = groups.place(&Duty { group: 0, slot }).unwrap().0;
        let off = |at: Vec3| (at.x - 10.0).abs().min(at.z.abs());
        assert!(off(in_file) < off(abreast), "{in_file} {abreast}");
    }
}
