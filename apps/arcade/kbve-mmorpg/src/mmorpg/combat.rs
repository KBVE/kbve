//! Tab targeting, the ability bar, and the camera's opinion about who you are
//! fighting.
//!
//! The resolution itself is not here and never should be -- that is the
//! `combat` crate, which knows nothing about bevy, input or cameras. What lives
//! here is everything that is genuinely this game's: which key selects a
//! target, how a target is chosen, and what the view does about it.

use avian3d::prelude::LinearVelocity;
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use combat::{
    AbilityBar, AbilityDenied, AbilityLanded, AbilityStarted, ActiveEffects, Aim, Casting,
    CombatPlugin, CombatSystems, Combatant, Dead, Denial, Died, EffectKind, GLOBAL_COOLDOWN,
    Millis, Outcome, Readiness, Stats, Timer, UseAbility, usable,
};
pub use mmorpg_rules::player_stats;
use mmorpg_rules::{RESOURCE, dummy_stats, starting_abilities};

use super::camera::OrbitCamera;
use super::character::{Character, Heading, MoveIntent, spawn_character};
use super::npc::Post;
use super::npc::Route;
use super::player::Player;
use super::wardrobe::{self, Wardrobe};
use mmorpg_world::height_at;

pub struct GameCombatPlugin;

impl Plugin for GameCombatPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(CombatPlugin)
            .init_resource::<ServerResolves>()
            .init_resource::<PendingStrike>()
            .add_systems(Startup, spawn_training_dummies)
            .add_systems(
                Update,
                (
                    // Selection runs before the combat systems, so an ability
                    // pressed on the same frame as Tab uses the new target
                    // rather than the one it replaced.
                    (cycle_target, clear_dead_target).before(CombatSystems),
                    (read_ability_keys, flush_queue)
                        .chain()
                        .before(CombatSystems),
                    // Before the character systems rather than after: the model
                    // is turned and the bearing decided in the same frame the
                    // target changed, so a fresh selection does not spend a
                    // frame walking backwards away from the old one.
                    aim_at_target
                        .after(cycle_target)
                        .before(super::character::CharacterSystems),
                    (report_denials, queue_denied, report_landings, on_death).after(CombatSystems),
                    (begin_revival, finish_revival)
                        .chain()
                        .after(CombatSystems)
                        .after(on_death),
                ),
            )
            .add_systems(PostUpdate, face_target.before(super::camera::CameraSystems));
    }
}

/// How many practice targets to place.
const DUMMIES: usize = 3;

/// How long a corpse lies there before it gets back up.
///
/// Long enough to read as a defeat rather than a stumble, short enough that
/// the answer to dying is to try again rather than to reload the page. The
/// dummies are on the same clock as the player: a clearing that empties out on
/// the first pull stops being a place to practise.
const RESPAWN_SECONDS: f32 = 6.0;

/// How far Tab will look for something to fight, in metres.
const SELECT_RANGE: f32 = 30.0;

/// How much of the screen counts as "in front of you" for target selection.
///
/// A full circle would happily select the enemy behind you, which is never what
/// pressing Tab meant.
const SELECT_ARC_DEGREES: f32 = 140.0;

/// How fast the camera swings to put a new target in view, per second.
const LOCK_RATE: f32 = 6.0;

/// How long a refused press keeps trying, in seconds.
///
/// A press that arrives half a second early is the player being eager, not the
/// player being wrong, and throwing it away is what made three of every four
/// keypresses do nothing. Holding it briefly and retrying is what every MMO
/// does, and it is the difference between combat that feels responsive and
/// combat that feels like it is ignoring you.
///
/// Short on purpose: a queue long enough to fire an ability the player has
/// stopped wanting is worse than no queue.
const QUEUE_SECONDS: f32 = 0.6;

/// Which side a character is on.
///
/// Two factions is enough to make targeting mean something, and adding more is
/// a matter of adding variants rather than reworking the checks.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Faction {
    Friendly,
    Hostile,
}

/// The character this one has selected.
///
/// A component rather than a resource, so an NPC picking a target uses the same
/// machinery the player does.
#[derive(Component, Default, Debug)]
pub struct Target(pub Option<Entity>);

