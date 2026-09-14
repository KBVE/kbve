//! Who hit whom, decided here.
//!
//! The client used to resolve its own swings against its own private dummies,
//! which worked exactly as long as there was one client. Two players in one
//! world each killed a body the other still saw standing.
//!
//! So the resolution moved here, and what the client sends is the *ask*: a slot
//! on the bar and a body to aim it at. Range, cooldown, cost and the roll are
//! all settled by the `combat` crate against `mmorpg_rules`' tables -- the same
//! crate and the same numbers the client runs, so a client that predicts a hit
//! predicts the one the server is about to confirm.
//!
//! What goes back out is [`Health`], which was already on the wire. A client is
//! told what a body has left, never how the number was reached.

use avian3d::prelude::*;
use bevy::prelude::*;
use combat::{AbilityBar, ActiveEffects, Combatant, Dead, Died, UseAbility};
use lightyear::input::native::prelude::ActionState;
use mmorpg_net::{Health, NpcId, PlayerId, PlayerInput, Strike, TargetId};
use mmorpg_rules::{PLAYER_HEALTH, RESOURCE, dummy_stats, player_stats, starting_abilities};

/// How long a body stays down before it is put back on its feet.
///
/// A corpse rather than a despawn, for the reason the `combat` crate gives for
/// its own `Dead` marker: something has to play it down, and a body that
/// vanishes on the frame it dies cannot be watched dying.
const REVIVE_SECS: f32 = 6.0;

/// Where a body belongs when it comes back, and how long until it does.
#[derive(Component, Clone, Copy)]
pub struct Respawns {
    /// Put back here, which is a post for a dummy and a spawn ring for a player.
    pub home: Vec3,
    /// Counts down only while the body is [`Dead`].
    pub in_secs: f32,
}

impl Respawns {
    /// A body that will come back at `home`.
    pub fn at(home: Vec3) -> Self {
        Self {
            home,
            in_secs: REVIVE_SECS,
        }
    }
}

/// Gives a body the components a fight needs.
///
/// Both kinds take the same bar: a dummy that swings back is using the
/// auto-attack a player uses, which is what makes its damage explicable.
pub fn arm(commands: &mut Commands, entity: Entity, health: i32, stats: combat::Stats) {
    commands.entity(entity).insert((
        Combatant::new(health, RESOURCE, stats),
        ActiveEffects::default(),
        AbilityBar::new(starting_abilities()),
    ));
}

/// Arms a player.
pub fn arm_player(commands: &mut Commands, entity: Entity, home: Vec3) {
    arm(commands, entity, PLAYER_HEALTH, player_stats());
    commands
        .entity(entity)
        .insert((Health::full(PLAYER_HEALTH as u16), Respawns::at(home)));
}

/// Arms a training dummy.
pub fn arm_dummy(commands: &mut Commands, entity: Entity, health: i32, home: Vec3) {
    arm(commands, entity, health, dummy_stats());
    commands.entity(entity).insert(Respawns::at(home));
}

/// Bodies paired with the id the wire names them by.
type ByWireId = Vec<(u64, Entity)>;

/// Every body the wire can name, by the name it uses.
///
/// Rebuilt each tick rather than kept: bodies join and are killed, and a stale
/// map is a swing landing on something that is no longer there. Three players
/// and three dummies make this a trivial cost; a world that grows past that
/// wants an index maintained by observers instead.
fn roster(
    players: &Query<(Entity, &PlayerId)>,
    npcs: &Query<(Entity, &NpcId)>,
) -> (ByWireId, ByWireId) {
    (
        players.iter().map(|(entity, id)| (id.0, entity)).collect(),
        npcs.iter().map(|(entity, id)| (id.0, entity)).collect(),
    )
}

/// Turns the strike on this tick's input into an ability request.
///
/// One request per tick the key is held, which the `combat` crate then refuses
/// for as long as the cooldown says so. That is deliberate: the alternative is
/// the server tracking key edges, and an edge that arrives in a dropped packet
/// is a swing the player pressed and never got.
pub fn swing_from_input(
    inputs: Query<(Entity, &ActionState<PlayerInput>), With<PlayerId>>,
    players: Query<(Entity, &PlayerId)>,
    npcs: Query<(Entity, &NpcId)>,
    mut requests: MessageWriter<UseAbility>,
) {
    let (by_player, by_npc) = roster(&players, &npcs);

    for (caster, action) in &inputs {
        let PlayerInput::Move(intent) = action.0 else {
            continue;
        };
        let Some(Strike { slot, target }) = intent.strike else {
            continue;
        };

        let target = target.and_then(|target| match target {
            TargetId::Npc(id) => by_npc.iter().find(|(known, _)| *known == id),
            TargetId::Player(id) => by_player.iter().find(|(known, _)| *known == id),
        });

        requests.write(UseAbility {
            caster,
            slot: slot as usize,
            target: target.map(|(_, entity)| *entity),
        });
    }
}

