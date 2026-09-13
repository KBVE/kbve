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
use bevy_behavior::{
    Aware, BehaviorContext, BehaviorNode, EntitySnapshot, Healthed, NodeStatus, Positioned,
    Selector, Sequence, TickCooldown, Ticked,
};
use bevy_pathfinder::astar::{astar, smooth};
use bevy_pathfinder::flow_field::FlowField;
use bevy_pathfinder::grid::BlockGrid;
use combat::{AbilityBar, CombatSystems, Combatant, Dead, UseAbility};

use super::character::{CharacterSystems, MoveIntent};
use super::combat::{Faction, Target};
use super::nav::{NavBlocker, block_out, build_grid, cell_to_world, world_to_cell};
use super::player::Player;

/// Half-width in cells of the navigation grid around the origin.
///
/// The posts sit 9 m out and the leash is 22 m, so 48 covers everywhere a
/// dummy can legally be with room for the player to stand beyond it. Doubling
/// it quadruples the startup cost for ground no dummy can reach.
const GRID_RADIUS: i32 = 48;

/// How close the player must come before a dummy reacts.
const AGGRO_RANGE: f32 = 14.0;

/// How far a dummy will stray from its post before giving up.
const LEASH_RANGE: f32 = 22.0;

/// Close enough to the post to count as home.
const HOME_TOLERANCE: f32 = 1.2;

/// How far from an intruder a dummy stops closing.
///
/// The auto-attack reaches 150cm and two capsules touching are 64cm apart, so
/// anywhere in between is a dummy that can hit the player without standing
/// inside them. Sitting nearer the far end leaves room for the player to move
/// without immediately being shoved.
const STANDOFF: f32 = 1.15;

/// How far past [`STANDOFF`] a dummy tolerates before closing again.
///
/// Without a band the dummy re-decides every frame at exactly the standoff
/// distance and shuffles on the spot: physics nudges it a millimetre out, it
/// steps in, the step carries it a millimetre past, it steps out. The band is
/// wide enough that ordinary jostling stays inside it.
const STANDOFF_BAND: f32 = 0.35;

/// How close two dummies get before they push apart.
///
/// A flow field answers one question -- which way to the player -- and answers
/// it identically for everyone standing in the same cell, so a crowd converges
/// on one point and grinds there. Separation is what turns that into a ring.
/// Slightly wider than two touching capsules so they spread before they collide
/// rather than after.
const SEPARATION_RANGE: f32 = 0.9;

/// How hard separation pulls compared with heading for the target.
///
/// Below one, so a dummy being crowded still makes progress toward the player
/// instead of being pushed in circles by its neighbours.
const SEPARATION_WEIGHT: f32 = 0.6;

/// Distance within which a dummy steers at the player directly.
///
/// The flow field's last step is the player's own cell, so following it to the
/// end walks into them. Close in there is nothing to route around anyway.
const DIRECT_STEER_RANGE: f32 = 3.0;

/// How close a dummy has to be before it swings.
///
/// The auto-attack reaches 150cm and [`STANDOFF`] stops a dummy at 1.15m, so
/// one that has arrived is already inside this. The margin covers the frames
/// either side of arriving, where waiting for the exact standoff would drop a
/// swing the dummy was in reach for.
const STRIKE_RANGE: f32 = 1.5;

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

/// How close an NPC gets to a waypoint before taking the next one.
///
/// Under a cell, so arrival is decided before the body is standing on the
/// centre: steering at a point already underfoot gives a direction that spins.
const WAYPOINT_REACH: f32 = 0.6;

/// Routes recomputed per frame, across every NPC.
///
/// A search is cheap and a stampede of them is not, and they arrive together by
/// construction -- a crowd told to go home is told at the same instant. Spread
/// over frames the delay is invisible; the NPC keeps walking its old route, or
/// walks straight for a frame, and neither reads as a pause.
const ROUTES_PER_FRAME: usize = 4;

