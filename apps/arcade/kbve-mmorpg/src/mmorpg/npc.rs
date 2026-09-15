//! What the training dummies do when the player is in reach.
//!
//! `bevy_behavior` supplies the tree and `bevy_pathfinder` the route; neither
//! knows anything about this game, so the observation type, the action type and
//! the leaves live here.
//!
//! A dummy guards a post. It chases anything hostile that comes close, gives up
//! when the chase would take it too far from that post, and walks back. The
//! leash is what keeps them a fixture of the clearing rather than a train the
//! player can drag across the map, and it is why the tree needs a second
//! behaviour at all -- without the walk back, a dummy that chased once would
//! simply stop wherever it lost interest.
//!
//! The flow field is shared. Every dummy is heading for the same player, and a
//! field answers "which way from here" for the whole grid at once, so one
//! computation serves all of them.

use bevy::prelude::*;
use bevy_behavior::EntitySnapshot;
use bevy_pathfinder::flow_field::FlowField;
use bevy_pathfinder::grid::BlockGrid;
use combat::{AbilityBar, CombatSystems, Combatant, Dead, UseAbility};

use super::character::{CharacterSystems, MoveIntent};
use super::combat::{Faction, Target};
use super::nav::{NavBlocker, block_out, build_grid, world_to_cell};
use super::player::Player;
use super::title::Sheltered;
use mmorpg_ai::nav::field_step;

use mmorpg_ai::tuning::{
    AGGRO_RANGE, DIRECT_STEER_RANGE, GRID_RADIUS, SEPARATION_WEIGHT, STANDOFF, STANDOFF_BAND,
};
use mmorpg_ai::{DummyView, NpcAction, planar, separation};

/// Where a dummy stands when nothing is happening.
///
/// Requires [`Route`]: anything with a post has somewhere of its own to walk
/// back to, and an NPC missing the route component silently drops out of the
/// steering query rather than failing in a way anyone would notice.
#[derive(Component)]
#[require(Route)]
pub struct Post(pub Vec3);

/// The walkable grid, built once from the terrain.
#[derive(Resource)]
pub struct NavGrid(pub BlockGrid);

/// Where an NPC is walking, when the destination is its own.
///
/// The routing itself is `mmorpg_ai::nav::Route`, shared with the dedicated
/// server so a dummy takes the same way round a pillar on both. This is only
/// the component that carries one.
#[derive(Component, Default, Deref, DerefMut)]
pub struct Route(pub mmorpg_ai::nav::Route);

/// The current route to the player, recomputed when they change cell.
#[derive(Resource, Default)]
pub struct Pursuit {
    goal: Option<(i32, i32)>,
    field: Option<FlowField>,
}

/// The shared tree, as a resource.
///
/// A newtype because the tree lives in `mmorpg_ai` and knows nothing about the
/// ECS -- the dedicated server holds the same tree without one.
#[derive(Resource, Default, Deref, DerefMut)]
pub struct DummyBrain(mmorpg_ai::DummyBrain);

pub struct NpcPlugin;

impl Plugin for NpcPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pursuit>()
            .init_resource::<DummyBrain>()
            // PostStartup, not Startup: the grid has to be stamped with the
            // landmarks, and those are spawned by the world's own Startup
            // system whose commands have not been applied yet.
            .add_systems(PostStartup, build_nav_grid)
            .add_systems(
                Update,
                (route_to_player, steer_dummies)
                    .chain()
                    .after(CombatSystems)
                    .before(CharacterSystems),
            );
    }
}

fn build_nav_grid(mut commands: Commands, blockers: Query<(&Transform, &NavBlocker)>) {
    let span = (GRID_RADIUS * 2) as u32;
    let mut grid = build_grid(-GRID_RADIUS, -GRID_RADIUS, span, span);
    for (transform, blocker) in &blockers {
        block_out(
            &mut grid,
            transform.translation,
            transform.rotation,
            blocker.half_extents,
        );
    }
    commands.insert_resource(NavGrid(grid));
}

