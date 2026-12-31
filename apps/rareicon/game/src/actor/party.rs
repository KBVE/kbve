//! Members are plain entities: the rule for joining lives with whatever does
//! the joining, so nothing here knows what a minion is.

use bevy::prelude::*;

use crate::GameSet;
use crate::actor::duty::{Duty, Marching};
use crate::actor::memao::Look;
use crate::actor::player::Player;
use crate::scenery::flora::sort_z_at;

/// A marker so solid-thing queries can filter `Without<PartyMember>` without
/// touching data. Only insert through [`Party::enlist`] so list and marker agree.
#[derive(Component, Clone, Copy)]
pub struct PartyMember;

/// Allegiance, separate from [`PartyMember`]: a summoned minion has no place in
/// the line but is still ours. Targeting must ask this, not `PartyMember`.
#[derive(Component, Clone, Copy)]
pub struct Ours;

/// Joining order is stable: it is the bar's slot order.
#[derive(Resource, Default)]
pub struct Party {
    members: Vec<Member>,
}

/// The name is carried so nothing drawing the party needs to know what a member is.
#[derive(Clone)]
pub struct Member {
    pub who: Entity,
    /// Owned rather than borrowed: alone these are literals, and online they
    /// are names the server minted at runtime -- see `net::party`.
    pub name: String,
}

impl Party {
    pub fn members(&self) -> &[Member] {
        &self.members
    }

    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    pub fn len(&self) -> usize {
        self.members.len()
    }

    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    pub fn has(&self, who: Entity) -> bool {
        self.members.iter().any(|member| member.who == who)
    }

    /// The only way in, so the list and the marker cannot disagree. Idempotent.
    pub fn enlist(&mut self, commands: &mut Commands, who: Entity, name: impl Into<String>) {
        if self.has(who) {
            return;
        }
        self.members.push(Member {
            who,
            name: name.into(),
        });
        commands.entity(who).insert((PartyMember, Ours));
    }
}

/// Drops despawned members. Reads the world rather than a message because
/// despawns come from many places and no single message means "gone".
fn muster(mut party: ResMut<Party>, bodies: Query<Entity, With<PartyMember>>) {
    if party
        .members
        .iter()
        .all(|member| bodies.contains(member.who))
    {
        return;
    }
    party.members.retain(|member| bodies.contains(member.who));
}

/// Deferred out of `spawn_player` so `actor::player` need not know a party exists.
fn enlist_the_player(
    mut commands: Commands,
    mut party: ResMut<Party>,
    player: Query<Entity, (With<Player>, Without<PartyMember>)>,
) {
    for who in &player {
        party.enlist(&mut commands, who, "You");
    }
}

/// Name, offset from the player, and `Look`/`Worn` seed: the seed alone makes a
/// companion distinct, and the same seed is always the same person.
const COMPANIONS: [(&str, Vec2, usize); 2] = [
    ("Wren", Vec2::new(-20.0, -14.0), 1),
    ("Ash", Vec2::new(20.0, -14.0), 4),
];

/// Startup, not a refill-when-empty system, so party members can be lost.
fn spawn_companions(mut commands: Commands, mut party: ResMut<Party>) {
    for (name, at, seed) in COMPANIONS {
        let who = commands.spawn(companion(seed, at)).id();
        party.enlist(&mut commands, who, name);
    }
}

/// Separate so a test can spawn it: bevy only panics on a duplicated bundle
/// component at flush time, far from the line that caused it.
fn companion(seed: usize, at: Vec2) -> impl Bundle {
    (
        crate::actor::player::body(),
        Look::nth(seed),
        crate::actor::attire::Worn::nth(seed),
        Duty::default(),
        Marching::default(),
        crate::actor::duty::Guards::default(),
        rareicon_world::stance::Stance::default(),
        Transform::from_xyz(at.x, at.y, sort_z_at(at.y)),
    )
}