/// A press that was refused for a reason that will pass on its own.
///
/// Only one: a queue of several would fire a burst the moment the character
/// came into range, which reads as the game playing itself.
#[derive(Component, Debug)]
pub struct Queued {
    slot: usize,
    target: Option<Entity>,
    remaining: f32,
}

/// Whether the camera should keep the selected target in frame.
#[derive(Component, Default, Debug)]
pub struct CameraLock(pub bool);

/// Adds the combat components to a character that already exists.
///
/// Separate from `spawn_character` on purpose: not everything that walks around
/// fights, and the movement code should not have to know what a `Combatant` is.
pub fn make_combatant(
    commands: &mut Commands,
    entity: Entity,
    faction: Faction,
    health: i32,
    stats: Stats,
) {
    commands.entity(entity).insert((
        Combatant::new(health, RESOURCE, stats),
        ActiveEffects::default(),
        AbilityBar::new(starting_abilities()),
        Target::default(),
        faction,
    ));
}

/// A dummy this client spawned for itself.
///
/// Marked so that joining a server can retire them: the same three bodies
/// arrive replicated, and a world with both has every dummy standing in its own
/// copy.
#[derive(Component, Clone, Copy)]
pub struct LocalDummy;

pub fn spawn_training_dummies(mut commands: Commands) {
    if std::env::var("MMORPG_NPCS").as_deref() == Ok("0") {
        return;
    }
    for index in 0..DUMMIES {
        let angle = index as f32 / DUMMIES as f32 * core::f32::consts::TAU;
        let (x, z) = (angle.cos() * 9.0, angle.sin() * 9.0);
        let position = Vec3::new(x, height_at(x, z) + 4.0, z);

        let dummy = spawn_character(&mut commands, position);
        commands.entity(dummy).insert((
            LocalDummy,
            Post(position),
            Route::default(),
            Respawns(position),
            Wardrobe(wardrobe::nth(index)),
        ));
        make_combatant(
            &mut commands,
            dummy,
            Faction::Hostile,
            mmorpg_rules::DUMMY_HEALTH,
            dummy_stats(),
        );
    }
}

/// Who is doing the selecting, and what they have selected.
type Selector = (
    Entity,
    &'static Transform,
    &'static mut Target,
    &'static mut CameraLock,
);

/// Anything alive that could be selected.
type Candidate = (Entity, &'static Transform, &'static Faction);

/// Tab picks the nearest live hostile in front of the camera; Tab again moves
/// to the next one out; Escape drops the selection.
///
/// Sorted by distance rather than by entity id, so the order is the one the
/// player can see, and cycling is stable frame to frame.
fn cycle_target(
    keys: Res<ButtonInput<KeyCode>>,
    camera: Single<&Transform, With<OrbitCamera>>,
    mut selector: Query<Selector, With<Player>>,
    candidates: Query<Candidate, (With<Character>, Without<Dead>)>,
    mut auto: Local<Option<bool>>,
) {
    let auto = *auto.get_or_insert_with(|| std::env::var("MMORPG_TARGET").is_ok_and(|v| v != "0"));
    let cycle = keys.just_pressed(KeyCode::Tab)
        || (auto && selector.iter().any(|(_, _, target, _)| target.0.is_none()));
    let clear = keys.just_pressed(KeyCode::Escape);
    if !cycle && !clear {
        return;
    }

    for (me, transform, mut target, mut lock) in &mut selector {
        if clear {
            target.0 = None;
            lock.0 = false;
            continue;
        }

        let forward = camera.forward().as_vec3();
        let limit = (SELECT_ARC_DEGREES.to_radians() * 0.5).cos();

        let mut visible: Vec<(Entity, f32)> = candidates
            .iter()
            .filter(|(entity, _, faction)| *entity != me && **faction == Faction::Hostile)
            .filter_map(|(entity, other, _)| {
                let offset = other.translation - transform.translation;
                let distance = offset.length();
                if distance > SELECT_RANGE {
                    return None;
                }
                // Measured against the camera's facing, not the character's:
                // Tab should select what you are looking at, and the character
                // is often facing where they are running instead.
                let planar = Vec3::new(offset.x, 0.0, offset.z).normalize_or_zero();
                let facing = Vec3::new(forward.x, 0.0, forward.z).normalize_or_zero();
                (planar.dot(facing) >= limit).then_some((entity, distance))
            })
            .collect();

        visible.sort_by(|a, b| a.1.total_cmp(&b.1));

        let next = match target.0 {
            Some(current) => visible
                .iter()
                .position(|(entity, _)| *entity == current)
                .map(|index| visible[(index + 1) % visible.len()].0)
                .or_else(|| visible.first().map(|(entity, _)| *entity)),
            None => visible.first().map(|(entity, _)| *entity),
        };

        target.0 = next;
        lock.0 = next.is_some();
    }
}

