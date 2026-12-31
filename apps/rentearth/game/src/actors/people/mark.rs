//! A bounty's mark: whoever the step a bounty is on asks killed stands past
//! the broker until shot down, and going down counts as [`Slain`].

use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy_quests::{Journal, QuestState};

use super::{BROKER_ROW, Npc, Player};
use crate::actors::boss::Fighter;
use crate::actors::figure::Figure;
use crate::actors::sight::{Comes, PATIENCE, Sight};
use crate::actors::vitals::Vitals;
use crate::combat::hostile::{Shootable, Slain, loot, rolls};
use crate::items::loose::Shed;
use crate::places::solid::Solids;
use kbve_proto::kbve::quest::v1::{ObjectiveType, QuestCategory};

/// Metres past the broker, away from the player, a mark stands.
const OFF: f32 = 12.0;
/// Metres over or under the broker another place for one may be.
const LEVEL: f32 = 1.0;
const OUTFIT: &str = "soldier_v1";

#[derive(Component)]
pub struct Mark;

type Standing = (With<Mark>, Without<Felled>, Without<Player>);
type Others = (Without<Player>, Without<Mark>);

/// Felled, and counted.
#[derive(Component)]
pub struct Felled;

/// The npcdb rows the steps bounties under way are on ask killed.
fn wanted(journal: &Journal) -> impl Iterator<Item = &'static str> + '_ {
    let db = crate::base::rows::quests();
    db.iter()
        .filter(|(id, quest)| {
            quest.category == QuestCategory::Bounty as i32
                && journal.state(*id) == QuestState::Accepted
        })
        .filter_map(|(id, _)| journal.step(db, id))
        .flat_map(|step| &step.objectives)
        .filter(|goal| goal.r#type == ObjectiveType::Kill as i32)
        .flat_map(|goal| &goal.target_refs)
        .map(String::as_str)
}

/// The first of some places stood round the broker at `y` that the eye is off.
fn aside(post: Vec2, y: f32, away: Vec2, sight: &Sight, solids: &Solids) -> Option<Vec3> {
    (1..8)
        .filter_map(|n| {
            let turn = Vec2::from_angle(n as f32 * std::f32::consts::FRAC_PI_4);
            let at = post + turn.rotate(away) * OFF;
            let y = solids.top(at, y + LEVEL).filter(|top| *top > y - LEVEL)?;
            Some(Vec3::new(at.x, y, at.y))
        })
        .find(|at| !sight.sees(*at) && solids.stands(*at))
}

/// Where one wanted at `place` comes and whether by fading in, if yet: not
/// where it would be `seen` to, until that has been `waited` out.
fn comes_at(
    place: Vec3,
    seen: bool,
    other: impl FnOnce() -> Option<Vec3>,
    waited: f32,
) -> Option<(Vec3, bool)> {
    if !seen {
        return Some((place, false));
    }
    (other().map(|at| (at, false))).or_else(|| (waited >= PATIENCE).then_some((place, true)))
}

/// Stands each mark wanted past the broker once the player is set down, where
/// the eye is off, or faded in if it stays on,
/// moves the standing ones with the broker's post, and takes away any no
/// longer wanted.
#[allow(clippy::too_many_arguments)]
pub(super) fn appear(
    mut commands: Commands,
    journal: Option<Res<Journal>>,
    arrival: Option<Res<crate::places::city::Arrival>>,
    player: Query<&Transform, (With<Player>, Without<Npc>)>,
    npcs: Query<(&Npc, Ref<Transform>), Others>,
    mut marks: Query<(Entity, &Npc, &mut Transform, &mut Figure, Has<Comes>), Standing>,
    mut stood: Local<HashSet<String>>,
    (sight, solids): (Sight, Solids),
    (time, mut waited): (Res<Time>, Local<f32>),
) {
    let (Some(journal), Some(arrival)) = (journal, arrival) else {
        return;
    };
    if journal.is_changed() {
        stood.retain(|row| wanted(&journal).any(|want| want == row));
        for (mark, npc, ..) in &marks {
            if !stood.contains(&npc.0) {
                commands.entity(mark).despawn();
            }
        }
    }
    if *arrival != crate::places::city::Arrival::Arrived {
        return;
    }
    let Some((_, post)) = npcs.iter().find(|(npc, _)| npc.0 == BROKER_ROW) else {
        return;
    };
    let Ok(player) = player.single() else {
        return;
    };
    let away = (post.translation.xz() - player.translation.xz()).normalize_or(Vec2::NEG_Y);
    let at = post.translation.xz() + away * OFF;
    let y = post.translation.y;
    let place = Transform::from_xyz(at.x, y, at.y);
    let stand = Figure {
        yaw: (-away.x).atan2(-away.y),
        on: Some(y),
        ..default()
    };
    if post.is_changed() {
        for (mark, _, mut was, mut figure, comes) in &mut marks {
            if sight.sees(was.translation) || sight.sees(place.translation) {
                if !comes {
                    commands
                        .entity(mark)
                        .insert(Comes::there(place.translation, stand.yaw));
                }
                continue;
            }
            *was = place;
            figure.yaw = stand.yaw;
            figure.on = stand.on;
        }
    }
    for row in wanted(&journal) {
        if stood.contains(row) {
            continue;
        }
        // A boss keeps a place of their own (`boss::found`).
        let boss = Fighter::of(row).is_some();
        let seen = !boss && sight.sees(place.translation);
        *waited = if seen {
            *waited + time.delta_secs()
        } else {
            0.0
        };
        let other = || aside(post.translation.xz(), y, away, &sight, &solids);
        let Some((at, fades)) = comes_at(place.translation, seen, other, *waited) else {
            continue;
        };
        *waited = 0.0;
        stood.insert(row.to_owned());
        let Some((_, vitals)) = Vitals::creature(row) else {
            warn!("people: npcdb has no {row} with stats to stand as a mark");
            continue;
        };
        let mark = commands
            .spawn((
                Mark,
                Npc(row.to_owned()),
                vitals,
                Shootable {
                    centre: 1.0,
                    radius: 0.45,
                },
                Figure {
                    on: Some(at.y),
                    ..stand
                },
                crate::items::gear::Wears::parse(OUTFIT),
                Transform::from_translation(at),
            ))
            .id();
        if boss || fades {
            commands.entity(mark).insert(Comes::here());
        }
        super::embody(&mut commands, mark);
        info!("people: {row} stands at {at:.1}");
    }
}

pub(super) fn fell(
    mut commands: Commands,
    mut marks: Query<(Entity, &Npc, &Vitals, &Transform, &mut Figure), Standing>,
    mut slain: MessageWriter<Slain>,
    mut shed: MessageWriter<Shed>,
) {
    for (mark, npc, vitals, at, mut figure) in &mut marks {
        if vitals.health.now > 0.0 {
            continue;
        }
        figure.fallen = Some(0.0);
        commands.entity(mark).insert(Felled).remove::<Shootable>();
        for item in loot(&npc.0, rolls(mark.to_bits())) {
            shed.write(Shed {
                item,
                at: at.translation,
            });
        }
        slain.write(Slain {
            npc_ref: npc.0.clone(),
        });
        info!("people: {} is slain", npc.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard_lucky_out() -> Journal {
        let db = crate::base::rows::quests();
        let mut journal = Journal::default();
        journal.accept(db, db.id_for_ref("rentearth-zero-hour").unwrap());
        let (quest, objective) = journal.spoken_to(db, "rentearth-lucky").next().unwrap();
        journal.count(db, quest, objective, 1);
        journal
    }

    #[test]
    fn h0lybyte_is_wanted_once_lucky_is_heard_out_and_not_before() {
        let db = crate::base::rows::quests();
        let mut journal = Journal::default();
        assert_eq!(wanted(&journal).count(), 0);
        journal.accept(db, db.id_for_ref("rentearth-zero-hour").unwrap());
        assert_eq!(wanted(&journal).count(), 0, "lucky first");
        assert_eq!(
            wanted(&heard_lucky_out()).collect::<Vec<_>>(),
            ["rentearth-h0lybyte"]
        );
    }

    fn marks(app: &mut App) -> Vec<Vec3> {
        app.world_mut()
            .query_filtered::<&Transform, With<Mark>>()
            .iter(app.world())
            .map(|at| at.translation)
            .collect()
    }

    #[test]
    fn a_mark_stands_once_past_the_broker_and_follows_his_post() {
        use crate::places::city::Arrival;
        let mut app = app();
        app.insert_resource(heard_lucky_out())
            .insert_resource(Arrival::Holding);
        app.world_mut().spawn((Player, Transform::default()));
        let broker = app
            .world_mut()
            .spawn((Npc(BROKER_ROW.into()), Transform::from_xyz(0.0, 2.0, -4.0)))
            .id();
        app.update();
        assert!(marks(&mut app).is_empty(), "not before the player is down");
        app.insert_resource(Arrival::Arrived);
        app.update();
        app.update();
        assert_eq!(marks(&mut app), [Vec3::new(0.0, 2.0, -4.0 - OFF)]);
        app.world_mut()
            .entity_mut(broker)
            .insert(Transform::from_xyz(4.0, 2.0, 0.0));
        app.update();
        assert_eq!(marks(&mut app), [Vec3::new(4.0 + OFF, 2.0, 0.0)]);
        let zero_hour = crate::base::rows::quests()
            .id_for_ref("rentearth-zero-hour")
            .unwrap();
        app.world_mut().resource_mut::<Journal>().abandon(zero_hour);
        app.update();
        app.update();
        assert!(marks(&mut app).is_empty(), "taken away once not wanted");
        app.insert_resource(heard_lucky_out());
        app.update();
        app.update();
        assert_eq!(marks(&mut app).len(), 1, "stood again once wanted again");
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            bevy::asset::AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            avian3d::prelude::PhysicsPlugins::default(),
        ))
        .add_systems(Update, appear);
        app.finish();
        app.cleanup();
        app
    }

    #[test]
    fn a_mark_waits_for_the_eye_but_not_for_ever() {
        let place = Vec3::new(1.0, 2.0, 3.0);
        let other = Vec3::X;
        assert_eq!(comes_at(place, false, || None, 0.0), Some((place, false)));
        assert_eq!(
            comes_at(place, true, || Some(other), 0.0),
            Some((other, false))
        );
        assert_eq!(comes_at(place, true, || None, PATIENCE * 0.9), None);
        assert_eq!(
            comes_at(place, true, || None, PATIENCE),
            Some((place, true))
        );
    }

    /// Whoever it is, with the eye on the broker and past him all along.
    #[test]
    fn the_eye_held_on_the_place_a_mark_still_comes() {
        use crate::actors::camera::Eye;
        use bevy::camera::primitives::Frustum;
        let mut app = app();
        app.insert_resource(heard_lucky_out())
            .insert_resource(crate::places::city::Arrival::Arrived)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs_f32(0.1),
            ));
        app.world_mut().spawn((Player, Transform::default()));
        app.world_mut()
            .spawn((Npc(BROKER_ROW.into()), Transform::from_xyz(0.0, 2.0, -4.0)));
        let at = GlobalTransform::from_xyz(0.0, 4.0, 10.0);
        let frustum: Frustum =
            Projection::Perspective(PerspectiveProjection::default()).compute_frustum(&at);
        app.world_mut().spawn((Eye, at, frustum));
        for _ in 0..60 {
            app.update();
        }
        let mut fading = app.world_mut().query::<(&Mark, &Comes)>();
        assert_eq!(fading.iter(app.world()).count(), 1);
    }

    #[test]
    fn a_mark_shot_empty_falls_sheds_its_loot_and_is_slain_once() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Slain>()
            .add_message::<Shed>()
            .add_systems(Update, fell);
        let (_, mut vitals) = Vitals::creature("rentearth-h0lybyte").unwrap();
        vitals.health.now = 0.0;
        let mark = app
            .world_mut()
            .spawn((
                Mark,
                Npc("rentearth-h0lybyte".into()),
                vitals,
                Figure::default(),
                Transform::from_xyz(3.0, 1.0, -4.0),
            ))
            .id();
        app.update();
        app.update();
        assert!(app.world().get::<Figure>(mark).unwrap().fallen.is_some());
        let shed = app.world().resource::<Messages<Shed>>();
        let dropped: Vec<_> = shed
            .get_cursor()
            .read(shed)
            .map(|Shed { item, at }| (item.key.clone(), *at))
            .collect();
        assert_eq!(
            dropped,
            [("datamind-matrix".to_owned(), Vec3::new(3.0, 1.0, -4.0))]
        );
        let slain = app.world().resource::<Messages<Slain>>();
        let read: Vec<_> = slain.get_cursor().read(slain).cloned().collect();
        assert_eq!(
            read,
            [Slain {
                npc_ref: "rentearth-h0lybyte".into()
            }]
        );
    }
}
