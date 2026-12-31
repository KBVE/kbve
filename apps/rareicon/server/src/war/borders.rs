//! A border a side's squads keep: each walks its own stretch of the line, and
//! a foe that comes over it is answered by the nearest squad free to go, not
//! by the whole front. Its line is laid into cells once, when drawn, so a
//! look asks each foe one cell.

use std::collections::HashSet;

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::{Crossed, Position, Soldier};
use rareicon_world::beat;

use super::{Banner, Commanded, Commander, Leg, Up, next_leg};
use crate::sight::SeenBy;

/// A drawn border, on an entity of its own. Its keepers are the banners whose
/// round names it; with none left, it goes.
#[derive(Component, Debug)]
pub(super) struct Border {
    side: u8,
    cells: HashSet<IVec2>,
    /// Enemy squads over it at the last look.
    over: Vec<u8>,
    /// Which of its squads went to which foe, while that foe is still over.
    answering: Vec<(u8, u8)>,
}

impl Border {
    pub(super) fn drawn(side: u8, line: &[Vec2]) -> Self {
        Border {
            side,
            cells: beat::cells(line, beat::beating().band),
            over: Vec::new(),
            answering: Vec::new(),
        }
    }
}

/// Sends `banner` off its stretch to `to`, fighting what it meets there, and
/// back to where it was going after.
fn detour(banner: &mut Banner, to: Vec2, regiments: &mut Query<Commanded>) {
    let back = Leg {
        goal: banner.goal,
        shape: banner.shape,
        turns_to: banner.turns_to,
        engages: banner.engages,
        foe: banner.foe,
    };
    let there = Leg {
        goal: to,
        shape: banner.shape,
        turns_to: None,
        engages: true,
        foe: None,
    };
    banner.then.splice(0..0, [there, back]);
    banner.halted = false;
    next_leg(banner, regiments);
}

/// Whether the link of `commander` is told of a foe over a border of `side`'s:
/// the other side is not told where it was seen.
fn hears(commander: &Commander, side: u8) -> bool {
    commander.side == side
}