/// Drops a selection once its subject dies, so the bar stops reporting
/// out-of-range at a corpse.
fn clear_dead_target(
    dead: Query<(), With<Dead>>,
    mut selectors: Query<(&mut Target, &mut CameraLock)>,
) {
    for (mut target, mut lock) in &mut selectors {
        if let Some(current) = target.0
            && dead.get(current).is_ok()
        {
            target.0 = None;
            lock.0 = false;
        }
    }
}

/// Points a character at whatever it has selected.
///
/// Deliberately keyed off the selection and not the camera lock. Breaking the
/// lock means "stop moving my camera for me", which is a different request from
/// "stop looking at the thing I am fighting" -- keeping the two apart is what
/// lets a player swing the view around a fight without the character pirouetting
/// to match.
fn aim_at_target(
    mut selectors: Query<(&Transform, &Target, &mut Heading)>,
    subjects: Query<&Transform, With<Character>>,
    mut strafe: Local<Option<bool>>,
) {
    let strafe =
        *strafe.get_or_insert_with(|| std::env::var("MMORPG_STRAFE").is_ok_and(|v| v != "0"));
    for (transform, target, mut heading) in &mut selectors {
        let wanted = target
            .0
            .and_then(|entity| subjects.get(entity).ok())
            .and_then(|subject| {
                let offset = subject.translation - transform.translation;
                Dir3::new(Vec3::new(offset.x, 0.0, offset.z)).ok()
            });
        heading.0 = wanted.or(strafe.then_some(Dir3::NEG_Z));
    }
}

/// Turns number keys into ability requests. The only place a keycode meets
/// combat.
/// Who resolves a swing the player asks for.
///
/// False while the game is single-player, and true from the moment the session
/// is replicating: the dedicated server owns the fight, and a client that also
/// resolved it would be drawing damage numbers nobody else's world agrees with.
/// The `net` module sets this; without that feature nothing ever does, and the
/// game resolves its own fights exactly as it did before a server existed.
#[derive(Resource, Default, Debug)]
pub struct ServerResolves(pub bool);

/// A press waiting to be put on the wire.
///
/// One slot, replaced rather than queued, for the reason `read_ability_keys`
/// replaces a `Queued`: the last thing pressed is what the player wants. It is
/// cleared by whoever sends it, so a press cannot be sent twice.
#[derive(Resource, Default, Debug)]
pub struct PendingStrike(pub Option<(usize, Option<Entity>)>);

/// The local body's own view of whether it may swing.
///
/// The same components the `combat` crate reads when it resolves one, because
/// the point is to reach the answer it would have reached: a press this refuses
/// is a press the server would refuse too, and one it allows is one the server
/// is about to allow.
#[derive(SystemParam)]
pub struct Swinger<'w, 's> {
    bars: Query<
        'w,
        's,
        (
            &'static mut AbilityBar,
            &'static Combatant,
            &'static ActiveEffects,
        ),
    >,
    casting: Query<'w, 's, (), With<Casting>>,
    dead: Query<'w, 's, (), With<Dead>>,
    at: Query<'w, 's, &'static Transform>,
}

/// Everything a press needs in order to go out, bundled.
///
/// One parameter rather than four, so the two systems that send a press take an
/// argument list a reader can hold in their head and a fifth thing needed later
/// reaches both at once.
#[derive(SystemParam)]
pub struct SwingRoute<'w, 's> {
    remote: Res<'w, ServerResolves>,
    pending: ResMut<'w, PendingStrike>,
    swinger: Swinger<'w, 's>,
    started: MessageWriter<'w, AbilityStarted>,
}

