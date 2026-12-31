//! Bodies keep a body's width apart. Every walker here is walked toward its
//! own goal and nothing else, so two sent to one door, one deck or one seat
//! stood in each other, and a party drawn in round its leader by a wall
//! stood in a heap.
//!
//! One pass after everything has walked: each body the server walks is eased
//! out of whoever it is standing in, on its own floor, a little a tick. A
//! player is stood clear of rather than moved -- its place is its own client's
//! -- and so is a body asleep. A body mid-blow is eased like any other: one
//! left standing through every swing stood in whoever it swung beside, or in
//! the slime it swung at, for the whole fight. A slime is as wide as it is
//! drawn.

use bevy::ecs::entity::EntityHashMap;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use mmorpg_net::dim2::{Beast, Driven, Position, Storey, Velocity};
use rareicon_world::fauna::{SLIME_GIRTH, generation_of, slime_size};
use rareicon_world::marks::Splits;
use rareicon_world::route::{Unknown, blocked};

use crate::crew::Crewing;
use crate::dormant::Dormant;

/// World units apart two bodies keep: a little over two feet's width.
pub const APART: f32 = 9.0;

/// The most a body is eased in one tick, in world units: enough to come
/// apart in a few ticks, not so much that it reads as a shove.
const EASED: f32 = 0.6;

pub struct CrowdPlugin;

impl Plugin for CrowdPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Wide>()
            .init_resource::<Narrow>()
            .add_systems(FixedPostUpdate, jostle);
    }
}

