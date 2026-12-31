//! The town watch: each watch post's sightings of the realm's enemies about
//! its town, looked for twice a second, and the town's guardians sent out to
//! them: the nearest free one to each, down within breath of it, breathing
//! on it until it is dead or gone from the watch's sight.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use mmorpg_net::dim2::{Beast, Gnashed, Position, Velocity};
use rareicon_world::watch::{
    Answering, BREATHES_EVERY, Sighted, Watch, guards, in_breath, posts, raise, sighted,
};

use crate::beasts::{Slain, sheet_of};
use crate::combat::Landed;

/// How often a watch looks out.
const LOOKS_EVERY: Duration = Duration::from_millis(500);

pub struct WatchPlugin;

impl Plugin for WatchPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, raise).add_systems(
            FixedUpdate,
            (
                keep_watch.run_if(on_timer(LOOKS_EVERY)),
                dispatch,
                aim,
                breathe,
            )
                .chain(),
        );
    }
}

pub(crate) fn keep_watch(
    mut watches: Query<(&Watch, &mut Sighted)>,
    beasts: Query<(Entity, &Position, &Beast), Without<Slain>>,
) {
    for (watch, mut seen) in &mut watches {
        let Some(post) = posts().get(usize::from(watch.0)) else {
            continue;
        };
        let now = sighted(
            post,
            beasts
                .iter()
                .map(|(body, at, beast)| (body, at.0, beast.npc)),
        );
        seen.set_if_neq(Sighted(now));
    }
}

/// A creature that could be sent out: alive and not out already.
type Free = (Entity, &'static Beast, &'static Position);

/// A guardian out to a threat, and what breathing on it needs of it.
type Breather = (
    Entity,
    &'static Position,
    &'static Velocity,
    &'static Beast,
    &'static mut Answering,
    Option<&'static mut Gnashed>,
);

/// Each sighting nobody is answering yet, to the nearest free guardian of
/// its town.
pub(crate) fn dispatch(
    mut commands: Commands,
    watches: Query<(&Watch, &Sighted)>,
    free: Query<Free, (Without<Answering>, Without<Slain>)>,
    answering: Query<&Answering>,
) {
    let sightings: Vec<(usize, Entity, Vec2)> = watches
        .iter()
        .filter_map(|(watch, seen)| Some((posts().get(usize::from(watch.0))?.town, seen)))
        .flat_map(|(town, seen)| seen.0.iter().map(move |(threat, at)| (town, *threat, *at)))
        .collect();
    if sightings.is_empty() {
        return;
    }
    let free: Vec<(Entity, Vec2, usize)> = free
        .iter()
        .filter_map(|(guardian, beast, at)| Some((guardian, at.0, guards(beast.born)?)))
        .collect();
    if free.is_empty() {
        return;
    }
    let answered: Vec<Entity> = answering.iter().map(|answer| answer.threat).collect();
    for (guardian, threat) in rareicon_world::watch::dispatch(&free, &sightings, &answered) {
        let Some(&(_, _, at)) = sightings.iter().find(|(_, t, _)| *t == threat) else {
            continue;
        };
        commands.entity(guardian).insert(Answering {
            threat,
            at,
            breathed: BREATHES_EVERY,
        });
    }
}

/// Keeps each guardian on where its threat is, and calls it back once the
/// threat is dead or no watch sees it any more.
pub(crate) fn aim(
    mut commands: Commands,
    mut guardians: Query<(Entity, &mut Answering)>,
    threats: Query<&Position, Without<Slain>>,
    watches: Query<&Sighted>,
) {
    for (guardian, mut answer) in &mut guardians {
        let seen = watches
            .iter()
            .any(|seen| seen.0.iter().any(|(threat, _)| *threat == answer.threat));
        match threats.get(answer.threat) {
            Ok(there) if seen => answer.at = there.0,
            _ => {
                commands.entity(guardian).remove::<Answering>();
            }
        }
    }
}

/// A guardian down within breath of its threat breathes on it, every
/// [`BREATHES_EVERY`]: the blow a client plays off its [`Gnashed`], and a
/// [`Landed`] like any other.
pub(crate) fn breathe(
    time: Res<Time<Fixed>>,
    mut guardians: Query<Breather>,
    mut landed: MessageWriter<Landed>,
) {
    for (guardian, at, velocity, beast, mut answer, gnashed) in &mut guardians {
        answer.breathed += time.delta_secs();
        let down = velocity.0.length() < 1.0;
        if !down || !in_breath(at.0, answer.at) || answer.breathed < BREATHES_EVERY {
            continue;
        }
        answer.breathed = 0.0;
        if let Some(mut gnashed) = gnashed {
            gnashed.swing((answer.at - at.0).normalize_or_zero());
        }
        landed.write(Landed {
            from: guardian,
            on: answer.threat,
            hurt: sheet_of(beast).hit() as u16,
            venom: None,
            bleed: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use mmorpg_net::dim2::NpcId;

    /// Rareford's watch sights a demonic slime by its walls and nothing of a
    /// dragon of its own or a slime a world away.
    #[test]
    fn the_watch_sights_the_realms_enemies_about_its_town() {
        let mut app = App::new();
        app.world_mut().run_system_once(raise).unwrap();
        let post = *posts().first().expect("a watch post");
        let beast = |row: &str| Beast {
            npc: NpcId::of(row),
            born: IVec2::ZERO,
            brood: 0,
        };
        let near = post.lookout + Vec2::new(160.0, 0.0);
        let world = app.world_mut();
        let slime = world.spawn((beast("demonic-slime"), Position(near))).id();
        world.spawn((beast("dragon"), Position(near)));
        world.spawn((beast("demonic-slime"), Position(Vec2::new(-1.0e6, 0.0))));
        world.run_system_once(keep_watch).unwrap();

        let mut watches = world.query::<(&Watch, &Sighted)>();
        let seen: Vec<Entity> = watches
            .iter(world)
            .filter(|(watch, _)| posts()[usize::from(watch.0)] == post)
            .flat_map(|(_, seen)| seen.0.iter().map(|(body, _)| *body))
            .collect();
        assert_eq!(seen, [slime]);
    }
}