/// Starts a swing locally, and says whether it may be sent at all.
///
/// Only instants are begun here. A cast is left entirely to the server: its
/// animation is a channel that the resolution replaces, and a channel begun
/// here would have nothing to end it -- the server answers a cast with
/// replicated health, not with the landing message the release plays off. A
/// wind-up that never puts the arm down is worse than one that starts late.
fn predicted(
    swinger: &mut Swinger,
    started: &mut MessageWriter<AbilityStarted>,
    player: Entity,
    slot: usize,
    target: Option<Entity>,
) -> bool {
    if swinger.dead.get(player).is_ok() {
        return false;
    }

    let Ok((bar, combatant, effects)) = swinger.bars.get(player) else {
        return false;
    };
    let Some(slotted) = bar.slots.get(slot).copied() else {
        return false;
    };
    if !slotted.ability.cast_time.is_zero() {
        // Sent, but not begun here.
        return true;
    }

    let live_target = target.filter(|target| swinger.dead.get(*target).is_err());
    let aim = match live_target {
        None => Aim::NONE,
        Some(target) => match (swinger.at.get(player), swinger.at.get(target)) {
            (Ok(here), Ok(there)) => {
                let metres = here.translation.distance(there.translation);
                Aim::at((metres * 100.0).round().max(0.0) as u32)
            }
            // Selected but not placed, which the crate is careful to treat as a
            // target whose range is unknown rather than as no target at all.
            _ => Aim::unmeasured(),
        },
    };

    let state = Readiness {
        cooldown: slotted.cooldown,
        global_cooldown: bar.global_cooldown,
        resource: combatant.resource,
        health: combatant.health,
        stunned: effects.has(EffectKind::Stunned),
        casting: swinger.casting.get(player).is_ok(),
    };

    if usable(&slotted.ability, &state, aim).is_err() {
        return false;
    }

    // Started here as well as there. The two clocks are independent and drift
    // by the round trip, which is the trade every game of this shape makes: a
    // bar that only ticks on the server's answer is a bar that stutters.
    let Ok((mut bar, ..)) = swinger.bars.get_mut(player) else {
        return false;
    };
    if let Some(slotted) = bar.slots.get_mut(slot) {
        slotted.cooldown = Timer::new(slotted.ability.cooldown);
    }
    if slotted.ability.on_global_cooldown {
        bar.global_cooldown = Timer::new(GLOBAL_COOLDOWN);
    }

    started.write(AbilityStarted {
        caster: player,
        slot,
        target: live_target,
        cast_time: Millis::ZERO,
    });
    true
}

fn read_ability_keys(
    keys: Res<ButtonInput<KeyCode>>,
    players: Query<(Entity, &Target), With<Player>>,
    mut route: SwingRoute,
    mut requests: MessageWriter<UseAbility>,
    mut commands: Commands,
) {
    const BINDINGS: [KeyCode; 4] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
    ];

    for (player, target) in &players {
        for (slot, key) in BINDINGS.iter().enumerate() {
            if keys.just_pressed(*key) {
                // Replaces whatever was queued: the last thing pressed is what
                // the player wants, not the first.
                commands.entity(player).remove::<Queued>();
                if route.remote.0 {
                    // Handed to the wire, and begun here. What is predicted is
                    // the swing, never its result: the arm moves and the
                    // cooldown starts on the frame the key goes down, and what
                    // the blow was worth arrives as replicated health.
                    //
                    // The damage itself cannot be predicted and should not be
                    // faked. The server rolls from one seeded generator that
                    // every combatant in the world advances -- every dummy's
                    // swing moves it -- so a client cannot know the stream
                    // position its own roll would be drawn at. A number shown
                    // here would be a guess corrected a moment later, which is
                    // worse than a number that arrives late.
                    if predicted(
                        &mut route.swinger,
                        &mut route.started,
                        player,
                        slot,
                        target.0,
                    ) {
                        route.pending.0 = Some((slot, target.0));
                    } else {
                        // Refused locally, so nothing is sent. The same press
                        // an offline player would have had refused, refused at
                        // the same moment and for the same reason.
                        commands.entity(player).insert(Queued {
                            slot,
                            target: target.0,
                            remaining: QUEUE_SECONDS,
                        });
                    }
                } else {
                    requests.write(UseAbility {
                        caster: player,
                        slot,
                        target: target.0,
                    });
                }
            }
        }
    }
}

