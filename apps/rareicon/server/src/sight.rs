//! Interest management: a client is replicated only the characters in the nine
//! cells around its own, so what is never sent cannot be read by a modified
//! client. Nine rather than one so the nearest unreplicated edge is a whole
//! cell away and nobody pops in at a boundary. A view moves the nine: see
//! `view`. A war's commander is sent no cells at all, but their own side's
//! bodies and the enemy's their side can see: see [`SideRooms`].

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lightyear::prelude::{
    ControlledBy, DisableReplicateHierarchy, PriorityMap, Replicate, RoomAllocator, RoomId, Rooms,
};
use mmorpg_net::dim2::{Driven, Position, Soldier};

use crate::view::{Beheld, Looking, heed};
use crate::war::{Commander, WarMatch};

/// World pixels across the widest square an online client draws. The same
/// number as `ONLINE_VIEW` in the game's `actor::camera`, which zooms in
/// rather than show more; the two crates share no code, so keep them equal.
pub const VIEW: f32 = 1280.0;

/// A sprite drawn past its position (a 64px frame), plus the camera's lag and
/// prediction's lead on the server's body.
const REACH: f32 = 64.0;

/// World pixels. Slack twice: the viewer may stand that far out of its own
/// cell, and a body that far inside the nine may still stand outside them.
/// Any less and characters walk out of the dark rather than in from off screen.
pub const CELL: f32 = VIEW / 2.0 + REACH + 2.0 * SLACK;

/// Hysteresis past a cell edge before a character changes cell; a room change
/// is a despawn/respawn on every client, so boundary jitter must not cause one.
const SLACK: f32 = 64.0;

/// `RoomId` is a `u16` and `RoomAllocator::allocate` panics when it runs out;
/// past this, every new cell shares [`Parish::far`] instead.
const ROOM_BUDGET: usize = 60_000;

/// Rooms are allocated on first visit: most of a generated world is never
/// visited.
#[derive(Resource, Default)]
pub struct Parish {
    of: HashMap<IVec2, RoomId>,
    far: Option<RoomId>,
}

impl Parish {
    pub fn room(&mut self, cell: IVec2, allocator: &mut RoomAllocator) -> RoomId {
        if let Some(room) = self.of.get(&cell) {
            return *room;
        }
        if self.of.len() >= ROOM_BUDGET {
            let far = *self.far.get_or_insert_with(|| {
                warn!(
                    "every room is spoken for after {} cells; the rest of the world shares one",
                    self.of.len()
                );
                allocator.allocate()
            });
            return far;
        }
        let room = allocator.allocate();
        self.of.insert(cell, room);
        room
    }

    #[cfg(test)]
    fn cells(&self) -> usize {
        self.of.len()
    }
}

/// A war's rooms by side: every body of a side in `ours`, and every body of
/// the enemy that side can see in `seen`. A commander is sent only these, so
/// what their side cannot see never reaches them, wherever they look.
#[derive(Resource, Debug, Clone, Copy)]
pub struct SideRooms {
    pub ours: [RoomId; 2],
    pub seen: [RoomId; 2],
}

impl SideRooms {
    pub fn allocate(allocator: &mut RoomAllocator) -> Self {
        SideRooms {
            ours: [allocator.allocate(), allocator.allocate()],
            seen: [allocator.allocate(), allocator.allocate()],
        }
    }

    /// What a commander of `side` is sent.
    fn sent_to(&self, side: u8) -> Option<Rooms> {
        let side = usize::from(side);
        let mut rooms = Rooms::single(*self.ours.get(side)?);
        rooms.add_room(*self.seen.get(side)?);
        Some(rooms)
    }
}

/// Which sides can see a war's body, a bit a side.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SeenBy(pub u8);

impl SeenBy {
    pub fn by(&self, side: u8) -> bool {
        self.0 & (1 << side) != 0
    }
}

/// The single source of a character's cell. A client's nine are built from
/// this rather than re-derived from position, since two readings with their own
/// slack could disagree and leave a player unable to see themselves.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing(pub IVec2);