/// Copies what the fight decided onto what the wire carries.
///
/// Two types for one fact, which wants explaining: `Combatant` is the `combat`
/// crate's and carries the stats and the resource nothing outside this process
/// needs, and [`Health`] is the protocol's and carries the two numbers a viewer
/// draws. Replicating the first would put a stat block on the wire every time
/// someone was hit.
///
/// Copied rather than derived on arrival, so a client that joins mid-fight is
/// told the current figure rather than a full bar it has to be corrected out of.
pub fn publish_health(mut bodies: Query<(&Combatant, &mut Health), Changed<Combatant>>) {
    for (combatant, mut health) in &mut bodies {
        let current = combatant.health.current().max(0) as u16;
        let max = combatant.health.max().max(0) as u16;
        if health.current != current || health.max != max {
            health.current = current;
            health.max = max;
        }
    }
}

/// Puts a corpse back on its feet where it belongs.
///
/// The server's job now rather than each client's: a dummy that revived
/// locally came back on one screen and stayed down on another, and a player
/// whose body was restored by their own machine would be telling the server
/// where they had got up.
pub fn revive_the_dead(
    time: Res<Time>,
    mut commands: Commands,
    mut corpses: Query<
        (
            Entity,
            &mut Respawns,
            &mut Combatant,
            &mut Position,
            &mut LinearVelocity,
        ),
        With<Dead>,
    >,
) {
    for (entity, mut respawns, mut combatant, mut at, mut velocity) in &mut corpses {
        respawns.in_secs -= time.delta_secs();
        if respawns.in_secs > 0.0 {
            continue;
        }

        respawns.in_secs = REVIVE_SECS;
        // `revive` rather than `heal`: the crate refuses to heal the dead on
        // purpose, so that a stray area heal can never stand a corpse up.
        // Coming back is the deliberate act it asks for.
        let whole = combatant.health.max();
        combatant.health.revive(whole);
        at.0 = respawns.home;
        velocity.0 = Vec3::ZERO;
        // Whatever was on it died with it: a body that comes back still
        // poisoned is a body that can die again on the frame it stands up.
        commands
            .entity(entity)
            .remove::<Dead>()
            .insert(ActiveEffects::default());
    }
}