/// Where an NPC is walking, when the destination is its own.
///
/// The flow field cannot answer this. It is one sweep of the grid toward one
/// goal, shared by everyone heading there, which is exactly right for a crowd
/// closing on the player and no use at all to a dummy walking back to its post
/// -- that has a destination nobody else shares, and a field per destination is
/// a grid sweep per NPC.
///
/// So a search per NPC for those, and the field for the shared chase. The
/// choice is about how many agents want the same goal, not about which
/// algorithm is better.
#[derive(Component, Default)]
pub struct Route {
    /// Cell the route was built toward, so it can be noticed going stale.
    goal: Option<(i32, i32)>,
    legs: Vec<Vec3>,
    next: usize,
}

impl Route {
    /// The waypoint to steer at, dropping any already reached.
    fn steer_from(&mut self, here: Vec3) -> Option<Vec3> {
        while let Some(leg) = self.legs.get(self.next) {
            if planar(*leg - here).length() > WAYPOINT_REACH {
                return Some(*leg);
            }
            self.next += 1;
        }
        None
    }

    fn clear(&mut self) {
        self.goal = None;
        self.legs.clear();
        self.next = 0;
    }
}

/// The current route to the player, recomputed when they change cell.
#[derive(Resource, Default)]
pub struct Pursuit {
    goal: Option<(i32, i32)>,
    field: Option<FlowField>,
}

/// What a dummy decided to do this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NpcAction {
    /// Walk to a world position, and stand on it.
    Approach(Vec3),
    /// Close with a hostile at that position, stopping at [`STANDOFF`].
    ///
    /// Separate from [`NpcAction::Approach`] because the destination is not the
    /// position given: a dummy told to engage wants to end up at arm's length
    /// from it, and one told to approach its post wants to end up on the post.
    Engage(Vec3),
    /// Stand still.
    Hold,
    /// Swing at the entity with this id.
    ///
    /// The id rather than the entity, because a behaviour tree sees the world
    /// through [`EntitySnapshot`] and an id is what a snapshot carries. The
    /// steering system turns it back into an `Entity`.
    ///
    /// Emitted alongside an [`NpcAction::Engage`] rather than instead of it: a
    /// dummy that stopped walking in order to swing would be shaken off by a
    /// player who simply kept moving.
    Strike(u64),
}

/// Everything a dummy can see, as the tree sees it.
pub struct DummyView {
    position: Vec3,
    home: Vec3,
    health: f32,
    max_health: f32,
    nearby: Vec<EntitySnapshot>,
    tick: u64,
}

impl Positioned for DummyView {
    fn position(&self) -> [f64; 3] {
        [
            self.position.x as f64,
            self.position.y as f64,
            self.position.z as f64,
        ]
    }
}

impl Healthed for DummyView {
    fn current_health(&self) -> f32 {
        self.health
    }

    fn max_health(&self) -> f32 {
        self.max_health
    }
}

impl Aware for DummyView {
    fn nearby_entities(&self) -> &[EntitySnapshot] {
        &self.nearby
    }
}

impl Ticked for DummyView {
    fn tick(&self) -> u64 {
        self.tick
    }
}

impl DummyView {
    /// The nearest hostile inside `range`, if there is one.
    fn intruder(&self, range: f32) -> Option<(u64, Vec3)> {
        self.nearby
            .iter()
            .filter(|entity| entity.is_hostile)
            .map(|entity| {
                (
                    entity.entity_id,
                    Vec3::new(
                        entity.position[0] as f32,
                        entity.position[1] as f32,
                        entity.position[2] as f32,
                    ),
                )
            })
            .filter(|(_, position)| position.distance(self.position) <= range)
            .min_by(|(_, a), (_, b)| {
                a.distance_squared(self.position)
                    .total_cmp(&b.distance_squared(self.position))
            })
    }

    fn distance_from_post(&self) -> f32 {
        self.position.distance(self.home)
    }
}

/// Chase the nearest intruder, so long as the post is still within reach.
struct GuardPost;

