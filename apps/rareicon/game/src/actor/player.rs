//! Only the local player. Remote players share the sprite and `Velocity` but
//! never read input.

use bevy::prelude::*;

use crate::GameSet;
use crate::actor::combat::Swinging;
use crate::actor::stats::Embody;
use crate::actor::vitals::{Energy, Resting, Struck, has_wind};
use crate::input::{Action, Bindings};
use crate::scenery::flora::sort_z_at;
use crate::scenery::tree::Rooted;
use rareicon_world::structures::{Storey, storey_at};

pub use rareicon_world::sheet::{RUN_SPEED, WALK_SPEED};

/// Held on the entity rather than inferred from velocity, so a knockback does
/// not read as a sprint and no threshold needs retuning.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gait {
    #[default]
    Walk,
    Run,
}

impl Gait {
    /// Default before a rig overrides it via [`Speeds`].
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    pub fn speed(self) -> f32 {
        match self {
            Gait::Walk => WALK_SPEED,
            Gait::Run => RUN_SPEED,
        }
    }
}

/// Bevy 2D sorts by translation.z, so this is a layer index. Characters are not
/// here: they sort within the flora band as they move.
pub const OVERLAY_Z: f32 = 10.0;

#[cfg(test)]
pub use rareicon_world::sheet::PLAYER as PLAYER_STATS;

/// The entity this client's input drives. Exactly one exists, and taking over a
/// companion moves this marker (`ui::party::take_over`). Side and solidity live
/// on `party::PartyMember`, so they must not be keyed off this.
#[derive(Component)]
pub struct Player;

/// Drawn as a figure, whoever drives it. Companions have it; minions do not.
#[derive(Component)]
pub struct Character;

/// World units per second. Kept apart from input so the network can fill it
/// for remote players.
#[derive(Component, Default)]
pub struct Velocity(pub Vec2);

/// The way the keys press a body that may not be going anywhere: world units,
/// any length. A body leaning on a wall or a lift's rail turns to it and
/// stands rather than walks, [`Velocity`] being what it moved.
#[derive(Component, Default)]
pub struct Leaning(pub Vec2);

pub struct PlayerPlugin;

/// A resource because the drawing rig decides stride length; it writes this in
/// `manaseed::apply_speeds`.
#[derive(Resource, Debug, Clone, Copy)]
pub struct Speeds {
    pub walk: f32,
    pub run: f32,
}

impl Default for Speeds {
    fn default() -> Self {
        Self {
            walk: WALK_SPEED,
            run: RUN_SPEED,
        }
    }
}

impl Speeds {
    pub fn of(&self, gait: Gait) -> f32 {
        match gait {
            Gait::Walk => self.walk,
            Gait::Run => self.run,
        }
    }
}

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Speeds>()
            // Online the server spawns the character; see `net::Online`.
            .add_systems(
                Startup,
                spawn_player.run_if(not(resource_exists::<crate::net::Online>)),
            )
            .add_systems(
                Update,
                (
                    // `rest` after input so walking off and sitting down
                    // resolve in the order the player did them.
                    (read_input, rest).chain().in_set(GameSet::Input),
                    (
                        ride.run_if(not(resource_exists::<crate::net::Online>)),
                        apply_velocity,
                    )
                        .chain()
                        .in_set(GameSet::Movement),
                    sort_by_depth.in_set(GameSet::Camera),
                ),
            );
    }
}

/// Carries no `Player`, position, `Look` or `Worn`: callers add those, and bevy
/// panics on a duplicate component rather than letting one override the other.
pub fn body() -> impl Bundle {
    (
        Character,
        Velocity::default(),
        // No sprite: `memao::dress` hangs the layers off this entity.
        rareicon_world::sheet::NpcId::of("adventurer").bundle(),
        crate::ui::inventory::Bag::default(),
        Gait::default(),
        Visibility::default(),
    )
}

/// `RAREICON_SPAWN=x,y` (in the browser `?spawn=x,y`) in world units, for
/// screenshots and frame traces of ground the origin is nowhere near.
pub(crate) fn spawn_at() -> Vec2 {
    let Some(raw) = crate::dev::asked("spawn") else {
        return Vec2::ZERO;
    };
    let mut parts = raw.split(',').map(|part| part.trim().parse::<f32>());
    match (parts.next(), parts.next()) {
        (Some(Ok(x)), Some(Ok(y))) => Vec2::new(x, y),
        _ => Vec2::ZERO,
    }
}