/// A body, where, on which floor, how wide, and whether it is only stood
/// clear of: a player, or keeping a ship.
type Body = (
    Entity,
    &'static mut Position,
    Option<&'static Storey>,
    (Option<&'static Beast>, Has<Splits>),
    (Has<Driven>, Has<Crewing>),
);

/// Awake and alive: a sleeper is only where nobody is to be in its way, and
/// a body lying slain is in nobody's way.
type Standing = (
    With<Velocity>,
    Without<Dormant>,
    Without<crate::beasts::Slain>,
);

/// Half a body's width: a slime's off its art, as big as its generation, and
/// anybody else's half of [`APART`].
pub(crate) fn girth((beast, splits): (Option<&Beast>, bool)) -> f32 {
    match beast {
        Some(slime) if splits => SLIME_GIRTH * slime_size(generation_of(slime.brood)),
        _ => APART / 2.0,
    }
}

/// Square cells bodies wider than a body are kept by, each in the nine round
/// its own, so anybody finds every one it could be standing in with one look:
/// past the furthest two of them can be apart and still touch.
const WIDE_CELL: f32 = SLIME_GIRTH * 3.0;

/// Bodies by the cell and floor they stand on, kept from tick to tick so a
/// cell's list is reused rather than made again for every body every tick.
type Grid = HashMap<(IVec2, Storey), Vec<(Entity, Vec2, f32)>>;

/// The few wider than a body -- a slime -- by [`WIDE_CELL`], so the common
/// cell can stay a body's width; as they stood after the last tick's
/// jostling, for anybody choosing where to stand.
#[derive(Resource, Default)]
pub(crate) struct Wide(Grid);

impl Wide {
    /// Whether a body as wide as a body standing at `at` would stand in any
    /// of them but `but`.
    pub(crate) fn stands_in(&self, at: Vec2, on: Storey, but: Entity) -> bool {
        let cell = (at / WIDE_CELL).floor().as_ivec2();
        self.0.get(&(cell, on)).is_some_and(|near| {
            near.iter().any(|(body, there, girth)| {
                *body != but && there.distance(at) < girth + APART / 2.0
            })
        })
    }
}

/// Bodies a body wide, by the cell of [`APART`] they stood in after the last
/// tick's jostling, for a walker making room as it heads somewhere.
#[derive(Resource, Default)]
pub(crate) struct Narrow(Grid);

/// World units within which a walker leans away from another as it heads:
/// half again a body's width, so it turns aside before it is in anybody.
const MAKES_ROOM: f32 = APART * 1.5;

impl Narrow {
    /// Which way a body at `at` leans to keep clear of those near it on its
    /// floor, each the harder the nearer: no more than one, and nothing
    /// where nobody is within [`MAKES_ROOM`].
    pub(crate) fn room(&self, at: Vec2, on: Storey, but: Entity) -> Vec2 {
        let here = (at / APART).floor().as_ivec2();
        let mut lean = Vec2::ZERO;
        for y in -2..=2 {
            for x in -2..=2 {
                let Some(near) = self.0.get(&(here + IVec2::new(x, y), on)) else {
                    continue;
                };
                for (body, there, _) in near {
                    let away = at - *there;
                    let gap = away.length();
                    if *body == but || gap >= MAKES_ROOM || gap <= 1e-3 {
                        continue;
                    }
                    lean += away / gap * (1.0 - gap / MAKES_ROOM);
                }
            }
        }
        lean.clamp_length_max(1.0)
    }
}

fn jostle(
    mut narrow: ResMut<Narrow>,
    mut yields: Local<EntityHashMap<Vec2>>,
    mut wide: ResMut<Wide>,
    mut bodies: Query<Body, Standing>,
    mut spare: Local<Vec<Vec<(Entity, Vec2, f32)>>>,
) {
    let grid = &mut narrow.0;
    let wide = &mut wide.0;
    let cell = |at: Vec2| (at / APART).floor().as_ivec2();
    let wide_cell = |at: Vec2| (at / WIDE_CELL).floor().as_ivec2();
    // A cell let go keeps its list for the next one a body steps into.
    for cells in [&mut *grid, &mut *wide] {
        cells.retain(|_, cell| {
            let stood_in = !cell.is_empty();
            cell.clear();
            if !stood_in {
                spare.push(std::mem::take(cell));
            }
            stood_in
        });
    }
    let mut list = || spare.pop().unwrap_or_default();
    for (body, at, storey, beast, _) in &bodies {
        let on = storey.copied().unwrap_or(Storey::GROUND);
        let girth = girth(beast);
        if girth <= APART / 2.0 {
            grid.entry((cell(at.0), on))
                .or_insert_with(&mut list)
                .push((body, at.0, girth));
        } else {
            let here = wide_cell(at.0);
            for y in -1..=1 {
                for x in -1..=1 {
                    wide.entry((here + IVec2::new(x, y), on))
                        .or_insert_with(&mut list)
                        .push((body, at.0, girth));
                }
            }
        }
    }
    let narrow = APART / 2.0;
    yields.clear();
    for (body, mut at, storey, beast, (driven, crewing)) in &mut bodies {
        let on = storey.copied().unwrap_or(Storey::GROUND);
        let mine = girth(beast);
        let fixed = driven || crewing;
        let mut push = Vec2::ZERO;
        let mut pushed_by = 0_u16;
        // A slime is met here by whoever is in it, which shares the way out
        // with it -- or leaves it all to the slime, if it is not to be
        // moved -- so a slime need not look through the common cells for
        // everybody its width could reach.
        if let Some(near) = wide.get(&(wide_cell(at.0), on)) {
            for (other, there, theirs) in near {
                let Some(into) = overlap(body, at.0, mine, *other, *there, *theirs) else {
                    continue;
                };
                match (mine > narrow, fixed) {
                    (true, _) => {
                        push += into / 2.0;
                        pushed_by += 1;
                    }
                    (false, false) => {
                        push += into / 2.0;
                        pushed_by += 1;
                        *yields.entry(*other).or_default() -= into / 2.0;
                    }
                    (false, true) => *yields.entry(*other).or_default() -= into,
                }
            }
        }
        if fixed {
            continue;
        }
        if mine <= narrow {
            let here = cell(at.0);
            for y in -1..=1 {
                for x in -1..=1 {
                    let Some(near) = grid.get(&(here + IVec2::new(x, y), on)) else {
                        continue;
                    };
                    for (other, there, theirs) in near {
                        if let Some(into) = overlap(body, at.0, mine, *other, *there, *theirs) {
                            push += into / 2.0;
                            pushed_by += 1;
                        }
                    }
                }
            }
        }
        // Averaged, not summed: summed, a body touching several went past
        // them all and was eased back the next tick, rocking in place.
        ease(&mut at, push / f32::from(pushed_by.max(1)), on);
    }
    for (slime, push) in yields.iter() {
        if let Ok((_, mut at, storey, _, (false, false))) = bodies.get_mut(*slime) {
            let on = storey.copied().unwrap_or(Storey::GROUND);
            ease(&mut at, *push, on);
        }
    }
}

/// How far, and which way, a body standing at `at` would have to go to be
/// out of another at `there`, if it is in it at all. Each gives way half of
/// it, so a body a pixel into another is out of it in a tick rather than
/// eased by a share of its width for as long as a fight lasts.
fn overlap(
    body: Entity,
    at: Vec2,
    mine: f32,
    other: Entity,
    there: Vec2,
    theirs: f32,
) -> Option<Vec2> {
    if other == body {
        return None;
    }
    let reach = mine + theirs;
    let away = at - there;
    let gap = away.length();
    if gap >= reach {
        return None;
    }
    // Two on one spot part along a way of their own, the same each tick,
    // rather than not at all.
    let way = match gap > 1e-3 {
        true => away / gap,
        false => match body.index() < other.index() {
            true => Vec2::X,
            false => -Vec2::X,
        },
    };
    Some(way * (reach - gap))
}

/// Moves a body by `push`, no more than [`EASED`] a tick.
fn ease(at: &mut Mut<Position>, push: Vec2, on: Storey) {
    if push == Vec2::ZERO {
        return;
    }
    let to = at.0 + push.clamp_length_max(EASED);
    // Never through a wall or into the rock to make room. A wall stands on a
    // tile's edge and the rock is whole tiles, so an easing that stays on the
    // tile the body stands on -- nearly every one, at under a pixel --
    // crosses neither, and asking cost most of the tick's jostle.
    let from = rareicon_world::chunk::world_to_tile(at.0);
    let onto = rareicon_world::chunk::world_to_tile(to);
    if on == Storey::GROUND
        && onto != from
        && (blocked(at.0, to, &Unknown) || !rareicon_world::height::walkable(onto))
    {
        return;
    }
    at.0 = to;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walker_leans_away_from_the_near_and_not_the_far_or_itself() {
        let me = Entity::from_raw_u32(1).unwrap();
        let near = Entity::from_raw_u32(2).unwrap();
        let far = Entity::from_raw_u32(3).unwrap();
        let mut narrow = Narrow::default();
        let at = Vec2::new(100.0, 100.0);
        for (body, there) in [
            (me, at),
            (near, at + Vec2::new(6.0, 0.0)),
            (far, at + Vec2::new(0.0, MAKES_ROOM + 1.0)),
        ] {
            narrow
                .0
                .entry(((there / APART).floor().as_ivec2(), Storey::GROUND))
                .or_default()
                .push((body, there, APART / 2.0));
        }
        let lean = narrow.room(at, Storey::GROUND, me);
        assert!(lean.x < 0.0 && lean.y.abs() < 1e-4, "{lean}");
        assert!(lean.length() <= 1.0);
        assert_eq!(narrow.room(at, Storey::DECK, me), Vec2::ZERO);
    }

    fn a_crowd() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(CrowdPlugin);
        app
    }

    fn open_ground() -> Vec2 {
        (0..400)
            .map(|at| {
                Vec2::new(
                    640.0 + (at % 20) as f32 * 272.0,
                    640.0 + (at / 20) as f32 * 144.0,
                )
            })
            .find(|at| {
                (-2..=2).all(|x| {
                    (-2..=2).all(|y| {
                        let tile = rareicon_world::chunk::world_to_tile(*at) + IVec2::new(x, y);
                        rareicon_world::height::walkable(tile)
                            && rareicon_world::height::height(tile)
                                == rareicon_world::height::height(tile - IVec2::new(x, y))
                    })
                })
            })
            .expect("no open ground")
    }

    fn body(app: &mut App, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((Position(at), Velocity(Vec2::ZERO), Storey::GROUND))
            .id()
    }

    fn tick(app: &mut App, ticks: usize) {
        for _ in 0..ticks {
            app.world_mut().run_schedule(FixedPostUpdate);
        }
    }

    fn at(app: &App, body: Entity) -> Vec2 {
        app.world().get::<Position>(body).unwrap().0
    }

    /// Three sent to one spot stand apart there.
    #[test]
    fn bodies_on_one_spot_come_apart() {
        let mut app = a_crowd();
        let spot = open_ground();
        let heap: Vec<Entity> = (0..3).map(|_| body(&mut app, spot)).collect();
        tick(&mut app, 60);
        for (n, one) in heap.iter().enumerate() {
            for other in &heap[n + 1..] {
                let gap = at(&app, *one).distance(at(&app, *other));
                assert!(gap > APART * 0.8, "still in each other, {gap} apart");
            }
            assert!(
                at(&app, *one).distance(spot) < APART * 2.0,
                "wandered off the spot"
            );
        }
    }

    /// A body barely in three at once is eased out as far as the deepest asks
    /// and no further: summed, it went past all three, into whoever stood on
    /// its other side, and was eased back the next tick.
    #[test]
    fn a_body_in_several_is_eased_out_no_further_than_one_asks() {
        let mut app = a_crowd();
        let spot = open_ground();
        let me = body(&mut app, spot);
        let deep = APART - 0.5;
        let others: Vec<Entity> = [-0.35_f32, 0.0, 0.35]
            .into_iter()
            .map(|turn| {
                let there = spot - Vec2::from_angle(turn) * deep;
                app.world_mut()
                    .spawn((
                        Position(there),
                        Velocity(Vec2::ZERO),
                        Storey::GROUND,
                        Driven,
                    ))
                    .id()
            })
            .collect();
        let nearest = |app: &App| {
            others
                .iter()
                .map(|other| at(app, *other).distance(at(app, me)))
                .fold(f32::INFINITY, f32::min)
        };
        tick(&mut app, 1);
        assert!(
            nearest(&app) <= APART + 1e-3,
            "eased {} past",
            nearest(&app) - APART
        );
        tick(&mut app, 30);
        assert!(
            nearest(&app) > APART - 0.05,
            "still in them: {}",
            nearest(&app)
        );
    }

    /// A slime is as wide as it is drawn: whoever stands in its body is eased
    /// out of it, and two slimes out of each other.
    #[test]
    fn a_slime_is_stood_clear_of_by_its_width() {
        use mmorpg_net::dim2::Creature;
        let mut app = a_crowd();
        let spot = open_ground();
        let tile = rareicon_world::chunk::world_to_tile(spot);
        let slime = |app: &mut App, at: Vec2, brood: u16| {
            app.world_mut()
                .spawn((
                    Beast::grown(Creature::Slime, 0, tile, brood),
                    Splits,
                    Position(at),
                    Velocity(Vec2::ZERO),
                    Storey::GROUND,
                ))
                .id()
        };
        let whole = slime(&mut app, spot, 0);
        let child = slime(&mut app, spot + Vec2::new(0.0, 40.0), 1);
        let other = slime(&mut app, spot + Vec2::new(10.0, 40.0), 2);
        let inside = body(&mut app, spot + Vec2::new(5.0, 1.0));
        let beside = body(&mut app, spot + Vec2::new(-3.0, 44.0));
        tick(&mut app, 90);
        let gap = |one: Entity, other: Entity| at(&app, one).distance(at(&app, other));
        let goblin = APART / 2.0;
        assert!(
            gap(inside, whole) > (SLIME_GIRTH + goblin) * 0.9,
            "still in the slime"
        );
        let small = SLIME_GIRTH * slime_size(1);
        assert!(gap(beside, child) > (small + goblin) * 0.9);
        assert!(
            gap(child, other) > small * 2.0 * 0.9,
            "two slimes in one another"
        );
    }

    /// A player is stood clear of, never moved; a body on another floor is
    /// not in the way at all.
    #[test]
    fn a_player_is_not_moved_and_another_floor_is_not_in_the_way() {
        let mut app = a_crowd();
        let spot = open_ground();
        let player = app
            .world_mut()
            .spawn((Position(spot), Velocity(Vec2::ZERO), Storey::GROUND, Driven))
            .id();
        let beside = body(&mut app, spot + Vec2::X);
        let above = app
            .world_mut()
            .spawn((Position(spot), Velocity(Vec2::ZERO), Storey::DECK))
            .id();
        tick(&mut app, 60);
        assert_eq!(at(&app, player), spot, "the player was shoved");
        assert!(at(&app, beside).distance(spot) > APART * 0.8);
        assert_eq!(at(&app, above), spot, "moved by somebody on another floor");
    }
}