/// Recomputes the shared field when the player changes cell.
///
/// A flow field costs a sweep of the whole grid, and the answer only changes
/// when the goal cell does; recomputing per frame would be the same field paid
/// for sixty times a second.
fn route_to_player(
    grid: Option<Res<NavGrid>>,
    player: Query<&Transform, LivePlayer>,
    mut pursuit: ResMut<Pursuit>,
) {
    let Some(grid) = grid else {
        return;
    };

    let Ok(transform) = player.single() else {
        pursuit.goal = None;
        pursuit.field = None;
        return;
    };

    let goal = world_to_cell(transform.translation);
    if pursuit.goal == Some(goal) {
        return;
    }

    if !grid.0.in_bounds(goal.0, goal.1) || !grid.0.is_walkable(goal.0, goal.1) {
        pursuit.goal = None;
        pursuit.field = None;
        return;
    }

    pursuit.goal = Some(goal);
    pursuit.field = Some(FlowField::compute(&grid.0, &[goal]));
}

/// Everything steering one dummy needs to read and write.
type Dummy = (
    Entity,
    &'static Transform,
    &'static Post,
    &'static Combatant,
    Option<&'static AbilityBar>,
    &'static mut MoveIntent,
    &'static mut Route,
    Option<&'static mut Target>,
);

/// Only the live player is an intruder, and only once they are actually in the
/// game -- a player still behind the title screen is standing in the world but
/// is not playing yet, and killing them there is a death they never saw.
type LivePlayer = (With<Player>, Without<Dead>, Without<Sheltered>);

/// A dummy is anything with a faction that is neither the player nor a corpse.
type LiveDummy = (With<Faction>, Without<Player>, Without<Dead>);