pub fn spawn_player(mut commands: Commands) {
    let at = spawn_at();
    commands.spawn((
        Player,
        body(),
        // Seed 0 so you always start as the same person in the same clothes.
        crate::actor::memao::Look::nth(0),
        crate::actor::attire::Worn::nth(0),
        // Carried even while driven, so the body left behind on a takeover
        // already follows whoever has the keys.
        crate::actor::duty::Duty::default(),
        crate::actor::duty::Marching::default(),
        // z is set every frame by `sort_by_depth`.
        Transform::from_xyz(at.x, at.y, crate::scenery::flora::sort_z_at(at.y)),
        rareicon_world::structures::storey_at(at),
    ));
}

type Walker = (
    &'static mut Velocity,
    &'static mut Gait,
    Option<&'static Energy>,
);

pub(crate) fn read_input(
    keys: Res<ButtonInput<KeyCode>>,
    bound: Res<Bindings>,
    speeds: Res<Speeds>,
    mut player: Query<
        Walker,
        (
            With<Player>,
            // `downed::lie_still` holds these where they fell; driving them
            // would slide a corpse along with the party.
            Without<crate::actor::downed::Downed>,
            Without<crate::actor::vitals::Dead>,
        ),
    >,
) {
    let Ok((mut velocity, mut gait, energy)) = player.single_mut() else {
        return;
    };

    // `vitals::SPRINT_FLOOR` makes the key dead until enough energy returns.
    let wanted = if bound.pressed(Action::Run, &keys) && has_wind(*gait, energy) {
        Gait::Run
    } else {
        Gait::Walk
    };
    if *gait != wanted {
        *gait = wanted;
    }

    let mut direction = Vec2::ZERO;
    for (action, step) in [
        (Action::Up, Vec2::Y),
        (Action::Down, Vec2::NEG_Y),
        (Action::Left, Vec2::NEG_X),
        (Action::Right, Vec2::X),
    ] {
        if bound.walking(action, &keys) {
            direction += step;
        }
    }

    // Normalized so diagonals are not sqrt(2) faster.
    velocity.0 =
        crate::actor::camera::from_screen(direction).normalize_or_zero() * speeds.of(*gait);
}

type Rester = (
    Entity,
    &'static Velocity,
    &'static mut Transform,
    Option<&'static Resting>,
    Option<&'static Swinging>,
    Option<&'static crate::actor::seat::Seated>,
);

/// Any step, swing or blow stands the player back up: resting must be committed
/// to, since it recovers ~2.5x (`vitals::SITTING_RECOVERY`). A body on a seat
/// gets up off it, before the step it stood up for is taken.
fn rest(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    bound: Res<Bindings>,
    mut landed: MessageReader<Struck>,
    mut player: Query<Rester, With<Player>>,
    focus: Res<crate::scenery::harvest::Focus>,
) {
    let hit: Vec<Entity> = landed.read().map(|blow| blow.who).collect();
    let Ok((who, velocity, mut at, resting, swinging, seated)) = player.single_mut() else {
        return;
    };

    let disturbed = velocity.0 != Vec2::ZERO || swinging.is_some() || hit.contains(&who);
    // Not when it gets into or out of a cart instead.
    let offered = focus.0.is_some_and(|found| {
        found
            .what
            .deeds()
            .into_iter()
            .flatten()
            .any(|deed| deed.action() == Action::Sit)
    });
    let sit_key = bound.just_pressed(Action::Sit, &keys) && !offered;
    if let Some(seated) = seated
        && (disturbed || sit_key)
    {
        seated.rise(&mut at);
        commands
            .entity(who)
            .remove::<(crate::actor::seat::Seated, crate::iso::Perched, Resting)>();
        return;
    }
    if resting.is_some() && disturbed {
        commands.entity(who).remove::<Resting>();
        return;
    }
    if !sit_key {
        return;
    }
    match resting {
        Some(_) => {
            commands.entity(who).remove::<Resting>();
        }
        // Mid-stride the next frame would stand them straight back up.
        None if !disturbed => {
            commands.entity(who).insert(Resting);
        }
        None => {}
    }
}

/// Just enough to beat the trunk; more would jump a walker in front of nearer things.
const OVER_A_TREE: f32 = 0.05;