/// Says what died, once, where a log can be read.
pub fn note_deaths(mut deaths: MessageReader<Died>, named: Query<&mmorpg_net::PlayerName>) {
    for death in deaths.read() {
        match named.get(death.entity) {
            Ok(name) => info!("[mmorpg-server/combat] {} was killed", name.0),
            Err(_) => debug!("[mmorpg-server/combat] {:?} was killed", death.entity),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmorpg_net::{MoveIntent, Strike};
    use mmorpg_rules::{AUTO_ATTACK, DUMMY_HEALTH};

    /// A world with one player and one dummy, each named the way the wire names
    /// them, and the message queues the systems under test write into.
    fn world_with_a_fight() -> (World, Entity, Entity) {
        let mut world = World::new();
        world.init_resource::<Messages<UseAbility>>();

        let player = world
            .spawn((
                PlayerId(7),
                Combatant::new(PLAYER_HEALTH, RESOURCE, player_stats()),
                Health::full(PLAYER_HEALTH as u16),
            ))
            .id();
        let dummy = world
            .spawn((
                NpcId(2),
                Combatant::new(DUMMY_HEALTH, RESOURCE, dummy_stats()),
                Health::full(DUMMY_HEALTH as u16),
            ))
            .id();
        (world, player, dummy)
    }

    /// Puts one tick of input on the player and runs the swing system.
    fn swing(world: &mut World, player: Entity, target: Option<TargetId>) -> Vec<UseAbility> {
        world
            .entity_mut(player)
            .insert(ActionState(PlayerInput::Move(MoveIntent {
                strike: Some(Strike {
                    slot: AUTO_ATTACK as u8,
                    target,
                }),
                ..MoveIntent::default()
            })));

        let mut schedule = Schedule::default();
        schedule.add_systems(swing_from_input);
        schedule.run(world);

        let messages = world.resource::<Messages<UseAbility>>();
        messages.iter_current_update_messages().copied().collect()
    }

    #[test]
    fn a_swing_at_an_npc_id_finds_the_body_that_wears_it() {
        let (mut world, player, dummy) = world_with_a_fight();
        let asked = swing(&mut world, player, Some(TargetId::Npc(2)));

        assert_eq!(asked.len(), 1, "one press, one request");
        assert_eq!(asked[0].caster, player);
        assert_eq!(asked[0].target, Some(dummy));
        assert_eq!(asked[0].slot, AUTO_ATTACK);
    }

    #[test]
    fn a_swing_at_an_id_nothing_wears_is_a_swing_at_nothing() {
        let (mut world, player, _) = world_with_a_fight();
        // The dummy died and was cleaned up between the press and its arrival.
        let asked = swing(&mut world, player, Some(TargetId::Npc(404)));

        assert_eq!(asked.len(), 1, "the swing still happens");
        assert_eq!(
            asked[0].target, None,
            "aimed at nothing rather than at whatever entity 404 happens to be"
        );
    }

    #[test]
    fn what_the_fight_decided_reaches_the_wire() {
        let (mut world, _, dummy) = world_with_a_fight();
        world
            .get_mut::<Combatant>(dummy)
            .expect("combatant")
            .health
            .damage(30);

        let mut schedule = Schedule::default();
        schedule.add_systems(publish_health);
        schedule.run(&mut world);

        let health = world.get::<Health>(dummy).expect("health");
        assert_eq!(health.current, (DUMMY_HEALTH - 30) as u16);
        assert_eq!(health.max, DUMMY_HEALTH as u16);
    }

    #[test]
    fn a_corpse_comes_back_whole_and_at_home() {
        let mut world = World::new();
        let home = Vec3::new(9.0, 1.0, 0.0);
        let mut time = Time::<()>::default();
        time.advance_by(core::time::Duration::from_secs_f32(REVIVE_SECS + 0.1));
        world.insert_resource(time);

        let mut combatant = Combatant::new(DUMMY_HEALTH, RESOURCE, dummy_stats());
        combatant.health.damage(DUMMY_HEALTH * 2);
        let dummy = world
            .spawn((
                NpcId(0),
                combatant,
                Dead,
                Respawns::at(home),
                Position(Vec3::new(40.0, 0.0, 40.0)),
                LinearVelocity(Vec3::new(3.0, 0.0, 0.0)),
                ActiveEffects::default(),
            ))
            .id();

        let mut schedule = Schedule::default();
        schedule.add_systems(revive_the_dead);
        schedule.run(&mut world);

        let combatant = world.get::<Combatant>(dummy).expect("combatant");
        assert_eq!(combatant.health.current(), DUMMY_HEALTH, "came back hurt");
        assert!(world.get::<Dead>(dummy).is_none(), "came back dead");
        assert_eq!(world.get::<Position>(dummy).expect("position").0, home);
        assert_eq!(
            world.get::<LinearVelocity>(dummy).expect("velocity").0,
            Vec3::ZERO,
            "came back still running"
        );
    }

    /// The whole path, through the real plugin: a strike arrives on the input,
    /// the resolution runs, and the wire carries what it decided.
    ///
    /// `GlobalTransform` rather than `Position` because that is what the crate
    /// measures range with -- in the running server avian writes one from the
    /// other, and a test that skipped it would pass on a swing thrown from
    /// anywhere on the map.
    #[test]
    fn a_swing_in_reach_takes_the_dummy_off_full_health() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(combat::CombatPlugin);
        app.add_systems(Update, swing_from_input.before(combat::CombatSystems));
        app.add_systems(Update, publish_health.after(combat::CombatSystems));

        let player = app
            .world_mut()
            .spawn((
                PlayerId(7),
                Combatant::new(PLAYER_HEALTH, RESOURCE, player_stats()),
                ActiveEffects::default(),
                AbilityBar::new(starting_abilities()),
                Health::full(PLAYER_HEALTH as u16),
                GlobalTransform::from_xyz(0.0, 0.0, 0.0),
            ))
            .id();
        let dummy = app
            .world_mut()
            .spawn((
                NpcId(2),
                Combatant::new(DUMMY_HEALTH, RESOURCE, dummy_stats()),
                ActiveEffects::default(),
                AbilityBar::new(starting_abilities()),
                Health::full(DUMMY_HEALTH as u16),
                // Well inside the auto-attack's 150cm.
                GlobalTransform::from_xyz(1.0, 0.0, 0.0),
            ))
            .id();

        app.world_mut()
            .entity_mut(player)
            .insert(ActionState(PlayerInput::Move(MoveIntent {
                strike: Some(Strike {
                    slot: AUTO_ATTACK as u8,
                    target: Some(TargetId::Npc(2)),
                }),
                ..MoveIntent::default()
            })));

        app.update();

        let health = *app.world().get::<Health>(dummy).expect("health");
        assert!(
            health.current < DUMMY_HEALTH as u16,
            "a swing at arm's length left the dummy on {} of {}",
            health.current,
            health.max
        );
    }

    #[test]
    fn a_corpse_stays_down_until_its_time_is_up() {
        let mut world = World::new();
        let mut time = Time::<()>::default();
        time.advance_by(core::time::Duration::from_secs_f32(1.0));
        world.insert_resource(time);

        let mut combatant = Combatant::new(DUMMY_HEALTH, RESOURCE, dummy_stats());
        combatant.health.damage(DUMMY_HEALTH);
        let dummy = world
            .spawn((
                NpcId(0),
                combatant,
                Dead,
                Respawns::at(Vec3::ZERO),
                Position(Vec3::ZERO),
                LinearVelocity::default(),
                ActiveEffects::default(),
            ))
            .id();

        let mut schedule = Schedule::default();
        schedule.add_systems(revive_the_dead);
        schedule.run(&mut world);

        assert!(
            world.get::<Dead>(dummy).is_some(),
            "a second of a six second wait was enough to stand it up"
        );
    }
}