pub struct SightPlugin;

impl Plugin for SightPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Parish>()
            .add_observer(flat)
            // `stand` before `watch`, or a client is a tick behind its own body.
            .add_systems(
                Update,
                (
                    heed.run_if(resource_exists::<WarMatch>),
                    stand,
                    watch,
                    prioritise,
                )
                    .chain(),
            );
    }
}

/// Every body is sent on its own: the server hangs nothing off one. Hosted,
/// the client's half shares this world and hangs its sprites, plates and
/// speech off the same entities, and lightyear would take each of those for
/// part of the body -- re-rooming dozens of them whenever a walker crosses a
/// cell, and inserting into one the client has just despawned.
fn flat(added: On<Add<Replicate>>, mut commands: Commands) {
    commands
        .entity(added.entity)
        .try_insert(DisableReplicateHierarchy);
}

pub fn cell_of(at: Vec2) -> IVec2 {
    (at / CELL).floor().as_ivec2()
}

/// Stays in `from` until [`SLACK`] clear of it.
pub fn drifted(from: IVec2, at: Vec2) -> IVec2 {
    let low = from.as_vec2() * CELL - SLACK;
    let high = (from + IVec2::ONE).as_vec2() * CELL + SLACK;
    match at.cmpge(low).all() && at.cmple(high).all() {
        true => from,
        false => cell_of(at),
    }
}

fn around(cell: IVec2) -> impl Iterator<Item = IVec2> {
    (-1..=1).flat_map(move |y| (-1..=1).map(move |x| cell + IVec2::new(x, y)))
}

/// What `stand` needs of a body to put it in its rooms.
type Placed = (
    Entity,
    &'static Position,
    Option<&'static Standing>,
    Option<&'static Beheld>,
    Option<Ref<'static, Soldier>>,
    Option<Ref<'static, SeenBy>>,
);

/// A body that has moved, has yet to be placed, has joined a side, or has
/// come into or out of a side's sight. Joining on its own, since a stand-in or
/// a seated general is raised in a cell already its own: left out of its
/// side's room until spotted, a fogged commander lost it, and one hidden and
/// despawned on the same tick is never despawned on their screen.
type Unplaced = Or<(
    Changed<Position>,
    Without<Standing>,
    Changed<Soldier>,
    Changed<SeenBy>,
)>;

pub(crate) fn stand(
    mut commands: Commands,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
    sides: Option<Res<SideRooms>>,
    bodies: Query<Placed, Unplaced>,
) {
    for (body, at, standing, beheld, soldier, seen) in bodies.iter() {
        let cell = match standing {
            Some(Standing(was)) => drifted(*was, at.0),
            None => cell_of(at.0),
        };
        let sighted = seen.as_ref().is_some_and(|seen| seen.is_changed())
            || soldier.as_ref().is_some_and(|soldier| soldier.is_changed());
        if standing == Some(&Standing(cell)) && !sighted {
            continue;
        }
        let mut rooms = Rooms::single(parish.room(cell, &mut allocator));
        if let Some(Beheld(own)) = beheld {
            rooms.add_room(*own);
        }
        if let (Some(soldier), Some(sides)) = (soldier.as_deref(), sides.as_deref())
            && let Some(ours) = sides.ours.get(usize::from(soldier.side))
        {
            rooms.add_room(*ours);
            let seen = seen.as_deref().copied().unwrap_or_default();
            for (side, room) in (0..).zip(sides.seen) {
                if side != soldier.side && seen.by(side) {
                    rooms.add_room(room);
                }
            }
        }
        // `Rooms` is immutable, so a change is an insert rather than an edit.
        commands.entity(body).insert((Standing(cell), rooms));
    }
}

/// The body a player is steering, when it moves or becomes theirs to steer.
type Steering = (With<Driven>, Or<(Changed<Standing>, Added<Driven>)>);

