//! People standing together, talking: made up on this end from where the
//! server has put them, with nothing more sent for it.
//!
//! The server walks a square's people to their places in circles of talk
//! (`rareicon_world::villagers::Villager::chat`); this sees whoever is
//! standing within talking distance of somebody else, turns them in toward
//! one another, and has one of each group say one of their row's small-talk
//! lines now and then. Who talks is this end's own choice, so two screens may
//! hear different halves of a conversation, which nobody can tell.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use mmorpg_net::NpcId;

use super::bodies::Dressed;
use super::talk::{Speech, Told};
use crate::GameSet;
use crate::actor::memao::{Facing, Working};
use crate::actor::player::{Player, Velocity};
use crate::actor::vitals::Dead;

/// World units within which two standing people are talking: across a
/// circle's ring, and short of the next circle's.
const TALK_REACH: f32 = 40.0;

/// Below this a body is standing.
const STIRRING: f32 = 1.0;

/// Seconds between looks at who is standing with whom.
const GATHER_EVERY: f32 = 0.5;

/// Seconds a line is said for, and one in this many turns is a pause.
const LINE_SECONDS: f32 = 4.0;

/// A body in a group of talk, and which: the group is known by its first
/// member, so it holds while the group does.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Conversing {
    /// The middle they stand round.
    pub middle: Vec2,
    pub group: Entity,
}

/// A [`Speech`] that is small talk, taken down when the talking moves on.
#[derive(Component)]
struct Chattering;

pub struct ChatterPlugin;

impl Plugin for ChatterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Looked>().add_systems(
            Update,
            (gather, face_in, speak)
                .chain()
                .after(GameSet::Simulate)
                .before(GameSet::Present),
        );
    }
}

#[derive(Resource, Default)]
struct Looked(f32);

/// Whether a body might talk, and where it stands.
type Talker = (
    Entity,
    &'static Transform,
    &'static Velocity,
    &'static NpcId,
    Has<Working>,
    Option<&'static Conversing>,
);

/// Who is standing within talking distance of whom, a couple of times a
/// second: a group of two or more is a [`Conversing`] round its middle.
fn gather(
    mut commands: Commands,
    time: Res<Time>,
    mut looked: ResMut<Looked>,
    talkers: Query<Talker, (With<Dressed>, Without<Player>, Without<Dead>)>,
) {
    looked.0 += time.delta_secs();
    if looked.0 < GATHER_EVERY {
        return;
    }
    looked.0 = 0.0;

    let standing: Vec<(Entity, Vec2, Option<Conversing>)> = talkers
        .iter()
        .filter(|(_, _, velocity, npc, working, _)| {
            !working
                && velocity.0.length() < STIRRING
                && !rareicon_world::villagers::small_talk(rareicon_world::sheet::NpcId(npc.0))
                    .is_empty()
        })
        .map(|(body, at, _, _, _, was)| (body, at.translation.truncate(), was.copied()))
        .collect();

    let groups = groups_of(&standing.iter().map(|(_, at, _)| *at).collect::<Vec<_>>());
    let mut talking = vec![None; standing.len()];
    for group in groups.into_iter().filter(|group| group.len() >= 2) {
        let middle = group.iter().map(|at| standing[*at].1).sum::<Vec2>() / group.len() as f32;
        let first = group
            .iter()
            .map(|at| standing[*at].0)
            .min()
            .unwrap_or(Entity::PLACEHOLDER);
        for at in group {
            talking[at] = Some(Conversing {
                middle,
                group: first,
            });
        }
    }
    let now: HashMap<Entity, Conversing> = standing
        .iter()
        .zip(&talking)
        .filter_map(|((body, _, _), talk)| talk.map(|talk| (*body, talk)))
        .collect();
    for (body, _, _, _, _, was) in &talkers {
        match (now.get(&body), was) {
            (Some(talk), Some(was))
                if talk.group == was.group && talk.middle.distance(was.middle) < 1.0 => {}
            (Some(talk), _) => {
                commands.entity(body).insert(*talk);
            }
            (None, Some(_)) => {
                commands.entity(body).remove::<Conversing>();
            }
            (None, None) => {}
        }
    }
}