impl BehaviorNode<DummyView, NpcAction> for GuardPost {
    fn evaluate(
        &self,
        view: &DummyView,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcAction>) {
        if view.distance_from_post() >= LEASH_RANGE {
            return (NodeStatus::Failure, vec![]);
        }

        let Some((id, target)) = view.intruder(AGGRO_RANGE) else {
            return (NodeStatus::Failure, vec![]);
        };

        let mut actions = vec![NpcAction::Engage(target)];
        if target.distance(view.position) <= STRIKE_RANGE {
            actions.push(NpcAction::Strike(id));
        }

        (NodeStatus::Running, actions)
    }
}

/// Walk back to the post, and report success only once standing on it.
struct ReturnToPost;

impl BehaviorNode<DummyView, NpcAction> for ReturnToPost {
    fn evaluate(
        &self,
        view: &DummyView,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcAction>) {
        if view.distance_from_post() <= HOME_TOLERANCE {
            return (NodeStatus::Failure, vec![]);
        }

        (NodeStatus::Running, vec![NpcAction::Approach(view.home)])
    }
}

/// Stand still. The last child of the selector, so it runs when nothing else
/// wanted to.
struct Idle;

impl BehaviorNode<DummyView, NpcAction> for Idle {
    fn evaluate(
        &self,
        _view: &DummyView,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcAction>) {
        (NodeStatus::Success, vec![NpcAction::Hold])
    }
}

/// The shared tree. Priority order, highest first.
#[derive(Resource)]
pub struct DummyBrain {
    tree: Box<dyn BehaviorNode<DummyView, NpcAction>>,
    cooldown: TickCooldown,
    global: TickCooldown,
}

impl Default for DummyBrain {
    fn default() -> Self {
        Self {
            tree: Box::new(Selector {
                children: vec![
                    Box::new(Sequence {
                        children: vec![Box::new(GuardPost)],
                    }),
                    Box::new(ReturnToPost),
                    Box::new(Idle),
                ],
            }),
            cooldown: TickCooldown::new(0),
            global: TickCooldown::new(0),
        }
    }
}

impl DummyBrain {
    /// Runs the tree for one dummy.
    pub fn decide(&mut self, view: &DummyView) -> Vec<NpcAction> {
        let mut ctx = BehaviorContext {
            current_tick: view.tick,
            per_npc: &mut self.cooldown,
            global: &mut self.global,
        };
        self.tree.evaluate(view, &mut ctx).1
    }
}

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

/// Only the live player is an intruder.
type LivePlayer = (With<Player>, Without<Dead>);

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
    let crowd: Vec<(Entity, Vec3)> = dummies
        .iter()
        .map(|(entity, transform, ..)| (entity, transform.translation))
        .collect();

    let mut routed = 0;
    for (me, transform, post, combatant, bar, mut intent, mut route, target) in &mut dummies {
        let view = DummyView {
            position: transform.translation,
            home: post.0,
            health: combatant.health.current() as f32,
            max_health: combatant.health.max() as f32,
            nearby: seen.clone(),
            tick,
        };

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

        let separation = separation(me, transform.translation, &crowd);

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
        } else if let Some(step) = routed_step(&pursuit, here, target) {
            // The shared chase. One sweep of the grid already answers this for
            // everyone heading at the player, so no NPC pays for its own.
            route.clear();
            step
        } else {
            // A destination of this NPC's own -- its post, most of the time.
            // The field knows nothing about it, and before this the dummy
            // steered straight at it and walked through whatever stood between.
            follow_route(grid.as_deref(), &mut route, here, target, &mut routed).unwrap_or(target)
        };

        let toward = planar(step - here).normalize_or_zero();
        intent.wish = (toward + separation * SEPARATION_WEIGHT).normalize_or_zero();
        intent.run = view.intruder(AGGRO_RANGE).is_some();
        intent.jump = false;
    }
}

/// Flattens a vector onto the ground plane.
///
/// Everything steering here is planar: a dummy walks around a slope, never up
/// the face of it, and leaving Y in would have it lean into hills.
fn planar(v: Vec3) -> Vec3 {
    Vec3::new(v.x, 0.0, v.z)
}