/// Looks along every border for the enemy come over it since the last look,
/// and sends the nearest free squad keeping it at each.
pub(super) fn watch(
    mut borders: Query<(Entity, &mut Border)>,
    mut banners: Query<(Entity, &mut Banner)>,
    mut regiments: Query<Commanded>,
    foes: Query<(&Soldier, &Position, Option<&SeenBy>), Up>,
    mut links: Query<(&Commander, &mut MessageSender<Crossed>)>,
    mut commands: Commands,
) {
    for (entity, mut border) in &mut borders {
        let keepers: Vec<u8> = banners
            .iter()
            .filter(|(_, banner)| {
                banner
                    .round
                    .as_ref()
                    .is_some_and(|round| round.keeps() == Some(entity))
            })
            .flat_map(|(_, banner)| banner.squads.iter().map(|(squad, _)| *squad))
            .collect();
        if keepers.is_empty() {
            commands.entity(entity).despawn();
            continue;
        }
        let side = border.side;
        let mut over: Vec<(u8, Vec2)> = Vec::new();
        // Only a foe the side can see: the line can be drawn through fog.
        for (soldier, at, seen) in &foes {
            if soldier.side != side
                && seen.is_some_and(|seen| seen.by(side))
                && !over.iter().any(|(squad, _)| *squad == soldier.squad)
                && border.cells.contains(&beat::cell(at.0))
            {
                over.push((soldier.squad, at.0));
            }
        }
        over.sort_by_key(|(squad, _)| *squad);
        border
            .answering
            .retain(|(ours, foe)| keepers.contains(ours) && over.iter().any(|(one, _)| one == foe));
        let points: Vec<(u8, Vec2)> = regiments
            .iter()
            .filter(|(one, leaderless)| {
                one.side == side && !leaderless && one.standing > 0 && keepers.contains(&one.squad)
            })
            .map(|(one, _)| (one.squad, one.point))
            .collect();
        for (foe, at) in over.iter().copied() {
            if border.over.contains(&foe) {
                continue;
            }
            let busy: Vec<u8> = border.answering.iter().map(|(ours, _)| *ours).collect();
            let sent = beat::answering(&points, &busy, at);
            for squad in &sent {
                let found = banners
                    .iter_mut()
                    .find(|(_, banner)| banner.leads(side, *squad).is_some());
                if let Some((_, mut banner)) = found {
                    detour(&mut banner, at, &mut regiments);
                    border.answering.push((*squad, foe));
                }
            }
            for (commander, mut sender) in &mut links {
                if hears(commander, side) {
                    sender.send::<GameChannel>(Crossed {
                        at,
                        foe,
                        answered_by: sent.clone(),
                    });
                }
            }
        }
        border.over = over.into_iter().map(|(squad, _)| squad).collect();
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use mmorpg_net::dim2::{Beat, BeatKind};

    use super::super::tests::{post, regiment, soldier, walk_banners};
    use super::super::{Leaderless, Ranks, Regiment, Word, beats, field, meet};
    use super::*;

    fn goal_of(world: &mut World, squad: u8) -> Vec2 {
        let mut banners = world.query::<&Banner>();
        let found = banners
            .iter(world)
            .find(|one| one.leads(0, squad).is_some());
        found.expect("a keeper lost its round").goal
    }

    fn look(world: &mut World) {
        world.run_system_once(watch).unwrap();
        world.flush();
    }

    /// Three squads keeping a line across the field, each a body on its own
    /// third of it.
    fn kept() -> (World, Vec<Entity>, [Vec2; 2]) {
        let here = field();
        let line = [here - Vec2::X * 600.0, here + Vec2::X * 600.0];
        let mut world = World::new();
        let mut bodies = Vec::new();
        for squad in 0..3 {
            let at = line[0].lerp(line[1], (f32::from(squad) + 0.5) / 3.0);
            regiment(&mut world, 0, squad, at);
            bodies.push(soldier(&mut world, 0, squad, at));
        }
        let beat = Beat {
            squads: vec![2, 0, 1],
            stops: line.to_vec(),
            kind: BeatKind::Border,
            outposts: Vec::new(),
        };
        world
            .run_system_once(
                move |mut soldiers: Query<Ranks>,
                      mut regiments: Query<Commanded>,
                      mut banners: Query<(Entity, &mut Banner)>,
                      mut commands: Commands| {
                    beats::walk(
                        &beat,
                        0,
                        &[],
                        &mut soldiers,
                        &mut regiments,
                        &mut banners,
                        &mut commands,
                    );
                },
            )
            .unwrap();
        world.flush();
        (world, bodies, line)
    }

    #[test]
    fn a_border_is_shared_out_one_stretch_a_squad_in_the_order_they_stand() {
        let (mut world, _, line) = kept();
        let third = line[0].distance(line[1]) / 3.0;
        for squad in 0..3 {
            let along = beat::along(&line, goal_of(&mut world, squad));
            assert!(
                (along - third * f32::from(squad)).abs() < 48.0,
                "squad {squad} starts {along} along"
            );
        }
    }

    #[test]
    fn a_foe_come_over_a_border_draws_one_squad_which_goes_back_after() {
        let (mut world, bodies, line) = kept();
        let before: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        let over = line[0].lerp(line[1], 0.8) + Vec2::Y * 8.0;
        let foe = seen_foe(&mut world, 4, over);
        look(&mut world);
        let after: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        let sent: Vec<usize> = (0..3).filter(|nth| after[*nth] != before[*nth]).collect();
        assert_eq!(sent, vec![2], "not the nearest one alone");
        assert!(after[2].distance(over) < 48.0);

        look(&mut world);
        assert_eq!(goal_of(&mut world, 2), after[2], "sent twice at one foe");

        world.despawn(foe);
        for _ in 0..200 {
            if goal_of(&mut world, 2) == before[2] {
                break;
            }
            let at = post(&world, bodies[2]);
            world.get_mut::<Position>(bodies[2]).unwrap().0 = at;
            walk_banners(&mut world, 0.5);
        }
        assert_eq!(goal_of(&mut world, 2), before[2], "it never went back");
    }

    /// A foe of side 1, which side 0 can see.
    fn seen_foe(world: &mut World, squad: u8, at: Vec2) -> Entity {
        let foe = soldier(world, 1, squad, at);
        world.entity_mut(foe).insert(SeenBy(1));
        foe
    }

    #[test]
    fn a_foe_over_a_border_unseen_draws_nobody_and_is_not_told() {
        let (mut world, _, line) = kept();
        let before: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        let over = line[0].lerp(line[1], 0.8) + Vec2::Y * 8.0;
        soldier(&mut world, 1, 4, over);
        look(&mut world);
        let after: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        assert_eq!(before, after, "a border found a foe through the fog");
    }

    #[test]
    fn a_foe_off_the_border_draws_nobody() {
        let (mut world, _, line) = kept();
        let before: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        seen_foe(&mut world, 4, line[0].lerp(line[1], 0.5) + Vec2::Y * 400.0);
        look(&mut world);
        let after: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        assert_eq!(before, after);
    }

    #[test]
    fn a_border_whose_squads_are_all_told_otherwise_goes() {
        let (mut world, ..) = kept();
        let mut banners = world.query_filtered::<Entity, With<Banner>>();
        let all: Vec<Entity> = banners.iter(&world).collect();
        for one in all {
            world.despawn(one);
        }
        look(&mut world);
        assert_eq!(world.query::<&Border>().iter(&world).count(), 0);
    }

    #[test]
    fn a_keeper_with_nobody_standing_is_not_the_one_sent() {
        let (mut world, bodies, line) = kept();
        world.despawn(bodies[2]);
        let mut regiments = world.query::<&mut Regiment>();
        for mut one in regiments.iter_mut(&mut world) {
            if one.squad == 2 {
                one.standing = 0;
            }
        }
        let before: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        let over = line[0].lerp(line[1], 0.8) + Vec2::Y * 8.0;
        seen_foe(&mut world, 4, over);
        look(&mut world);
        let after: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        let sent: Vec<usize> = (0..3).filter(|nth| after[*nth] != before[*nth]).collect();
        assert_eq!(sent, vec![1], "a squad with nobody up was sent at the foe");
    }

    #[test]
    fn a_leaderless_keeper_is_not_the_one_sent() {
        let (mut world, _, line) = kept();
        let mut regiments = world.query::<(Entity, &Regiment)>();
        let lost = regiments
            .iter(&world)
            .find(|(_, one)| one.squad == 2)
            .map(|(entity, _)| entity)
            .unwrap();
        world.entity_mut(lost).insert(Leaderless);
        let before: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        let over = line[0].lerp(line[1], 0.8) + Vec2::Y * 8.0;
        seen_foe(&mut world, 4, over);
        look(&mut world);
        let after: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        let sent: Vec<usize> = (0..3).filter(|nth| after[*nth] != before[*nth]).collect();
        assert_eq!(
            sent,
            vec![1],
            "a squad that hears no order was sent at the foe"
        );
    }

    #[test]
    fn a_wave_of_one_foe_squad_draws_one_keeper() {
        let (mut world, _, line) = kept();
        let before: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        for nth in 0..5 {
            let at = line[0].lerp(line[1], 0.78 + 0.01 * nth as f32) + Vec2::Y * 8.0;
            seen_foe(&mut world, 4, at);
        }
        look(&mut world);
        let after: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        let sent: Vec<usize> = (0..3).filter(|nth| after[*nth] != before[*nth]).collect();
        assert_eq!(
            sent,
            vec![2],
            "a wave of one squad drew more than one keeper"
        );
    }

    #[test]
    fn keepers_walk_on_past_a_foe_off_the_border() {
        let (mut world, _, line) = kept();
        let near = line[0].lerp(line[1], 0.5) + Vec2::Y * beat::beating().band * 3.0;
        seen_foe(&mut world, 4, near);
        let before: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        world.run_system_once(meet).unwrap();
        look(&mut world);
        let mut banners = world.query::<&Banner>();
        assert!(
            banners.iter(&world).all(|one| !one.halted),
            "a keeper stopped for a foe it walks past"
        );
        let mut regiments = world.query::<&Regiment>();
        assert!(
            regiments.iter(&world).all(|one| one.word == Word::Stand),
            "a keeper went at a foe off its border"
        );
        let after: Vec<Vec2> = (0..3).map(|squad| goal_of(&mut world, squad)).collect();
        assert_eq!(before, after, "a keeper left its round for a foe off it");
    }

    #[test]
    fn a_border_for_squads_of_the_other_side_keeps_nothing() {
        let here = field();
        let line = [here - Vec2::X * 600.0, here + Vec2::X * 600.0];
        let mut world = World::new();
        for squad in 0..3 {
            let at = line[0].lerp(line[1], (f32::from(squad) + 0.5) / 3.0);
            regiment(&mut world, 0, squad, at);
            soldier(&mut world, 0, squad, at);
        }
        let beat = Beat {
            squads: vec![0, 1, 2],
            stops: line.to_vec(),
            kind: BeatKind::Border,
            outposts: Vec::new(),
        };
        world
            .run_system_once(
                move |mut soldiers: Query<Ranks>,
                      mut regiments: Query<Commanded>,
                      mut banners: Query<(Entity, &mut Banner)>,
                      mut commands: Commands| {
                    beats::walk(
                        &beat,
                        1,
                        &[],
                        &mut soldiers,
                        &mut regiments,
                        &mut banners,
                        &mut commands,
                    );
                },
            )
            .unwrap();
        world.flush();
        assert_eq!(
            world.query::<&Banner>().iter(&world).count(),
            0,
            "the other side's border moved ours"
        );
        assert_eq!(
            world.query::<&Border>().iter(&world).count(),
            0,
            "a border was laid for squads not ours"
        );
    }

    #[test]
    fn a_crossing_is_told_only_to_the_side_whose_border_it_is() {
        let links = [Commander { side: 0 }, Commander { side: 1 }];
        for side in 0..2 {
            let told: Vec<u8> = links
                .iter()
                .filter(|one| hears(one, side))
                .map(|one| one.side)
                .collect();
            assert_eq!(
                told,
                vec![side],
                "a crossing of {side}'s border told {told:?}"
            );
        }
    }

    #[test]
    fn the_fastest_body_cannot_cross_a_border_between_two_looks() {
        use rareicon_world::array;
        use rareicon_world::sheet::{RUN_SPEED, WALK_SPEED};
        let beating = beat::beating();
        let riding = array::outriding();
        // An outrider's ride is counted against a run as well as a walk, so
        // this holds however it is ridden.
        let fastest = [RUN_SPEED, riding.walk, array::marching().pace]
            .into_iter()
            .fold(0.0, f32::max)
            * (riding.walk / WALK_SPEED).max(1.0);
        assert!(
            fastest * beating.looks < 2.0 * beating.band,
            "{fastest} px/s for {}s goes past a band {} wide",
            beating.looks,
            2.0 * beating.band
        );
    }
}