/// Indices of `at` grouped by being within [`TALK_REACH`] of one another, a
/// chain at a time: filed in cells that wide, so each is only weighed against
/// its neighbours.
fn groups_of(at: &[Vec2]) -> Vec<Vec<usize>> {
    let cell = |at: Vec2| (at / TALK_REACH).floor().as_ivec2();
    let mut cells: HashMap<IVec2, Vec<usize>> = HashMap::default();
    for (n, here) in at.iter().enumerate() {
        cells.entry(cell(*here)).or_default().push(n);
    }
    let mut leader: Vec<usize> = (0..at.len()).collect();
    fn root(leader: &mut [usize], mut n: usize) -> usize {
        while leader[n] != n {
            leader[n] = leader[leader[n]];
            n = leader[n];
        }
        n
    }
    for (n, here) in at.iter().enumerate() {
        let home = cell(*here);
        for y in -1..=1 {
            for x in -1..=1 {
                let Some(near) = cells.get(&(home + IVec2::new(x, y))) else {
                    continue;
                };
                for other in near.iter().filter(|other| **other > n) {
                    if here.distance(at[*other]) <= TALK_REACH {
                        let (a, b) = (root(&mut leader, n), root(&mut leader, *other));
                        leader[a.max(b)] = a.min(b);
                    }
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::default();
    for n in 0..at.len() {
        let top = root(&mut leader, n);
        groups.entry(top).or_default().push(n);
    }
    groups.into_values().collect()
}

/// Everybody in a group turned in toward its middle while they stand.
fn face_in(mut talkers: Query<(&Transform, &Conversing, &Velocity, &mut Facing)>) {
    for (at, talk, velocity, mut facing) in &mut talkers {
        if velocity.0.length() >= STIRRING {
            continue;
        }
        let turned = Facing::along(talk.middle - at.translation.truncate(), *facing);
        if *facing != turned {
            *facing = turned;
        }
    }
}

/// Every [`LINE_SECONDS`], one of each group says a line of their row's small
/// talk, or nobody does for a breath; the rest stop. A server's line is never
/// talked over.
fn speak(
    mut commands: Commands,
    time: Res<Time>,
    mut said_turn: Local<Option<i64>>,
    talkers: Query<(
        Entity,
        &Conversing,
        &NpcId,
        Has<Told>,
        Has<Chattering>,
        Option<&crate::scenery::harvest::Folk>,
    )>,
    quiet: Query<Entity, (With<Chattering>, Without<Conversing>)>,
) {
    for body in &quiet {
        commands.entity(body).remove::<(Speech, Chattering)>();
    }
    let turn = (time.elapsed_secs() / LINE_SECONDS).floor() as i64;
    if *said_turn == Some(turn) {
        return;
    }
    *said_turn = Some(turn);

    let mut groups: HashMap<Entity, Vec<(Entity, NpcId, bool, bool, Option<&str>)>> =
        HashMap::default();
    for (body, talk, npc, told, chattering, folk) in &talkers {
        groups.entry(talk.group).or_default().push((
            body,
            *npc,
            told,
            chattering,
            folk.and_then(|folk| given(folk.0)),
        ));
    }
    let roll = |a: u32, b: i64| rareicon_world::noise::hash(IVec2::new(a as i32, b as i32));
    for (group, mut members) in groups {
        members.sort_by_key(|(body, ..)| *body);
        let pick = roll(group.index_u32(), turn) as usize % (members.len() + 1);
        let named: Vec<(Entity, &str)> = members
            .iter()
            .filter_map(|(body, .., given)| Some((*body, (*given)?)))
            .collect();
        for (at, (body, npc, told, chattering, _)) in members.into_iter().enumerate() {
            if told {
                continue;
            }
            if at != pick {
                if chattering {
                    commands.entity(body).remove::<(Speech, Chattering)>();
                }
                continue;
            }
            let others: Vec<&str> = named
                .iter()
                .filter(|(other, _)| *other != body)
                .map(|(_, given)| *given)
                .collect();
            let them = (!others.is_empty())
                .then(|| others[roll(body.index_u32() ^ 0x5eed, turn) as usize % others.len()]);
            let lines: Vec<&String> =
                rareicon_world::villagers::small_talk(rareicon_world::sheet::NpcId(npc.0))
                    .iter()
                    .filter(|line| them.is_some() || !line.contains(THEM))
                    .collect();
            if lines.is_empty() {
                continue;
            }
            let line = lines[roll(body.index_u32(), turn) as usize % lines.len()];
            let line = match them {
                Some(them) => line.replace(THEM, them),
                None => line.clone(),
            };
            commands.entity(body).insert((Speech(line), Chattering));
        }
    }
}

/// Where a line of small talk names another of its circle, by given name.
const THEM: &str = "{them}";

/// The given name of somebody called "Given Family, the Trade"; `None` for a
/// body called only by its kind.
fn given(name: &str) -> Option<&str> {
    let full = name.split(", the ").next()?;
    full.split_once(' ').map(|(given, _)| given)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn villager(app: &mut App, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                Dressed,
                Transform::from_translation(at.extend(0.0)),
                Velocity(Vec2::ZERO),
                NpcId(rareicon_world::sheet::NpcId::of("villager").0),
                Facing::Front,
            ))
            .id()
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(100),
            ))
            .init_resource::<Looked>()
            .add_systems(Update, (gather, face_in, speak).chain());
        app
    }

    fn run(app: &mut App, seconds: f32) {
        let steps = (seconds / 0.1) as usize;
        for _ in 0..steps {
            app.update();
        }
    }

    /// Three standing in a ring are one group, face its middle, and over a
    /// while every one of them has something to say -- never two at once.
    #[test]
    fn a_ring_of_people_talk_among_themselves() {
        let mut app = app();
        let middle = Vec2::new(500.0, 500.0);
        let ring: Vec<Entity> = [0.0f32, 2.1, 4.2]
            .into_iter()
            .map(|angle| villager(&mut app, middle + Vec2::from_angle(angle) * 15.0))
            .collect();
        let alone = villager(&mut app, middle + Vec2::new(400.0, 0.0));
        run(&mut app, 1.0);
        for body in &ring {
            let talk = app.world().get::<Conversing>(*body).expect("not talking");
            assert!(talk.middle.distance(middle) < 1.0);
            let at = app
                .world()
                .get::<Transform>(*body)
                .unwrap()
                .translation
                .truncate();
            let facing = *app.world().get::<Facing>(*body).unwrap();
            assert_eq!(facing, Facing::along(middle - at, facing));
        }
        assert!(
            app.world().get::<Conversing>(alone).is_none(),
            "talking to nobody"
        );

        let mut spoke = vec![false; ring.len()];
        for _ in 0..60 {
            run(&mut app, LINE_SECONDS);
            let speaking: Vec<bool> = ring
                .iter()
                .map(|body| app.world().get::<Speech>(*body).is_some())
                .collect();
            assert!(
                speaking.iter().filter(|on| **on).count() <= 1,
                "talking over each other"
            );
            for (seen, now) in spoke.iter_mut().zip(&speaking) {
                *seen |= *now;
            }
        }
        assert!(
            spoke.iter().all(|seen| *seen),
            "somebody never spoke: {spoke:?}"
        );
    }

    /// A circle calls each other by name, and one of nobodies never says a
    /// name it has not got.
    #[test]
    fn a_circle_calls_each_other_by_their_given_names() {
        let heard = |named: bool| {
            let mut app = app();
            let middle = Vec2::new(500.0, 500.0);
            let ring: Vec<Entity> = [0.0f32, 2.1, 4.2]
                .into_iter()
                .map(|angle| villager(&mut app, middle + Vec2::from_angle(angle) * 15.0))
                .collect();
            if named {
                for (body, name) in ring
                    .iter()
                    .zip(["Hal Thornbury", "Nell Ashby", "Wat Gorse"])
                {
                    app.world_mut()
                        .entity_mut(*body)
                        .insert(crate::scenery::harvest::Folk(name));
                }
            }
            let mut said = Vec::new();
            for _ in 0..200 {
                run(&mut app, LINE_SECONDS);
                for (at, body) in ring.iter().enumerate() {
                    if let Some(speech) = app.world().get::<Speech>(*body) {
                        said.push((at, speech.0.clone()));
                    }
                }
            }
            said
        };
        let named = heard(true);
        assert!(named.iter().all(|(_, line)| !line.contains(THEM)));
        let given = ["Hal", "Nell", "Wat"];
        assert!(
            named.iter().any(|(at, line)| given
                .iter()
                .enumerate()
                .any(|(n, g)| n != *at && line.contains(g))),
            "nobody was called by name"
        );
        assert!(
            named.iter().all(|(at, line)| !line.contains(given[*at])),
            "somebody called themselves"
        );
        assert!(heard(false).iter().all(|(_, line)| !line.contains(THEM)));
    }

    /// One who walks off stops talking and is no longer turned in.
    #[test]
    fn walking_off_ends_the_talk() {
        let mut app = app();
        let middle = Vec2::new(500.0, 500.0);
        let one = villager(&mut app, middle + Vec2::X * 15.0);
        let other = villager(&mut app, middle - Vec2::X * 15.0);
        run(&mut app, 1.0);
        assert!(app.world().get::<Conversing>(one).is_some());
        app.world_mut().get_mut::<Velocity>(other).unwrap().0 = Vec2::X * 30.0;
        app.world_mut()
            .get_mut::<Transform>(other)
            .unwrap()
            .translation
            .x += 300.0;
        run(&mut app, 1.0);
        assert!(app.world().get::<Conversing>(one).is_none());
        assert!(app.world().get::<Speech>(one).is_none());
    }
}