/// Re-issues a queued press while it is still wanted.
///
/// By whichever route the press would have taken when it was made. A queue that
/// always wrote `UseAbility` would resolve the retry locally while the server
/// owned the fight -- the client applying damage nobody else's world agrees
/// with, from a press the server never saw.
fn flush_queue(
    time: Res<Time>,
    mut route: SwingRoute,
    mut queued: Query<(Entity, &mut Queued)>,
    mut requests: MessageWriter<UseAbility>,
    mut commands: Commands,
) {
    for (entity, mut queue) in &mut queued {
        queue.remaining -= time.delta_secs();
        if queue.remaining <= 0.0 {
            commands.entity(entity).remove::<Queued>();
            continue;
        }

        let (slot, target) = (queue.slot, queue.target);
        if route.remote.0 {
            // Landed at last: the retry that finds the cooldown up stops being
            // a retry, so the queue is dropped rather than left to fire again.
            if predicted(&mut route.swinger, &mut route.started, entity, slot, target) {
                route.pending.0 = Some((slot, target));
                commands.entity(entity).remove::<Queued>();
            }
        } else {
            requests.write(UseAbility {
                caster: entity,
                slot,
                target,
            });
        }
    }
}

/// Holds onto a press that failed for a reason time will fix.
///
/// Deliberately not every refusal. Being out of mana or having nothing selected
/// will not resolve by waiting, so retrying those would just fire the moment
/// the player picked a target -- an ability they asked for seconds ago.
fn queue_denied(
    mut denials: MessageReader<AbilityDenied>,
    targets: Query<&Target>,
    mut commands: Commands,
) {
    for denial in denials.read() {
        let transient = matches!(
            denial.denial,
            Denial::OnCooldown | Denial::GlobalCooldown | Denial::OutOfRange
        );
        if !transient {
            continue;
        }
        let target = targets.get(denial.caster).ok().and_then(|target| target.0);
        commands.entity(denial.caster).insert(Queued {
            slot: denial.slot,
            target,
            remaining: QUEUE_SECONDS,
        });
    }
}

/// Swings the camera to bring a newly selected target into view.
///
/// Only the yaw, and only while locked. Taking the pitch as well would fight
/// the player for control of the camera every time they looked somewhere on
/// purpose, and this is meant to help them find the target, not to hold their
/// head.
///
/// The lock is soft in the literal sense: the moment the player drags the mouse,
/// it is gone. Two things writing the same yaw in the same frame is a fight the
/// player always loses -- the camera creeps back the instant they let go -- and
/// an assist that cannot be overridden stops being an assist. Tab puts it back.
fn face_target(
    time: Res<Time>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    targets: Query<&Transform, Without<OrbitCamera>>,
    mut selectors: Query<(&Transform, &Target, &mut CameraLock), With<Player>>,
    mut camera: Single<&mut OrbitCamera>,
) {
    let Ok((me, target, mut lock)) = selectors.single_mut() else {
        return;
    };
    if !lock.0 {
        return;
    }

    // The same test the camera itself uses to decide it is being steered, so the
    // two cannot disagree about whether the player took over.
    let steering = buttons.pressed(MouseButton::Right) || buttons.pressed(MouseButton::Left);
    if steering && motion.delta.x != 0.0 {
        lock.0 = false;
        return;
    }

    let Some(subject) = target.0.and_then(|entity| targets.get(entity).ok()) else {
        return;
    };

    let offset = subject.translation - me.translation;
    let planar = Vec3::new(offset.x, 0.0, offset.z);
    if planar.length_squared() < 0.01 {
        return;
    }

    // The camera sits behind the character looking forward, so the yaw that
    // frames a target is the one whose forward points at it.
    let wanted = (-planar.x).atan2(-planar.z);
    let step = 1.0 - (-LOCK_RATE * time.delta_secs()).exp();

    // Through the shorter arc: without wrapping, a target just past the seam
    // sends the camera the long way round.
    let delta = wrap_angle(wanted - camera.yaw);
    camera.yaw += delta * step;
}