/// A unit push away from every dummy standing too close, or zero.
///
/// Weighted by how deep the overlap is, so a dummy barely inside the range
/// drifts and one standing on top of another leaves sharply. Two dummies at
/// exactly the same point cannot agree on a direction from their positions
/// alone, so their entity ids break the tie -- otherwise a perfectly stacked
/// pair stays stacked.
fn separation(me: Entity, here: Vec3, crowd: &[(Entity, Vec3)]) -> Vec3 {
    let mut push = Vec3::ZERO;

    for (other, position) in crowd {
        if *other == me {
            continue;
        }

        let offset = planar(here - *position);
        let distance = offset.length();
        if distance >= SEPARATION_RANGE {
            continue;
        }

        push += if distance > 1e-4 {
            offset / distance * (1.0 - distance / SEPARATION_RANGE)
        } else if me.to_bits() > other.to_bits() {
            Vec3::X
        } else {
            -Vec3::X
        };
    }

    push.normalize_or_zero()
}

/// The next position along the route, or `None` when the field cannot help and
/// the caller should steer straight at the target.
///
/// The field only leads to the player, so a dummy walking home is steered
/// directly; a route computed for somewhere else would send it the wrong way.
/// The next waypoint on this NPC's own route, searching for one if needed.
///
/// Returns `None` when there is no grid yet, no route exists, or the budget for
/// this frame is spent -- and the caller then steers straight at the
/// destination, which is what it did for every NPC before there was a search at
/// all. A frame of that is not visible; it is the thirty seconds of grinding
/// against a pillar that was.
fn follow_route(
    grid: Option<&NavGrid>,
    route: &mut Route,
    here: Vec3,
    target: Vec3,
    routed: &mut usize,
) -> Option<Vec3> {
    let grid = grid?;
    let goal = world_to_cell(target);

    // Stale when the destination has moved cells, or when the legs have all
    // been walked and the NPC is still not there -- which means it was pushed
    // off its route rather than that it arrived.
    let stale = route.goal != Some(goal) || route.next >= route.legs.len();
    if stale {
        if *routed >= ROUTES_PER_FRAME {
            return route
                .legs
                .get(route.next.min(route.legs.len().saturating_sub(1)))
                .copied();
        }
        *routed += 1;
        route.clear();
        route.goal = Some(goal);

        let start = world_to_cell(here);
        if let Some(path) = astar(&grid.0, start, goal) {
            route.legs = smooth(&grid.0, &path)
                .into_iter()
                // The first cell is the one the NPC is standing in, and
                // steering at your own feet gives a direction that spins.
                .skip(1)
                .map(|(x, z)| cell_to_world(x, z))
                .collect();
        }
    }

    route.steer_from(here)
}

