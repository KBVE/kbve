//! A war's outposts: stops each side holds from the muster, which a route can
//! name and the enemy can take by standing in one with none of its holders
//! there, as docs/battledb's outpost row says. See #10.

use bevy::prelude::*;
use mmorpg_net::dim2::{OutpostRoll, Position, Soldier};
use rareicon_world::array::{self, SIDES};
use rareicon_world::beat;

use super::{FRONT, Up, ground};

/// One of a war's outposts, on an entity of its own.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Outpost {
    /// Which, numbered across both sides: a side's own first.
    pub(crate) nth: u8,
    /// The side that holds it now.
    pub(crate) side: u8,
    pub(crate) at: Vec2,
    /// Seconds the enemy has stood in it with none of its holders there.
    held: f32,
}

impl Outpost {
    pub(super) fn roll(&self) -> OutpostRoll {
        OutpostRoll {
            nth: self.nth,
            at: self.at,
            side: self.side,
        }
    }
}

/// Where `side`'s outposts stand round the field's `middle`: behind its line
/// and spread across the field, every other one further back, so a route
/// through them goes round and not back and forth along a line.
pub(super) fn placed(middle: Vec2, side: u8) -> Vec<Vec2> {
    let count = beat::outposting().count;
    let toward = if side == 0 { -Vec2::X } else { Vec2::X };
    let across = ground().size.y as f32 / 2.0 * rareicon_world::TILE_SIZE as f32 * 0.75;
    (0..count)
        .map(|nth| {
            let share = (f32::from(nth) + 0.5) / f32::from(count) * 2.0 - 1.0;
            let back = FRONT * if nth % 2 == 0 { 1.25 } else { 1.75 };
            array::open_near(middle + toward * back + Vec2::Y * across * share)
        })
        .collect()
}

/// Stands every side's outposts up round the field's `middle`.
pub(super) fn raise(commands: &mut Commands, middle: Vec2) {
    let count = beat::outposting().count;
    for side in 0..SIDES {
        for (nth, at) in placed(middle, side).into_iter().enumerate() {
            commands.spawn(Outpost {
                nth: side * count + nth as u8,
                side,
                at,
                held: 0.0,
            });
        }
    }
}

/// Weighs one outpost by who of each side stands in it for `seconds`: taken by
/// the one side in it once it has been there `takes` with none of its holders,
/// and held afresh the moment its holders come back or the enemy leaves.
fn weigh(outpost: &mut Outpost, inside: [u16; SIDES as usize], seconds: f32) {
    let holders = inside[usize::from(outpost.side)];
    let mut foes =
        (0..SIDES).filter(|side| *side != outpost.side && inside[usize::from(*side)] > 0);
    let taker = match (holders, foes.next(), foes.next()) {
        (0, Some(taker), None) => taker,
        _ => {
            outpost.held = 0.0;
            return;
        }
    };
    outpost.held += seconds;
    if outpost.held >= beat::outposting().takes {
        outpost.side = taker;
        outpost.held = 0.0;
    }
}

/// Weighs every outpost by who stands in it, on their feet, for `seconds`.
pub(super) fn tend(
    seconds: f32,
    outposts: &mut Query<&mut Outpost>,
    bodies: &Query<(&Soldier, &Position), Up>,
) {
    let radius = beat::outposting().radius;
    for mut outpost in outposts.iter_mut() {
        let mut inside = [0_u16; SIDES as usize];
        for (soldier, at) in bodies {
            if let Some(count) = inside.get_mut(usize::from(soldier.side))
                && at.0.distance_squared(outpost.at) <= radius * radius
            {
                *count = count.saturating_add(1);
            }
        }
        weigh(&mut outpost, inside, seconds);
    }
}

pub(super) fn hold(mut outposts: Query<&mut Outpost>, bodies: Query<(&Soldier, &Position), Up>) {
    tend(super::LOOK_EVERY.as_secs_f32(), &mut outposts, &bodies);
}