/// Brings an angle into -PI..=PI.
fn wrap_angle(angle: f32) -> f32 {
    let turn = core::f32::consts::TAU;
    let wrapped = (angle + core::f32::consts::PI).rem_euclid(turn);
    wrapped - core::f32::consts::PI
}

/// Reports only the refusals the player can act on.
///
/// A queued press is refused on every frame until it fires, so logging all of
/// them buries everything else -- the earlier run showed 47 denials against 16
/// hits, and nearly all of them were the same press waiting its turn.
fn report_denials(mut denials: MessageReader<AbilityDenied>) {
    for denial in denials.read() {
        match denial.denial {
            Denial::OnCooldown | Denial::GlobalCooldown | Denial::OutOfRange => {
                debug!("slot {} waiting: {:?}", denial.slot + 1, denial.denial);
            }
            terminal => info!("slot {} unavailable: {:?}", denial.slot + 1, terminal),
        }
    }
}

fn report_landings(mut landings: MessageReader<AbilityLanded>, health: Query<&Combatant>) {
    for landing in landings.read() {
        let remaining = health
            .get(landing.target)
            .map(|combatant| combatant.health.current())
            .unwrap_or_default();

        match landing.outcome {
            Outcome::Hit { damage, crit, .. } => {
                info!(
                    "hit for {damage}{} -- {remaining} left",
                    if crit { " CRIT" } else { "" }
                );
            }
            Outcome::Miss => info!("missed"),
            Outcome::Healed { amount, .. } => info!("healed {amount}"),
            Outcome::Applied => info!("effect applied"),
        }
    }
}

/// Where something comes back, once it has been dead long enough.
///
/// Carried by the thing that revives rather than looked up per faction,
/// because the player and a dummy differ only in the position -- the player
/// returns to the spawn point and a dummy to its post.
#[derive(Component, Clone, Copy)]
pub struct Respawns(pub Vec3);

/// A corpse counting down to getting up. Seconds remaining.
///
/// Public because the interface reads it: a player who drops and reappears six
/// seconds later with nothing said has been teleported, not killed.
#[derive(Component)]
pub struct Reviving(pub f32);

/// Starts the count for anything that died and has somewhere to come back to.
fn begin_revival(
    mut deaths: MessageReader<Died>,
    respawns: Query<&Respawns>,
    mut commands: Commands,
) {
    for death in deaths.read() {
        if respawns.contains(death.entity) {
            commands
                .entity(death.entity)
                .insert(Reviving(RESPAWN_SECONDS));
        }
    }
}

/// Puts a corpse back on its feet where it belongs.
///
/// Effects are cleared along with the damage. A poison that outlived its victim
/// and carried on ticking would kill them again on the frame they stood up,
/// which reads as a respawn that did not work rather than as a poison.
fn finish_revival(
    time: Res<Time>,
    mut corpses: Query<(
        Entity,
        &Respawns,
        &mut Reviving,
        &mut Combatant,
        &mut ActiveEffects,
        &mut Transform,
    )>,
    mut commands: Commands,
) {
    for (entity, respawns, mut reviving, mut combatant, mut effects, mut transform) in &mut corpses
    {
        reviving.0 -= time.delta_secs();
        if reviving.0 > 0.0 {
            continue;
        }

        let full = combatant.health.max();
        combatant.health.revive(full);
        effects.0.clear();
        transform.translation = respawns.0;

        commands
            .entity(entity)
            .remove::<Dead>()
            .remove::<Reviving>();
    }
}