fn routed_step(pursuit: &Pursuit, from: Vec3, target: Vec3) -> Option<Vec3> {
    let field = pursuit.field.as_ref()?;
    let goal = pursuit.goal?;
    if world_to_cell(target) != goal {
        return None;
    }

    let (x, z) = world_to_cell(from);
    let (nx, nz) = field.direction(x, z)?;
    Some(cell_to_world(x + nx, z + nz))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(position: Vec3, home: Vec3, intruder: Option<Vec3>) -> DummyView {
        DummyView {
            position,
            home,
            health: 220.0,
            max_health: 220.0,
            nearby: intruder
                .map(|p| EntitySnapshot {
                    entity_id: 1,
                    entity_type: "player".to_string(),
                    position: [p.x as f64, p.y as f64, p.z as f64],
                    health: 1.0,
                    is_hostile: true,
                })
                .into_iter()
                .collect(),
            tick: 0,
        }
    }

    fn decide(view: &DummyView) -> Vec<NpcAction> {
        DummyBrain::default().decide(view)
    }

    #[test]
    fn a_dummy_alone_at_its_post_stands_still() {
        let home = Vec3::ZERO;
        assert_eq!(decide(&view(home, home, None)), vec![NpcAction::Hold]);
    }

    #[test]
    fn a_dummy_chases_someone_who_comes_close() {
        let home = Vec3::ZERO;
        let intruder = Vec3::new(5.0, 0.0, 0.0);
        assert_eq!(
            decide(&view(home, home, Some(intruder))),
            vec![NpcAction::Engage(intruder)]
        );
    }

    #[test]
    fn a_dummy_swings_once_the_intruder_is_in_reach() {
        let home = Vec3::ZERO;
        let intruder = Vec3::new(STRIKE_RANGE * 0.5, 0.0, 0.0);
        let actions = decide(&view(home, home, Some(intruder)));

        assert!(
            actions.contains(&NpcAction::Strike(1)),
            "a dummy stood in arm's reach and never swung: {actions:?}"
        );
        assert!(
            actions.contains(&NpcAction::Engage(intruder)),
            "a dummy that swung stopped chasing, so walking away would shake it: {actions:?}"
        );
    }

    #[test]
    fn a_dummy_closing_the_gap_does_not_swing_yet() {
        let home = Vec3::ZERO;
        let intruder = Vec3::new(STRIKE_RANGE + 1.0, 0.0, 0.0);
        let actions = decide(&view(home, home, Some(intruder)));

        assert_eq!(
            actions,
            vec![NpcAction::Engage(intruder)],
            "a dummy swung at someone it could not reach"
        );
    }

    /// The leash is checked before the intruder, so a dummy dragged past it
    /// goes home rather than fighting on -- the swing must not have given it a
    /// way around that.
    #[test]
    fn a_dummy_past_its_leash_does_not_swing() {
        let home = Vec3::ZERO;
        let position = Vec3::new(LEASH_RANGE + 1.0, 0.0, 0.0);
        let intruder = position + Vec3::new(STRIKE_RANGE * 0.5, 0.0, 0.0);
        let actions = decide(&view(position, home, Some(intruder)));

        assert_eq!(
            actions,
            vec![NpcAction::Approach(home)],
            "a dummy past its leash swung instead of going home"
        );
    }

    #[test]
    fn a_dummy_ignores_someone_out_of_range() {
        let home = Vec3::ZERO;
        let far = Vec3::new(AGGRO_RANGE + 5.0, 0.0, 0.0);
        assert_eq!(decide(&view(home, home, Some(far))), vec![NpcAction::Hold]);
    }

    #[test]
    fn the_leash_beats_the_chase() {
        let home = Vec3::ZERO;
        let position = Vec3::new(LEASH_RANGE + 1.0, 0.0, 0.0);
        let intruder = position + Vec3::new(2.0, 0.0, 0.0);

        assert_eq!(
            decide(&view(position, home, Some(intruder))),
            vec![NpcAction::Approach(home)],
            "a dummy past its leash chased instead of going home"
        );
    }

    #[test]
    fn a_dummy_off_its_post_walks_back() {
        let home = Vec3::ZERO;
        let position = Vec3::new(6.0, 0.0, 0.0);
        assert_eq!(
            decide(&view(position, home, None)),
            vec![NpcAction::Approach(home)]
        );
    }

    #[test]
    fn close_enough_to_the_post_counts_as_home() {
        let home = Vec3::ZERO;
        let position = Vec3::new(HOME_TOLERANCE * 0.5, 0.0, 0.0);
        assert_eq!(
            decide(&view(position, home, None)),
            vec![NpcAction::Hold],
            "a dummy already home kept shuffling toward its post"
        );
    }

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

    #[test]
    fn the_nearest_intruder_is_the_one_chased() {
        let home = Vec3::ZERO;
        let mut v = view(home, home, Some(Vec3::new(9.0, 0.0, 0.0)));
        v.nearby.push(EntitySnapshot {
            entity_id: 2,
            entity_type: "player".to_string(),
            position: [3.0, 0.0, 0.0],
            health: 1.0,
            is_hostile: true,
        });

        assert_eq!(
            decide(&v),
            vec![NpcAction::Engage(Vec3::new(3.0, 0.0, 0.0))],
            "the dummy walked past the nearer intruder"
        );
    }
}