#[cfg(test)]
pub(super) mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::super::field;
    use super::super::tests::soldier;
    use super::*;

    fn raised() -> World {
        let mut world = World::new();
        world
            .run_system_once(|mut commands: Commands| raise(&mut commands, field()))
            .unwrap();
        world.flush();
        world
    }

    pub(in crate::war) fn outposts(world: &mut World) -> Vec<Outpost> {
        let mut found: Vec<Outpost> = world.query::<&Outpost>().iter(world).copied().collect();
        found.sort_by_key(|one| one.nth);
        found
    }

    fn tended(world: &mut World, seconds: f32) {
        world
            .run_system_once(
                move |mut outposts: Query<&mut Outpost>,
                      bodies: Query<(&Soldier, &Position), Up>| {
                    tend(seconds, &mut outposts, &bodies);
                },
            )
            .unwrap();
    }

    #[test]
    fn each_side_starts_holding_its_outposts_on_its_own_half() {
        let mut world = raised();
        let count = beat::outposting().count;
        let all = outposts(&mut world);
        assert_eq!(all.len(), usize::from(count) * usize::from(SIDES));
        for side in 0..SIDES {
            let ours: Vec<&Outpost> = all.iter().filter(|one| one.side == side).collect();
            assert_eq!(ours.len(), usize::from(count), "side {side}");
            for one in ours {
                assert_eq!(one.nth / count, side, "numbered with the other side's");
                let half = (one.at.x - field().x).signum();
                assert_eq!(half, -array::faces(side).x, "{one:?} on the far half");
            }
        }
    }

    /// The outpost `nth`, its holders gone, with `foes` of the other side in it
    /// and `holders` of its own.
    fn stood_in(nth: u8, foes: usize, holders: usize) -> (World, Outpost) {
        let mut world = raised();
        let outpost = outposts(&mut world)[usize::from(nth)];
        let foe = 1 - outpost.side;
        for _ in 0..foes {
            soldier(&mut world, foe, 0, outpost.at + Vec2::X * 10.0);
        }
        for _ in 0..holders {
            soldier(&mut world, outpost.side, 0, outpost.at - Vec2::X * 10.0);
        }
        (world, outpost)
    }

    #[test]
    fn a_foe_holding_an_outpost_uncontested_takes_it_once_its_time_is_up() {
        let takes = beat::outposting().takes;
        for nth in [0, beat::outposting().count] {
            let (mut world, was) = stood_in(nth, 1, 0);
            tended(&mut world, takes * 0.5);
            assert_eq!(
                outposts(&mut world)[usize::from(nth)].side,
                was.side,
                "taken early"
            );
            tended(&mut world, takes * 0.5);
            assert_eq!(
                outposts(&mut world)[usize::from(nth)].side,
                1 - was.side,
                "a foe held outpost {nth} its whole time and it stayed"
            );
        }
    }

    #[test]
    fn a_contested_outpost_is_not_taken_and_its_time_starts_again() {
        let takes = beat::outposting().takes;
        let (mut world, was) = stood_in(1, 3, 1);
        tended(&mut world, takes * 2.0);
        assert_eq!(
            outposts(&mut world)[1].side,
            was.side,
            "taken while contested"
        );

        let (mut world, was) = stood_in(1, 1, 0);
        tended(&mut world, takes * 0.75);
        soldier(&mut world, was.side, 0, was.at);
        tended(&mut world, beat::outposting().takes * 0.5);
        let mut holders = world.query_filtered::<Entity, With<Soldier>>();
        let theirs: Vec<Entity> = holders
            .iter(&world)
            .filter(|one| world.get::<Soldier>(*one).unwrap().side == was.side)
            .collect();
        for one in theirs {
            world.despawn(one);
        }
        tended(&mut world, takes * 0.5);
        assert_eq!(
            outposts(&mut world)[1].side,
            was.side,
            "time held before it was contested still counted"
        );
        tended(&mut world, takes * 0.5);
        assert_eq!(outposts(&mut world)[1].side, 1 - was.side);
    }

    #[test]
    fn a_body_down_or_out_of_the_radius_holds_nothing() {
        let takes = beat::outposting().takes;
        let (mut world, was) = stood_in(0, 1, 0);
        let far = was.at + Vec2::X * (beat::outposting().radius + 40.0);
        soldier(&mut world, was.side, 0, far);
        let down = soldier(&mut world, was.side, 0, was.at);
        world.entity_mut(down).insert(crate::session::Fallen::now());
        tended(&mut world, takes);
        assert_eq!(outposts(&mut world)[0].side, 1 - was.side);
    }
}