/// Stops a corpse from walking.
///
/// The entity stays: something has to be there to loot, resurrect, or play a
/// death animation on. It simply stops being driven.
fn on_death(
    mut deaths: MessageReader<Died>,
    mut bodies: Query<(&mut MoveIntent, &mut LinearVelocity)>,
) {
    for death in deaths.read() {
        info!("{:?} died", death.entity);
        if let Ok((mut intent, mut velocity)) = bodies.get_mut(death.entity) {
            *intent = MoveIntent::default();
            velocity.x = 0.0;
            velocity.z = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use combat::{EffectKind, Millis};
    use core::time::Duration;

    /// A world with a player who can swing and a dummy in reach of them.
    ///
    /// `remote` is the whole question these tests ask: the same press, with the
    /// fight owned here or owned by the server.
    fn ready_to_swing(remote: bool) -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(CombatPlugin);
        app.init_resource::<ButtonInput<KeyCode>>();
        app.init_resource::<PendingStrike>();
        app.insert_resource(ServerResolves(remote));
        app.add_systems(Update, read_ability_keys);

        let player = app
            .world_mut()
            .spawn((
                Player,
                Target::default(),
                Combatant::new(300, RESOURCE, player_stats()),
                ActiveEffects::default(),
                AbilityBar::new(starting_abilities()),
                Transform::from_xyz(0.0, 0.0, 0.0),
            ))
            .id();
        let dummy = app
            .world_mut()
            .spawn((
                Faction::Hostile,
                Combatant::new(220, RESOURCE, dummy_stats()),
                ActiveEffects::default(),
                AbilityBar::new(starting_abilities()),
                // Inside the auto-attack's 150cm.
                Transform::from_xyz(1.0, 0.0, 0.0),
            ))
            .id();
        app.world_mut()
            .entity_mut(player)
            .insert(Target(Some(dummy)));

        (app, player, dummy)
    }

    /// Presses the auto-attack for one frame.
    fn press_one(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit1);
        app.update();
    }

    #[test]
    fn a_swing_under_the_servers_rule_starts_here_and_lands_there() {
        let (mut app, player, dummy) = ready_to_swing(true);
        press_one(&mut app);

        // Begun on the key: the arm moves off this message, and the bar is on
        // cooldown before any packet has been answered.
        let started = app
            .world()
            .resource::<Messages<AbilityStarted>>()
            .iter_current_update_messages()
            .count();
        assert_eq!(started, 1, "the swing did not start locally");

        let bar = app.world().get::<AbilityBar>(player).expect("bar");
        assert!(
            !bar.global_cooldown.is_ready(),
            "the global cooldown did not start on the press"
        );

        // Sent, so the server can resolve it.
        assert_eq!(
            app.world().resource::<PendingStrike>().0,
            Some((0, Some(dummy))),
            "the swing never reached the wire"
        );

        // And resolved nowhere near here.
        let asked = app
            .world()
            .resource::<Messages<UseAbility>>()
            .iter_current_update_messages()
            .count();
        assert_eq!(
            asked, 0,
            "the client asked its own combat to resolve a swing"
        );
        let health = app.world().get::<Combatant>(dummy).expect("dummy").health;
        assert_eq!(
            health.current(),
            220,
            "the client took health off a body the server owns"
        );
    }

    #[test]
    fn a_swing_in_a_single_player_world_is_resolved_here() {
        let (mut app, player, dummy) = ready_to_swing(false);
        press_one(&mut app);

        let asked: Vec<UseAbility> = app
            .world()
            .resource::<Messages<UseAbility>>()
            .iter_current_update_messages()
            .copied()
            .collect();
        assert_eq!(asked.len(), 1, "the offline path stopped asking");
        assert_eq!(asked[0].caster, player);
        assert_eq!(asked[0].target, Some(dummy));
        assert_eq!(
            app.world().resource::<PendingStrike>().0,
            None,
            "a single-player swing was put on a wire that does not exist"
        );
    }

    #[test]
    fn a_second_press_inside_the_cooldown_is_not_sent() {
        let (mut app, _, _) = ready_to_swing(true);
        press_one(&mut app);
        app.world_mut().resource_mut::<PendingStrike>().0 = None;

        // Still held, still inside the global cooldown it just started.
        app.update();

        assert_eq!(
            app.world().resource::<PendingStrike>().0,
            None,
            "a press the local bar refuses was sent to the server anyway"
        );
    }

    /// A world holding one corpse that expects to come back at `home`.
    fn buried(home: Vec3, died_at: Vec3) -> (App, Entity) {
        // No `MinimalPlugins`: its `TimePlugin` rewrites `Time` from the real
        // clock at the start of every frame, which throws away whatever
        // `advance` just put there. Owning the resource is what lets six
        // seconds pass in a test that takes none.
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Died>()
            .add_systems(Update, (begin_revival, finish_revival).chain());

        let mut combatant = Combatant::new(200, 100, Stats::default());
        combatant.health.damage(200);

        let corpse = app
            .world_mut()
            .spawn((
                Transform::from_translation(died_at),
                combatant,
                ActiveEffects::default(),
                Respawns(home),
                Dead,
            ))
            .id();

        app.world_mut().write_message(Died {
            entity: corpse,
            killer: None,
        });

        (app, corpse)
    }

    fn advance(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(seconds));
        app.update();
    }

    #[test]
    fn a_corpse_stays_down_until_its_time_is_up() {
        let (mut app, corpse) = buried(Vec3::ZERO, Vec3::new(5.0, 0.0, 0.0));
        app.update();
        advance(&mut app, RESPAWN_SECONDS * 0.5);

        assert!(
            app.world().entity(corpse).contains::<Dead>(),
            "a corpse got up halfway through the count"
        );
    }

    #[test]
    fn a_corpse_comes_back_whole_and_at_home() {
        let home = Vec3::new(1.0, 2.0, 3.0);
        let (mut app, corpse) = buried(home, Vec3::new(20.0, 0.0, -7.0));
        app.update();
        advance(&mut app, RESPAWN_SECONDS + 0.1);

        let entity = app.world().entity(corpse);
        assert!(
            !entity.contains::<Dead>(),
            "the count ran out and the corpse stayed dead"
        );

        let combatant = entity
            .get::<Combatant>()
            .expect("the corpse lost its health");
        assert_eq!(
            combatant.health.current(),
            combatant.health.max(),
            "it came back wounded"
        );
        assert_eq!(
            entity
                .get::<Transform>()
                .expect("the corpse lost its transform")
                .translation,
            home,
            "it came back where it fell rather than where it belongs"
        );
    }

    /// A poison that outlived its victim would tick them straight back down.
    #[test]
    fn what_killed_it_does_not_follow_it_back() {
        let (mut app, corpse) = buried(Vec3::ZERO, Vec3::ZERO);
        app.world_mut()
            .entity_mut(corpse)
            .get_mut::<ActiveEffects>()
            .expect("the corpse lost its effects")
            .0
            .push(combat::Effect::new(EffectKind::Poison, 3, Millis(9000)));

        app.update();
        advance(&mut app, RESPAWN_SECONDS + 0.1);

        assert!(
            app.world()
                .entity(corpse)
                .get::<ActiveEffects>()
                .expect("the corpse lost its effects")
                .0
                .is_empty(),
            "the poison that killed it was still on it when it stood up"
        );
    }

    /// Nothing else has anywhere to come back to, and must not be revived by a
    /// system that assumed it did.
    #[test]
    fn something_with_no_respawn_stays_dead() {
        // No `MinimalPlugins`: its `TimePlugin` rewrites `Time` from the real
        // clock at the start of every frame, which throws away whatever
        // `advance` just put there. Owning the resource is what lets six
        // seconds pass in a test that takes none.
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Died>()
            .add_systems(Update, (begin_revival, finish_revival).chain());

        let mut combatant = Combatant::new(200, 100, Stats::default());
        combatant.health.damage(200);

        let corpse = app
            .world_mut()
            .spawn((
                Transform::default(),
                combatant,
                ActiveEffects::default(),
                Dead,
            ))
            .id();

        app.world_mut().write_message(Died {
            entity: corpse,
            killer: None,
        });

        app.update();
        advance(&mut app, RESPAWN_SECONDS + 1.0);

        assert!(
            app.world().entity(corpse).contains::<Dead>(),
            "something with no respawn point was revived anyway"
        );
    }
}