fn steer_dummies(
    mut brain: ResMut<DummyBrain>,
    pursuit: Res<Pursuit>,
    grid: Option<Res<NavGrid>>,
    time: Res<Time>,
    player: Query<(Entity, &Transform), LivePlayer>,
    mut dummies: Query<Dummy, LiveDummy>,
    mut requests: MessageWriter<UseAbility>,
) {
    let tick = time.elapsed_secs_f64() as u64;
    let seen: Vec<EntitySnapshot> = player
        .iter()
        .map(|(entity, transform)| EntitySnapshot {
            entity_id: entity.to_bits(),
            entity_type: "player".to_string(),
            position: [
                transform.translation.x as f64,
                transform.translation.y as f64,
                transform.translation.z as f64,
            ],
            health: 1.0,
            is_hostile: true,
        })
        .collect();

    // Positions first, so separation can see the whole crowd before any of it
    // has been steered. Reading them inside the steering loop would mix this
    // frame's answers with last frame's.
    let crowd: Vec<(u64, Vec3)> = dummies
        .iter()
        .map(|(entity, transform, ..)| (entity.to_bits(), transform.translation))
        .collect();

    let mut routed = 0;
    for (me, transform, post, combatant, bar, mut intent, mut route, target) in &mut dummies {
        let view = DummyView::new(
            transform.translation,
            post.0,
            combatant.health.current() as f32,
            combatant.health.max() as f32,
            seen.clone(),
            tick,
        );

        let actions = brain.decide(&view);
        let goal = actions.iter().find_map(|action| match action {
            NpcAction::Approach(target) => Some((*target, 0.0)),
            NpcAction::Engage(target) => Some((*target, STANDOFF)),
            NpcAction::Hold | NpcAction::Strike(_) => None,
        });

        let victim = actions.iter().find_map(|action| match action {
            NpcAction::Strike(id) => Entity::try_from_bits(*id),
            _ => None,
        });

        // Selected whether or not the swing goes out, because the selection is
        // what the health bar over the dummy's head reads, and it should say
        // who the dummy is fighting rather than who it last hit.
        if let Some(mut target) = target {
            target.0 = victim;
        }

        // Asked for only when the bar would allow it. Firing regardless works
        // -- the ability system refuses what is on cooldown -- but every
        // refusal is queued and retried by `queue_denied`, so a dummy standing
        // in reach would rebuild that queue every frame for a swing it cannot
        // throw.
        //
        // The bar is optional because steering is not combat's: an NPC that
        // walks a route and never fights is a perfectly good NPC, and making
        // the query demand a bar would drop it from the steering entirely
        // rather than fail anywhere visible.
        if let Some(victim) = victim
            && let Some(bar) = bar
            && bar.global_cooldown.is_ready()
            && bar
                .slots
                .first()
                .is_some_and(|slot| slot.cooldown.is_ready())
        {
            requests.write(UseAbility {
                caster: me,
                slot: 0,
                target: Some(victim),
            });
        }

        let separation = separation(me.to_bits(), transform.translation, &crowd);

        let Some((target, standoff)) = goal else {
            route.clear();
            // Still pushed apart while holding: a crowd that arrives at its
            // posts overlapping has no reason to sort itself out otherwise.
            intent.wish = separation;
            intent.run = false;
            intent.jump = false;
            continue;
        };

        let here = transform.translation;
        let gap = planar(target - here).length();

        // Inside the standoff, close enough is close enough. The band is what
        // stops a dummy stepping in and out across the boundary every frame.
        if standoff > 0.0 && gap <= standoff + STANDOFF_BAND {
            intent.wish = separation;
            intent.run = false;
            intent.jump = false;
            continue;
        }

        // Close in there is nothing to route around, and the field's last step
        // is the player's own cell, so following it to the end is what walks a
        // dummy into them.
        let step = if gap <= DIRECT_STEER_RANGE {
            route.clear();
            target
        } else if let Some(step) = pursuit
            .field
            .as_ref()
            .zip(pursuit.goal)
            .and_then(|(field, goal)| field_step(field, goal, here, target))
        {
            // The shared chase. One sweep of the grid already answers this for
            // everyone heading at the player, so no NPC pays for its own.
            route.clear();
            step
        } else {
            // A destination of this NPC's own -- its post, most of the time.
            // The field knows nothing about it, and before this the dummy
            // steered straight at it and walked through whatever stood between.
            grid.as_deref()
                .and_then(|grid| route.follow(&grid.0, here, target, &mut routed))
                .unwrap_or(target)
        };

        let toward = planar(step - here).normalize_or_zero();
        intent.wish = (toward + separation * SEPARATION_WEIGHT).normalize_or_zero();
        intent.run = view.intruder(AGGRO_RANGE).is_some();
        intent.jump = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmorpg_ai::tuning::STRIKE_RANGE;

    #[test]
    fn a_corpse_is_not_steered() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).init_resource::<Pursuit>();
        app.init_resource::<DummyBrain>();
        app.add_message::<UseAbility>();
        app.add_systems(Update, steer_dummies);

        app.world_mut()
            .spawn((Player, Transform::from_xyz(0.0, 0.0, 4.0)));
        let corpse = app
            .world_mut()
            .spawn((
                Transform::from_xyz(0.0, 0.0, 0.0),
                Post(Vec3::ZERO),
                Faction::Hostile,
                Combatant::new(220, 100, combat::Stats::default()),
                MoveIntent {
                    wish: Vec3::X,
                    ..default()
                },
                Dead,
            ))
            .id();

        app.update();

        let intent = app
            .world()
            .entity(corpse)
            .get::<MoveIntent>()
            .expect("the corpse lost its move intent");
        assert_eq!(
            intent.wish,
            Vec3::X,
            "the corpse was steered; only the living are"
        );
    }

    /// Steers one armed dummy against a player at `player`, and reports what
    /// it asked to do.
    fn swings_at(dummy_at: Vec3, player: Vec3) -> (Vec<UseAbility>, Option<Entity>) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Pursuit>()
            .init_resource::<DummyBrain>()
            .add_message::<UseAbility>()
            .add_systems(Update, steer_dummies);

        app.world_mut()
            .spawn((Player, Transform::from_translation(player)));

        let dummy = app
            .world_mut()
            .spawn((
                Transform::from_translation(dummy_at),
                Post(dummy_at),
                Faction::Hostile,
                Combatant::new(220, 100, combat::Stats::default()),
                AbilityBar::new([combat::Ability::attack(12, 150)]),
                Target::default(),
                MoveIntent::default(),
            ))
            .id();

        app.update();

        let messages = app.world().resource::<Messages<UseAbility>>();
        let mut cursor = messages.get_cursor();
        let asked: Vec<UseAbility> = cursor.read(messages).copied().collect();
        let selected = app
            .world()
            .entity(dummy)
            .get::<Target>()
            .expect("the dummy lost its target component")
            .0;

        (asked, selected)
    }

    #[test]
    fn a_dummy_in_reach_asks_to_use_its_ability() {
        let (asked, selected) = swings_at(Vec3::ZERO, Vec3::new(STRIKE_RANGE * 0.5, 0.0, 0.0));

        assert_eq!(
            asked.len(),
            1,
            "a dummy in reach asked for {} abilities, not one",
            asked.len()
        );
        assert_eq!(
            asked[0].slot, 0,
            "the dummy swung something other than its auto-attack"
        );
        assert!(
            selected.is_some() && asked[0].target == selected,
            "the dummy swung at someone other than the one it selected"
        );
    }

    #[test]
    fn a_dummy_out_of_reach_asks_for_nothing() {
        let (asked, selected) = swings_at(Vec3::ZERO, Vec3::new(STRIKE_RANGE + 2.0, 0.0, 0.0));

        assert!(
            asked.is_empty(),
            "a dummy out of reach still asked to swing: {asked:?}"
        );
        assert_eq!(
            selected, None,
            "a dummy out of reach selected a target it could not hit"
        );
    }

    /// A world with one player at the origin and dummies at the given spots.
    ///
    /// Posts sit on each dummy's own position so `ReturnToPost` never fires;
    /// these tests are about closing with the player, not about going home.
    fn steered(spots: &[Vec3]) -> Vec<Vec3> {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Pursuit>()
            .init_resource::<DummyBrain>()
            .add_message::<UseAbility>()
            .add_systems(Update, steer_dummies);

        app.world_mut()
            .spawn((Player, Transform::from_translation(Vec3::ZERO)));

        let ids: Vec<Entity> = spots
            .iter()
            .map(|spot| {
                app.world_mut()
                    .spawn((
                        Transform::from_translation(*spot),
                        Post(*spot),
                        Faction::Hostile,
                        Combatant::new(220, 100, combat::Stats::default()),
                        MoveIntent::default(),
                    ))
                    .id()
            })
            .collect();

        app.update();

        ids.into_iter()
            .map(|id| {
                app.world()
                    .entity(id)
                    .get::<MoveIntent>()
                    .expect("a dummy lost its move intent")
                    .wish
            })
            .collect()
    }

    #[test]
    fn a_dummy_out_of_reach_closes_on_the_player() {
        let wish = steered(&[Vec3::new(5.0, 0.0, 0.0)])[0];
        assert!(
            wish.x < -0.9,
            "a dummy five metres out did not walk at the player: {wish:?}"
        );
    }

    #[test]
    fn a_dummy_at_arms_length_stops_closing() {
        let wish = steered(&[Vec3::new(STANDOFF, 0.0, 0.0)])[0];
        assert_eq!(
            wish,
            Vec3::ZERO,
            "a dummy already in reach kept walking into the player"
        );
    }

    #[test]
    fn a_dummy_inside_the_band_does_not_shuffle() {
        // The whole band holds, not just the exact standoff distance --
        // otherwise physics nudging a dummy a millimetre re-starts the walk.
        let wish = steered(&[Vec3::new(STANDOFF + STANDOFF_BAND * 0.5, 0.0, 0.0)])[0];
        assert_eq!(wish, Vec3::ZERO, "a dummy inside the band stepped again");
    }

    #[test]
    fn a_dummy_that_drifts_past_the_band_closes_again() {
        let wish = steered(&[Vec3::new(STANDOFF + STANDOFF_BAND + 0.4, 0.0, 0.0)])[0];
        assert!(
            wish.x < -0.5,
            "a dummy pushed out of the band never came back: {wish:?}"
        );
    }

    #[test]
    fn crowding_dummies_push_apart() {
        // Both in reach of the player, so neither has anywhere to be except
        // out of the other's way.
        let spot = Vec3::new(STANDOFF, 0.0, 0.0);
        let wishes = steered(&[spot, spot + Vec3::new(0.0, 0.0, 0.2)]);

        assert!(
            wishes[0].z < -0.5 && wishes[1].z > 0.5,
            "two dummies standing on each other did not separate: {wishes:?}"
        );
    }

    #[test]
    fn perfectly_stacked_dummies_still_separate() {
        // Identical positions give no direction to push along, so the tie is
        // broken by entity id; without that they stay welded together.
        let spot = Vec3::new(STANDOFF, 0.0, 0.0);
        let wishes = steered(&[spot, spot]);

        assert_ne!(wishes[0], Vec3::ZERO, "the first stacked dummy sat still");
        assert_eq!(
            wishes[0], -wishes[1],
            "stacked dummies pushed the same way: {wishes:?}"
        );
    }
}