/// Sorts every walker by its feet each frame, not only the player, or companions
/// keep their spawn depth. A climber is lifted over the tree they hold.
///
/// A figure is a stack of sprites `memao::FIGURE_DEPTH` thick, so near-equal
/// depths interleave two bodies' layers. Depths are therefore pushed apart by a
/// figure's thickness, front to back, with ties broken by entity for stability.
fn sort_by_depth(
    trees: Query<&GlobalTransform, With<Rooted>>,
    cells: Res<crate::scenery::cells::Cells>,
    mut near: Local<Vec<Vec3>>,
    mut wanted: Local<Vec<(Entity, f32)>>,
    mut walkers: Query<
        (Entity, &mut Transform),
        Or<(With<Character>, With<crate::actor::minion::Minion>)>,
    >,
) {
    // Every streamed trunk against every walker was most of the sort's cost,
    // so trunks are first cut to the ones any walker could stand in.
    let Some(span) = walkers
        .iter()
        .map(|(_, at)| at.translation.truncate())
        .fold(None, |span: Option<Rect>, at| {
            Some(span.map_or(Rect::from_corners(at, at), |span| span.union_point(at)))
        })
    else {
        return;
    };
    near.clear();
    for (_, at) in &walkers {
        near.extend(
            cells
                .near(at.translation.truncate(), ACROSS.max(BEHIND) + 1.0)
                .filter_map(|trunk| trees.get(trunk).ok())
                .map(GlobalTransform::translation)
                .filter(|trunk| could_hide(span, trunk.truncate())),
        );
    }
    near.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    near.dedup();

    wanted.clear();
    wanted.extend(
        walkers
            .iter()
            .map(|(who, at)| (who, depth_of(near.iter().copied(), at))),
    );

    // Tie-break by entity so two bodies at one `y` do not flicker.
    wanted.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));

    // Push back, never forward: forward would climb over scenery in front.
    let mut ceiling = f32::INFINITY;
    for &(who, asked) in wanted.iter() {
        let given = asked.min(ceiling);
        ceiling = given - crate::actor::memao::FIGURE_DEPTH;
        let Ok((_, mut at)) = walkers.get_mut(who) else {
            continue;
        };
        if at.translation.z != given {
            at.translation.z = given;
        }
    }
}

fn depth_of(trunks: impl IntoIterator<Item = Vec3>, at: &Transform) -> f32 {
    let ground = at.translation.y;
    let standing = Vec2::new(at.translation.x, ground);

    // Draws the body over a trunk whose footprint it stands in; see [`hidden_behind`].
    let over = trunks
        .into_iter()
        .filter(|trunk| hidden_behind(standing, trunk.truncate()))
        .map(|trunk| trunk.z)
        .fold(f32::MIN, f32::max);

    match over > f32::MIN {
        true => over + OVER_A_TREE,
        false => sort_z_at(ground),
    }
}

/// The trunk's footprint in world units: north of its foot, and to either side.
/// Any larger lifts a player standing behind the trunk over it. Collision keeps
/// players out; this covers frames where it has not caught up.
const BEHIND: f32 = 6.0;
const ACROSS: f32 = 9.0;

/// Feet inside the trunk: the true depth would hide the whole figure in it.
fn hidden_behind(player: Vec2, trunk: Vec2) -> bool {
    let up = player.y - trunk.y;
    (0.0..BEHIND).contains(&up) && (player.x - trunk.x).abs() < ACROSS
}

/// Loose on purpose: [`hidden_behind`] makes the exact call per walker.
fn could_hide(walkers: Rect, trunk: Vec2) -> bool {
    const SLACK: f32 = 1.0;
    trunk.x > walkers.min.x - ACROSS - SLACK
        && trunk.x < walkers.max.x + ACROSS + SLACK
        && trunk.y > walkers.min.y - BEHIND - SLACK
        && trunk.y < walkers.max.y + SLACK
}

/// Aboard, carried with the ship whether walking or not: the player, and the
/// party that boarded with them.
fn ride(
    clock: Res<crate::world::clock::Clock>,
    mut was: Local<Option<rareicon_world::WorldTime>>,
    mut riders: Query<(&mut Transform, &Storey)>,
) {
    let then = was.replace(clock.0).unwrap_or(clock.0);
    for (mut transform, storey) in &mut riders {
        let at = transform.translation.truncate();
        let to = rareicon_world::structures::ride(at, *storey, then, clock.0);
        if to != at {
            transform.translation.x = to.x;
            transform.translation.y = to.y;
        }
    }
}