/// Driven off the character rather than the link, so a client that has not
/// said hello yet is given no rooms and told about nobody.
///
/// Off the driven body only. A link controls its whole party, and when any of
/// them could move its sight, a companion at work across the map took the
/// view with it -- and the body its player was steering dropped out of their
/// own nine, to be despawned and respawned under their keys.
pub(crate) fn watch(
    mut commands: Commands,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
    sides: Option<Res<SideRooms>>,
    bodies: Query<(&ControlledBy, &Standing), Steering>,
    views: Query<(Entity, Ref<Looking>)>,
    commanders: Query<(Entity, Ref<Commander>)>,
) {
    let fogged = |link: Entity| {
        let (_, commander) = commanders.get(link).ok()?;
        let mut rooms = sides.as_deref()?.sent_to(commander.side)?;
        if let Ok((_, looking)) = views.get(link) {
            rooms.add_room(looking.own);
        }
        Some(rooms)
    };
    for (owner, Standing(cell)) in bodies.iter() {
        if views.contains(owner.owner) {
            continue;
        }
        let rooms = match fogged(owner.owner) {
            Some(rooms) => rooms,
            // At war and not yet enlisted, as on a rejoin: given nothing
            // until its side is known, rather than the nine cells unfogged.
            None if sides.is_some() => continue,
            None => sent_round(*cell, None, &mut parish, &mut allocator),
        };
        commands.entity(owner.owner).insert(rooms);
    }
    for (link, looking) in views.iter().filter(|(_, looking)| looking.is_changed()) {
        let rooms = fogged(link).unwrap_or_else(|| {
            sent_round(looking.cell, Some(looking.own), &mut parish, &mut allocator)
        });
        commands.entity(link).insert(rooms);
    }
    let fresh = sides.as_ref().is_some_and(|sides| sides.is_added());
    for (link, commander) in &commanders {
        if (fresh || commander.is_added())
            && let Some(rooms) = fogged(link)
        {
            commands.entity(link).insert(rooms);
        }
    }
}

/// All a link is sent, whether `cell` came of a body or a view: a view only
/// says where to start, so a rule narrowing what a side may see goes here.
fn sent_round(
    cell: IVec2,
    own: Option<RoomId>,
    parish: &mut Parish,
    allocator: &mut RoomAllocator,
) -> Rooms {
    let mut rooms = Rooms::default();
    for near in around(cell) {
        rooms.add_room(parish.room(near, allocator));
    }
    if let Some(own) = own {
        rooms.add_room(own);
    }
    rooms
}

/// How often a body off a viewer's screen is sent to them, against once a
/// tick for one on it: every fourth tick. Its changes are not lost between,
/// only held, and its coming and going is always sent at once.
pub const OFF_SCREEN: f32 = 0.25;

/// How often a viewer standing at `viewer` is sent a body at `body`, as a
/// share of ticks: every tick for anything on their screen, a sprite's reach
/// round it included; [`OFF_SCREEN`] for the rest of the nine cells, which
/// are sent only so nobody pops in at an edge.
pub fn priority_of(viewer: Vec2, body: Vec2) -> f32 {
    match (body - viewer).abs().max_element() <= VIEW / 2.0 + REACH {
        true => 1.0,
        false => OFF_SCREEN,
    }
}

/// Ticks between working out again who is on whose screen.
const REPRIORITISED_EVERY: u32 = 2;