/// `Ours` rather than `PartyMember`, so minions are targets too. An alias so the
/// filter cannot drift between the modules that use it.
pub type Standing<'w, 's> =
    Query<'w, 's, (Entity, &'static Transform), (With<Ours>, Without<crate::actor::vitals::Dead>)>;

/// Reads `Transform`, not `GlobalTransform`: correct only while every member is
/// spawned at the root. A parented member would quietly read its local offset.
pub fn nearest(from: Vec2, standing: &Standing) -> Option<(Entity, Vec2)> {
    let mut found: Option<(Entity, Vec2, f32)> = None;
    for (who, at) in standing.iter() {
        let there = at.translation.truncate();
        let away = from.distance(there);
        if found.is_some_and(|(_, _, nearest)| away >= nearest) {
            continue;
        }
        found = Some((who, there, away));
    }
    found.map(|(who, there, _)| (who, there))
}

pub struct PartyPlugin;

impl Plugin for PartyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Party>()
            // Startup too, and before the companions, so the player is the first
            // slot rather than spending a frame as the third.
            .add_systems(
                Startup,
                (
                    enlist_the_player,
                    // Online the server raises the party and replicates it, so
                    // everybody sees everybody's -- see `net::bodies`, which
                    // dresses them. Spawning here as well was two bodies only
                    // this client could ever see.
                    spawn_companions.run_if(not(resource_exists::<crate::net::Online>)),
                )
                    .chain()
                    .after(crate::actor::player::spawn_player),
            )
            .add_systems(
                Update,
                // Enlist before muster so a body that joined or left this frame
                // is counted correctly in the same frame.
                (enlist_the_player, muster)
                    .chain()
                    .in_set(GameSet::Simulate),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use bevy::ecs::system::RunSystemOnce;

    fn empty() -> App {
        let mut app = App::new();
        app.init_resource::<Party>();
        app
    }

    #[test]
    fn a_companion_can_actually_be_spawned() {
        // A duplicated bundle component only panics on flush, so flush one.
        let mut app = empty();
        for (_, at, seed) in COMPANIONS {
            app.world_mut().spawn(companion(seed, at));
        }
        assert_eq!(
            app.world_mut()
                .query_filtered::<(), With<Duty>>()
                .iter(app.world())
                .count(),
            COMPANIONS.len(),
            "the party did not come out of the bundle"
        );
    }

    fn enlist(app: &mut App, who: Entity) {
        app.world_mut()
            .run_system_once(move |mut commands: Commands, mut party: ResMut<Party>| {
                party.enlist(&mut commands, who, "Somebody");
            })
            .unwrap();
    }

    #[test]
    fn enlisting_marks_the_body_as_well_as_listing_it() {
        let mut app = empty();
        let who = app.world_mut().spawn_empty().id();
        enlist(&mut app, who);

        assert!(app.world().resource::<Party>().has(who));
        assert!(
            app.world().entity(who).contains::<PartyMember>(),
            "it is in the list but nothing in the world can tell"
        );
    }

    #[test]
    fn enlisting_twice_takes_one_slot() {
        let mut app = empty();
        let who = app.world_mut().spawn_empty().id();
        for _ in 0..3 {
            enlist(&mut app, who);
        }
        assert_eq!(app.world().resource::<Party>().len(), 1);
    }

    #[test]
    fn a_body_that_leaves_the_world_leaves_the_party() {
        let mut app = empty();
        app.add_systems(Update, muster);
        let who = app.world_mut().spawn(PartyMember).id();
        app.world_mut()
            .resource_mut::<Party>()
            .members
            .push(Member {
                who,
                name: "Somebody".to_string(),
            });

        app.update();
        assert_eq!(app.world().resource::<Party>().len(), 1);

        app.world_mut().entity_mut(who).despawn();
        app.update();
        assert!(
            app.world().resource::<Party>().is_empty(),
            "the party still holds a body that is not in the world"
        );
    }

    #[test]
    fn joining_order_is_kept() {
        let mut app = empty();
        app.add_systems(Update, muster);
        let joined: Vec<Entity> = (0..3)
            .map(|_| app.world_mut().spawn(PartyMember).id())
            .collect();
        for who in &joined {
            app.world_mut()
                .resource_mut::<Party>()
                .members
                .push(Member {
                    who: *who,
                    name: "Somebody".to_string(),
                });
        }
        app.update();

        app.world_mut().entity_mut(joined[1]).despawn();
        app.update();

        let left: Vec<Entity> = app
            .world()
            .resource::<Party>()
            .members()
            .iter()
            .map(|member| member.who)
            .collect();
        assert_eq!(
            left,
            [joined[0], joined[2]],
            "the survivors changed places when one of them left"
        );
    }
}