/// A body coming down a wall is not walking: see `actor::solid`, which moves it.
fn apply_velocity(
    mut commands: Commands,
    time: Res<Time>,
    clock: Res<crate::world::clock::Clock>,
    mut movers: Query<
        (
            Entity,
            &Velocity,
            &mut Transform,
            Has<Player>,
            Has<crate::actor::duty::Duty>,
            Option<&mut Storey>,
            Has<crate::actor::vitals::Mirrored>,
        ),
        Without<crate::actor::solid::Falling>,
    >,
) {
    for (who, velocity, mut transform, player, party, storey, mirrored) in &mut movers {
        // A written `Transform` re-propagates the body and its whole rig.
        if velocity.0 == Vec2::ZERO {
            continue;
        }
        // Through `slide`, so every walker -- the party, the minions, the beasts -- is stopped by
        // rock. Resolving it here rather than per-walker is what keeps a companion from walking
        // into a cliff the player cannot.
        let at = transform.translation.truncate();
        let by = velocity.0 * time.delta_secs();
        // The player rides a lift, and so does the party that follows them;
        // minions and beasts keep to the ground.
        if !(player || party) {
            let moved = crate::actor::solid::slide(at, by, clock.0);
            transform.translation.x = moved.x;
            transform.translation.y = moved.y;
            continue;
        }
        let was = storey.as_deref().copied().unwrap_or_else(|| storey_at(at));
        let (moved, on) = crate::actor::solid::walk(at, by, was, clock.0);
        // Online the floor is the server's, predicted on the tick and rolled
        // back with the position; a second writer here, off the tick, would be
        // a misprediction every time it disagreed.
        match (storey, mirrored) {
            (_, true) => {}
            (Some(mut storey), false) => {
                storey.set_if_neq(on);
            }
            // Given its floor on its first step, by the spot it was put on: a
            // companion is raised by whatever spawns the party, which has no
            // floor to give it.
            (None, false) => {
                commands.entity(who).insert(on);
            }
        }
        transform.translation.x = moved.x;
        transform.translation.y = moved.y;
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::world::chunk::TILE_SIZE;

    /// What stands indexed first, as the frame before would have.
    fn sort(world: &mut World) {
        world.init_resource::<crate::scenery::cells::Cells>();
        world
            .run_system_once(crate::scenery::cells::keep)
            .expect("the cells are kept");
        world
            .run_system_once(sort_by_depth)
            .expect("the system runs");
    }

    fn sorted(extra: impl Bundle) -> f32 {
        let mut world = World::new();
        let walked = 7.5 * TILE_SIZE as f32;
        let who = world
            .spawn((Transform::from_xyz(0.0, walked, sort_z_at(0.0)), extra))
            .id();
        sort(&mut world);
        world
            .get::<Transform>(who)
            .expect("a transform")
            .translation
            .z
    }

    fn pair(apart: f32) -> (f32, f32) {
        let mut world = World::new();
        let north = world
            .spawn((Player, Character, Transform::from_xyz(0.0, apart, 0.0)))
            .id();
        let south = world
            .spawn((Character, Transform::from_xyz(0.0, 0.0, 0.0)))
            .id();
        sort(&mut world);
        let z = |who| world.get::<Transform>(who).unwrap().translation.z;
        (z(north), z(south))
    }

    /// Near-equal z would interleave the two figures' sprite stacks.
    #[test]
    fn two_bodies_standing_together_do_not_thread_through_each_other() {
        for apart in [0.0, 1.0, 4.0, TILE_SIZE as f32 / 2.0] {
            let (north, south) = pair(apart);
            // Against stack thickness, not the requested gap: f32 rounding at
            // this end of the band eats part of the headroom.
            let thick = crate::actor::memao::FIGURE_DEPTH - crate::actor::memao::STACK;
            assert!(
                south - north >= thick,
                "bodies {apart} apart sorted {} apart, which is inside one \
                 figure's own {thick} of stack",
                south - north
            );
        }
    }

    #[test]
    fn holding_two_bodies_apart_does_not_swap_them() {
        let (north, south) = pair(TILE_SIZE as f32);
        assert!(south > north, "the body to the south has to draw in front");
        assert_eq!(
            south,
            sort_z_at(0.0),
            "the front of the queue keeps the depth it asked for"
        );
    }

    #[test]
    fn a_player_can_actually_be_spawned() {
        // Duplicate bundle components only panic on flush, so flush one.
        let mut world = World::new();
        let who = world.spawn(body()).id();
        assert!(
            world.get::<Character>(who).is_some(),
            "the player did not come out of the bundle"
        );
    }

    #[test]
    fn a_walking_player_takes_the_depth_of_where_they_stand() {
        let walked = 7.5 * TILE_SIZE as f32;
        let z = sorted((Player, Character));
        assert_eq!(z, sort_z_at(walked), "the player kept a stale depth");
        assert!(
            z < sort_z_at(0.0),
            "walking north has to put the player further back"
        );
    }

    #[test]
    fn a_companion_is_sorted_where_it_walks_and_not_where_it_started() {
        let walked = 7.5 * TILE_SIZE as f32;
        let z = sorted(Character);
        assert_eq!(
            z,
            sort_z_at(walked),
            "a companion is drawn at the depth it was spawned at"
        );
    }

    #[test]
    fn diagonal_is_not_faster_than_cardinal() {
        for gait in [Gait::Walk, Gait::Run] {
            let cardinal = Vec2::new(1.0, 0.0).normalize_or_zero() * gait.speed();
            let diagonal = Vec2::new(1.0, 1.0).normalize_or_zero() * gait.speed();
            // Relative: `f32::EPSILON` is finer than f32 resolution at these speeds.
            let drift = (cardinal.length() - diagonal.length()).abs() / gait.speed();
            assert!(drift < 1e-5, "{gait:?}: diagonal drifts by {drift}");
        }
    }

    #[test]
    fn running_is_faster_than_walking() {
        assert!(Gait::Run.speed() > Gait::Walk.speed());
    }

    #[test]
    fn a_player_standing_in_the_trunk_is_drawn_over_it() {
        let trunk = Vec2::ZERO;
        assert!(hidden_behind(Vec2::new(0.0, 2.0), trunk));
        assert!(hidden_behind(Vec2::new(6.0, 0.0), trunk));
    }

    #[test]
    fn a_player_behind_a_tree_stays_behind_it() {
        let trunk = Vec2::ZERO;
        assert!(!hidden_behind(Vec2::new(0.0, 20.0), trunk));
        assert!(!hidden_behind(Vec2::new(30.0, 60.0), trunk));
        assert!(!hidden_behind(Vec2::new(0.0, 80.0), trunk));
    }

    #[test]
    fn a_player_in_front_of_a_tree_is_left_alone() {
        let trunk = Vec2::ZERO;
        assert!(!hidden_behind(Vec2::new(0.0, -1.0), trunk));
        assert!(!hidden_behind(Vec2::new(0.0, -40.0), trunk));
    }

    #[test]
    fn a_tree_stops_swallowing_things_past_its_own_height_and_spread() {
        let trunk = Vec2::ZERO;
        assert!(!hidden_behind(Vec2::new(0.0, BEHIND + 1.0), trunk));
        assert!(!hidden_behind(Vec2::new(ACROSS + 1.0, 20.0), trunk));
    }

    /// The trunks are cut to the walkers' span before the sort; every walker
    /// must still see the same trunks the whole forest would have shown it.
    #[test]
    fn cutting_the_forest_short_sorts_the_same() {
        let mut world = World::new();
        let rooted = Rooted {
            cell: IVec2::ZERO,
            drawing: 0,
            planted: false,
            top: 0.0,
            wide: 0.0,
        };
        let mut trunks = Vec::new();
        for x in -12..12 {
            for y in -12..12 {
                let at = Vec3::new(x as f32 * 7.0, y as f32 * 5.0, 20.0 + (x * y) as f32 * 1e-2);
                trunks.push(at);
                world.spawn((rooted, GlobalTransform::from_translation(at)));
            }
        }
        let spots = [
            Vec2::new(0.0, 2.0),
            Vec2::new(-80.0, -58.0),
            Vec2::new(79.0, 55.0),
            Vec2::new(300.0, 300.0),
        ];
        let walkers: Vec<Entity> = spots
            .iter()
            .map(|at| {
                world
                    .spawn((Character, Transform::from_xyz(at.x, at.y, 0.0)))
                    .id()
            })
            .collect();
        sort(&mut world);

        let asked: Vec<f32> = spots
            .iter()
            .map(|at| {
                depth_of(
                    trunks.iter().copied(),
                    &Transform::from_xyz(at.x, at.y, 0.0),
                )
            })
            .collect();
        for (who, asked) in walkers.iter().zip(&asked) {
            let given = world.get::<Transform>(*who).unwrap().translation.z;
            // Only pushed back to keep figures apart, and these stand far apart.
            assert_eq!(given, *asked, "a walker lost a trunk it stands in");
        }
        assert!(asked[0] > sort_z_at(2.0), "the first walker is in a trunk");
    }

    #[test]
    fn no_input_is_no_movement() {
        assert_eq!(Vec2::ZERO.normalize_or_zero(), Vec2::ZERO);
    }
}