/// Each client sent what is off their screen less often than what is on it:
/// most of the nine cells round a viewer are off it. Only bodies below every
/// tick are written, so a client's map holds the off-screen few hundred.
fn prioritise(
    mut turn: Local<u32>,
    mut cells: Local<HashMap<IVec2, Vec<(Entity, Vec2)>>>,
    mut links: Query<&mut PriorityMap>,
    viewers: Query<(&ControlledBy, &Position), With<Driven>>,
    views: Query<&Looking>,
    bodies: Query<(Entity, &Position, &Standing), With<Replicate>>,
) {
    *turn = turn.wrapping_add(1);
    if !turn.is_multiple_of(REPRIORITISED_EVERY) {
        return;
    }
    cells.retain(|_, held| !held.is_empty());
    cells.values_mut().for_each(Vec::clear);
    for (body, at, Standing(cell)) in &bodies {
        cells.entry(*cell).or_default().push((body, at.0));
    }
    for (owner, viewer) in &viewers {
        let Ok(mut map) = links.get_mut(owner.owner) else {
            continue;
        };
        map.clear();
        let viewer = views
            .get(owner.owner)
            .map_or(viewer.0, |looking| looking.at);
        let reach = CELL * 1.5 + SLACK;
        let home = cell_of(viewer);
        for cell in (-2..=2).flat_map(|y| (-2..=2).map(move |x| home + IVec2::new(x, y))) {
            for &(body, at) in cells.get(&cell).into_iter().flatten() {
                if (at - viewer).abs().max_element() > reach {
                    continue;
                }
                let priority = priority_of(viewer, at);
                if priority < 1.0 {
                    map.insert(body, priority);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is on a viewer's screen is sent every tick; the rest of their
    /// nine cells less often, and never not at all.
    #[test]
    fn what_is_off_screen_is_sent_less_often() {
        let viewer = Vec2::new(1000.0, 1000.0);
        assert_eq!(
            priority_of(viewer, viewer + Vec2::new(VIEW / 2.0, 0.0)),
            1.0
        );
        assert_eq!(
            priority_of(viewer, viewer + Vec2::new(0.0, -VIEW / 2.0)),
            1.0
        );
        let off = priority_of(viewer, viewer + Vec2::new(VIEW / 2.0 + REACH + 1.0, 0.0));
        assert!(off < 1.0 && off > 0.0, "{off}");
    }

    /// A commander's screen is where they look, wherever their body stands.
    #[test]
    fn a_view_decides_what_is_on_screen() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, prioritise);
        let at = Vec2::new(1000.0, 1000.0);
        let there = at + Vec2::new(VIEW * 3.0, 0.0);
        let link = app
            .world_mut()
            .spawn((
                PriorityMap::default(),
                Looking {
                    at: there,
                    cell: cell_of(there),
                    own: RoomAllocator::default().allocate(),
                },
            ))
            .id();
        app.world_mut().spawn((
            Driven,
            Position(at),
            ControlledBy {
                owner: link,
                lifetime: Default::default(),
            },
        ));
        let on = app
            .world_mut()
            .spawn((
                Replicate::default(),
                Position(there),
                Standing(cell_of(there)),
            ))
            .id();
        let off_at = there + Vec2::new(VIEW, 0.0);
        let off = app
            .world_mut()
            .spawn((
                Replicate::default(),
                Position(off_at),
                Standing(cell_of(off_at)),
            ))
            .id();
        for _ in 0..REPRIORITISED_EVERY {
            app.update();
        }
        let map = app.world().get::<PriorityMap>(link).unwrap();
        assert_eq!(map.get(&off).copied(), Some(OFF_SCREEN));
        assert!(map.get(&on).is_none(), "what is looked at was held back");
    }

    /// A client's map holds the bodies off their screen, and nothing on it.
    #[test]
    fn a_client_is_sent_its_screen_every_tick_and_the_rest_less() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, prioritise);
        let link = app.world_mut().spawn(PriorityMap::default()).id();
        let at = Vec2::new(1000.0, 1000.0);
        app.world_mut().spawn((
            Driven,
            Position(at),
            ControlledBy {
                owner: link,
                lifetime: Default::default(),
            },
        ));
        let mut body = |at: Vec2| {
            app.world_mut()
                .spawn((Replicate::default(), Position(at), Standing(cell_of(at))))
                .id()
        };
        let near = body(at + Vec2::splat(100.0));
        let far = body(at + Vec2::new(VIEW, 0.0));
        let out = body(at + Vec2::new(CELL * 4.0, 0.0));
        for _ in 0..REPRIORITISED_EVERY {
            app.update();
        }
        let map = app.world().get::<PriorityMap>(link).unwrap();
        assert_eq!(map.get(&far).copied(), Some(OFF_SCREEN));
        assert!(map.get(&near).is_none(), "a body on screen was held back");
        assert!(map.get(&out).is_none(), "a body out of reach was written");
    }

    #[test]
    fn a_body_two_cells_off_within_reach_is_still_prioritised() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, prioritise);
        let link = app.world_mut().spawn(PriorityMap::default()).id();
        let at = Vec2::new(CELL - 1.0, 0.0);
        app.world_mut().spawn((
            Driven,
            Position(at),
            ControlledBy {
                owner: link,
                lifetime: Default::default(),
            },
        ));
        let edge = at + Vec2::new(CELL * 1.5, 0.0);
        assert_eq!(cell_of(edge) - cell_of(at), IVec2::new(2, 0));
        let body = app
            .world_mut()
            .spawn((
                Replicate::default(),
                Position(edge),
                Standing(cell_of(edge)),
            ))
            .id();
        for _ in 0..REPRIORITISED_EVERY {
            app.update();
        }
        let map = app.world().get::<PriorityMap>(link).unwrap();
        assert_eq!(map.get(&body).copied(), Some(OFF_SCREEN));
    }

    #[test]
    fn a_replicated_body_lends_nothing_to_what_hangs_off_it() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_observer(flat);
        let body = app.world_mut().spawn(Replicate::default()).id();
        app.world_mut().flush();
        assert!(app.world().get::<DisableReplicateHierarchy>(body).is_some());
    }

    #[test]
    fn the_sight_line_is_never_shorter_than_a_cell() {
        let cell = IVec2::new(3, -2);
        let seen: Vec<_> = around(cell).collect();
        let low = (cell - IVec2::ONE).as_vec2() * CELL;
        let high = (cell + IVec2::splat(2)).as_vec2() * CELL;
        for at in [
            cell.as_vec2() * CELL,
            (cell + IVec2::ONE).as_vec2() * CELL,
            (cell.as_vec2() + Vec2::splat(0.5)) * CELL,
        ] {
            let reach = (at - low).min(high - at);
            assert!(
                reach.x >= CELL && reach.y >= CELL,
                "standing at {at} only saw {reach}"
            );
        }
        assert_eq!(seen.len(), 9);
    }

    /// Everywhere a viewer can stand without leaving its cell, every point of
    /// its screen is somewhere only bodies of the nine can be.
    #[test]
    fn nothing_on_screen_is_unreplicated() {
        let cell = IVec2::new(-3, 5);
        let nine: Vec<_> = around(cell).collect();
        let low = cell.as_vec2() * CELL - SLACK;
        let high = (cell + IVec2::ONE).as_vec2() * CELL + SLACK;
        // Short of the edge by less than a screen pixel: on the edge itself
        // a body is in two cells at once.
        let half = Vec2::splat(VIEW / 2.0 + REACH - 1.0 / 16.0);
        const STEPS: i32 = 32;
        for i in 0..=STEPS {
            for j in 0..=STEPS {
                let t = Vec2::new(i as f32, j as f32) / STEPS as f32;
                let at = low + (high - low) * t;
                assert_eq!(drifted(cell, at), cell, "{at} left {cell}");
                for corner in [
                    -half,
                    Vec2::new(half.x, -half.y),
                    Vec2::new(-half.x, half.y),
                    half,
                ] {
                    let seen = at + corner;
                    // Every cell a body at `seen` could be standing in.
                    for dy in [-SLACK, 0.0, SLACK] {
                        for dx in [-SLACK, 0.0, SLACK] {
                            let could = cell_of(seen + Vec2::new(dx, dy));
                            assert!(
                                nine.contains(&could),
                                "from {at}, {seen} could be {could}, outside the nine around {cell}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// The viewer out by the slack on one side and a body in by the slack on
    /// the other: no smaller cell leaves room for half a view between them.
    #[test]
    fn a_cell_is_no_larger_than_the_view_needs() {
        let gap = |cell: f32| (cell - SLACK) - SLACK - (VIEW / 2.0 + REACH);
        assert_eq!(gap(CELL), 0.0);
        assert!(gap(CELL - 1.0) < 0.0);
    }

    #[test]
    fn a_player_can_always_see_themselves() {
        let cell = IVec2::new(-7, 4);
        assert!(around(cell).any(|near| near == cell));
    }

    #[test]
    fn the_edge_is_a_band_rather_than_a_line() {
        let cell = IVec2::ZERO;
        let just_over = Vec2::new(-1.0, 0.0);
        assert_eq!(drifted(cell, just_over), cell);
        assert_eq!(drifted(cell, Vec2::new(CELL + SLACK / 2.0, 0.0)), cell);

        let gone = Vec2::new(CELL + SLACK * 2.0, 0.0);
        assert_eq!(drifted(cell, gone), IVec2::new(1, 0));
    }

    #[test]
    fn the_slack_is_forgiveness_and_not_a_wider_view() {
        const { assert!(SLACK < CELL / 8.0) };
    }

    #[test]
    fn a_cell_keeps_the_room_it_was_given() {
        let mut parish = Parish::default();
        let mut allocator = RoomAllocator::default();
        let cell = IVec2::new(2, 2);
        let first = parish.room(cell, &mut allocator);
        assert_eq!(parish.room(cell, &mut allocator), first);
        assert_ne!(parish.room(IVec2::new(2, 3), &mut allocator), first);
        assert_eq!(parish.cells(), 2);
    }

    #[test]
    fn the_far_world_shares_a_room_rather_than_panicking() {
        let mut parish = Parish::default();
        let mut allocator = RoomAllocator::default();
        for cell in 0..ROOM_BUDGET as i32 {
            parish.room(IVec2::new(cell, 0), &mut allocator);
        }
        let far = parish.room(IVec2::new(-1, -1), &mut allocator);
        assert_eq!(parish.room(IVec2::new(-2, -2), &mut allocator), far);
        assert_eq!(parish.cells(), ROOM_BUDGET);
        assert_ne!(parish.room(IVec2::ZERO, &mut allocator), far);
    }

    #[test]
    fn the_budget_leaves_room_for_the_far_one() {
        assert!(ROOM_BUDGET < u16::MAX as usize);
    }

    fn sighted(app: &App, link: Entity) -> Vec<RoomId> {
        app.world()
            .get::<Rooms>(link)
            .map(|rooms| rooms.rooms().collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_body_that_joins_a_side_where_it_stands_is_put_in_its_room() {
        let mut app = App::new();
        app.init_resource::<Parish>()
            .init_resource::<RoomAllocator>()
            .add_systems(Update, stand);
        let sides = SideRooms::allocate(&mut app.world_mut().resource_mut::<RoomAllocator>());
        app.insert_resource(sides);
        let body = app.world_mut().spawn(Position(Vec2::ZERO)).id();
        app.update();
        assert!(!sighted(&app, body).contains(&sides.ours[0]));

        app.world_mut()
            .entity_mut(body)
            .insert(Soldier { side: 0, squad: 7 });
        app.update();
        assert!(
            sighted(&app, body).contains(&sides.ours[0]),
            "a general seated where they stood is not in their side's room"
        );
    }

    /// A companion at work far away is still the link's, and does not drag
    /// its sight out from under the body being steered.
    #[test]
    fn only_the_driven_body_decides_what_its_player_sees() {
        let mut app = App::new();
        app.init_resource::<Parish>()
            .init_resource::<RoomAllocator>()
            .add_systems(Update, (stand, watch).chain());
        let link = app.world_mut().spawn_empty().id();
        let owned = || ControlledBy {
            owner: link,
            lifetime: Default::default(),
        };
        app.world_mut()
            .spawn((owned(), Position(Vec2::ZERO), Driven));
        let far = app
            .world_mut()
            .spawn((owned(), Position(Vec2::splat(CELL * 20.0))))
            .id();
        app.update();
        let seen = sighted(&app, link);
        assert!(!seen.is_empty(), "the driven body gave its player no sight");

        app.world_mut().get_mut::<Position>(far).unwrap().0 = Vec2::splat(CELL * 40.0);
        app.update();
        app.update();
        assert_eq!(
            sighted(&app, link),
            seen,
            "a companion far away moved its owner's view"
        );
    }
}
