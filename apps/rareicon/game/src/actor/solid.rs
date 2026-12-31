//! Blocking footprints, shared by every walker. A footprint is one ellipse;
//! composite shapes are several child entities, read via `GlobalTransform`.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use rareicon_world::chunk::{TILE_SIZE, world_to_tile};
use rareicon_world::height::{FALL_SPEED, fall_hurt, walkable};
use rareicon_world::structures::Storey;

use crate::GameSet;
use crate::actor::party::PartyMember;
use crate::actor::player::{Player, Velocity};
use crate::actor::vitals::Hurt;

/// The player's footprint on the ground, far smaller than the sprite so they
/// are not stopped a body's width from everything.
pub const FEET: f32 = 3.5;

/// An ellipse at the thing's foot, not its silhouette, so walkers can pass
/// behind tall things.
#[derive(Component, Clone, Copy)]
pub struct Blocking {
    /// Half-extents in world units.
    pub half: Vec2,
}

/// Pass limit for resolving overlaps. One suffices for a lone ellipse, but
/// composite footprints need several to settle in the wedge between pieces.
const PASSES: usize = 8;

pub struct SolidPlugin;

impl Plugin for SolidPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Solids>()
            .add_systems(PreUpdate, index)
            // Online the server walks the body and knows no solids, so a local
            // push is undone by `follow_server` next frame and only shimmers.
            .add_systems(
                Update,
                (bump_off_solids, bump_off_cliffs)
                    .chain()
                    .run_if(not(resource_exists::<crate::net::Online>))
                    .in_set(GameSet::Simulate),
            );
    }
}

/// World units per grid cell; a few footprints wide, so a walker reads a
/// handful of cells rather than every solid streamed in.
const CELL: f32 = 32.0;

/// Every solid, bucketed by the cell its middle is in.
#[derive(Resource, Default)]
pub struct Solids {
    cells: HashMap<IVec2, Vec<Stands>>,
    /// The largest half-extent indexed, so a lookup widens by it and never
    /// misses a footprint whose middle sits in a cell further out.
    widest: f32,
}

impl Solids {
    pub fn of(solids: impl IntoIterator<Item = Stands>) -> Self {
        let mut index = Solids::default();
        for (at, blocking) in solids {
            index.widest = index.widest.max(blocking.half.max_element());
            index
                .cells
                .entry(cell_of(at))
                .or_default()
                .push((at, blocking));
        }
        index
    }

    pub fn widest(&self) -> f32 {
        self.widest
    }

    /// Every solid whose footprint could reach within `reach` of `at`, into `out`.
    pub fn near(&self, at: Vec2, reach: f32, out: &mut Vec<Stands>) {
        out.clear();
        out.extend(self.around(at, reach).copied());
    }

    fn around(&self, at: Vec2, reach: f32) -> impl Iterator<Item = &Stands> {
        let span = Vec2::splat(reach + self.widest);
        let (low, high) = (cell_of(at - span), cell_of(at + span));
        (low.y..=high.y)
            .flat_map(move |y| (low.x..=high.x).map(move |x| IVec2::new(x, y)))
            .filter_map(|cell| self.cells.get(&cell))
            .flatten()
    }

    pub fn taken(&self, spot: Vec2, feet: f32) -> bool {
        self.around(spot, feet)
            .any(|(at, blocking)| inside(*blocking, spot - *at, feet))
    }

    /// [`settle`] against the solids near enough to matter. Each pass moves a
    /// body at most one footprint plus its feet, so three of those bound where
    /// it can end up.
    pub fn settle(&self, standing: Vec2, feet: f32, scratch: &mut Vec<Stands>) -> Vec2 {
        self.near(standing, 2.0 * self.widest + 3.0 * feet, scratch);
        settle(standing, feet, scratch)
    }
}

fn cell_of(at: Vec2) -> IVec2 {
    (at / CELL).floor().as_ivec2()
}

/// Rebuilt only when a solid appears, moves or goes; scenery is static, so
/// most frames skip it. `PreUpdate` sees last frame's spawns with their
/// propagated `GlobalTransform`, where `Update` would see them at the origin.
pub fn index(
    mut index: ResMut<Solids>,
    solids: Query<(&GlobalTransform, &Blocking), Without<PartyMember>>,
    moved: Query<
        (),
        (
            With<Blocking>,
            Without<PartyMember>,
            Without<crate::scenery::chop::Shaken>,
            Or<(Added<Blocking>, Changed<GlobalTransform>)>,
        ),
    >,
    mut gone: RemovedComponents<Blocking>,
) {
    let removed = gone.read().count() > 0;
    if !removed && moved.is_empty() {
        return;
    }
    *index = Solids::of(
        solids
            .iter()
            .map(|(at, blocking)| (at.translation().truncate(), *blocking)),
    );
}

/// In `Simulate` rather than `Movement` so it corrects the final position;
/// resolving earlier leaves a frame of shimmer against every boulder.
/// `GlobalTransform` so colliders can be children placed by offset.
fn bump_off_solids(
    solids: Res<Solids>,
    mut scratch: Local<Vec<Stands>>,
    mut player: Query<(&mut Transform, Option<&Storey>), With<Player>>,
) {
    let Ok((mut player, storey)) = player.single_mut() else {
        return;
    };
    if storey == Some(&Storey::ABOARD) {
        return;
    }
    let standing = player.translation.truncate();
    let out = solids.settle(standing, FEET, &mut scratch);
    if out != standing {
        player.translation.x = out.x;
        player.translation.y = out.y;
    }
}

/// Rock is not in the [`Solids`] index: it is the ground itself, and a tile of
/// wall per entity would be thousands of them in view. So it is resolved
/// against the grid instead, after the footprints, which is also what keeps a
/// boulder from shoving a walker into a cliff.
fn bump_off_cliffs(
    mut commands: Commands,
    time: Res<Time>,
    mut hurt: MessageWriter<Hurt>,
    // Every body that walks, not only the player: a companion whose station lands in a wall and a
    // minion summoned against one are as stuck as the player was, and a wall they can stand inside
    // is a wall they can be pushed inside.
    mut walkers: Query<(Entity, &mut Transform, Option<&Falling>, Option<&Storey>), With<Velocity>>,
) {
    let step = FALL_SPEED * time.delta_secs();
    for (who, mut body, falling, storey) in walkers.iter_mut() {
        if storey == Some(&Storey::ABOARD) {
            continue;
        }
        let standing = body.translation.truncate();

        // A wall with ground under it is fallen down; one with none, the
        // corner of a wall a walker clipped, is stepped out of.
        if let Some(drop) = rareicon_world::height::fall(standing) {
            if falling.is_none() {
                commands.entity(who).insert(Falling { tiles: drop.tiles });
            }
            let down = standing.move_towards(drop.to, step);
            body.translation.x = down.x;
            body.translation.y = down.y;
            continue;
        }

        if let Some(falling) = falling {
            commands.entity(who).remove::<Falling>();
            hurt.write(Hurt {
                target: who,
                amount: fall_hurt(falling.tiles) as u32 * crate::actor::stats::SCALE,
                // The world did it, not a body.
                from: None,
                guarded: false,
                // No armour is worn against the ground: the server charges for the whole drop and
                // so does this, or the same fall costs two different amounts on the two ends.
                soaked: false,
            });
        }

        let Some(out) = off_rock(standing) else {
            continue;
        };
        body.translation.x = out.x;
        body.translation.y = out.y;
    }
}

/// A body on its way down a wall, offline. Online the server holds the same state -- see
/// `rareicon-server`'s `movement` -- and what both are for is that the drop is paid for once, when
/// the body reaches the bottom rather than on every tick it spends inside the rock.
#[derive(Component)]
pub struct Falling {
    tiles: i32,
}

/// Where to stand instead, or `None` on walkable ground.
///
/// Out the nearest side: a walker who clips the corner of a wall is put back on
/// the ground they came from rather than teleported round it.
pub fn off_rock(standing: Vec2) -> Option<Vec2> {
    let tile = world_to_tile(standing);
    if walkable(tile) {
        return None;
    }

    let size = TILE_SIZE as f32;
    let low = tile.as_vec2() * size;
    let ways = [
        (IVec2::X, Vec2::new(low.x + size + FEET, standing.y)),
        (-IVec2::X, Vec2::new(low.x - FEET, standing.y)),
        (IVec2::Y, Vec2::new(standing.x, low.y + size + FEET)),
        (-IVec2::Y, Vec2::new(standing.x, low.y - FEET)),
    ];
    ways.iter()
        .filter(|(way, _)| walkable(tile + *way))
        .map(|(_, out)| *out)
        .min_by(|a, b| {
            let far = |p: &Vec2| (*p - standing).length_squared();
            far(a).total_cmp(&far(b))
        })
}

/// [`rareicon_world::height::slide`] with the walker's own footprint, which is the whole of what
/// the game crate has to say about it: the rule is shared with the server.
pub fn slide(at: Vec2, by: Vec2, now: rareicon_world::WorldTime) -> Vec2 {
    let slid = rareicon_world::height::slide(at, by, FEET);
    // By the rule the server walks a party by, so the rock is where this
    // view draws it at both ends.
    let slid = rareicon_world::gates::clear_of_mounds(slid, FEET, crate::actor::camera::VIEW);
    let slid = rareicon_world::structures::clear_of_structures(slid, FEET, None);
    // A raised leaf is no ground for anything that walks, as the server has it.
    rareicon_world::bridge::clear(slid, FEET, Some(now))
}

/// [`slide`] for a body that rides a lift: by [`rareicon_world::structures::step_on`], the rule
/// the server walks a player by, onto a car while it is down and off it at either end, and onto
/// whichever storey that leaves it on.
pub fn walk(at: Vec2, by: Vec2, storey: Storey, now: rareicon_world::WorldTime) -> (Vec2, Storey) {
    if storey == Storey::ABOARD {
        return rareicon_world::structures::step_on(at, at + by, storey, FEET, now);
    }
    let slid = rareicon_world::height::slide(at, by, FEET);
    let slid = rareicon_world::gates::clear_of_mounds(slid, FEET, crate::actor::camera::VIEW);
    rareicon_world::structures::step_on(at, slid, storey, FEET, now)
}

/// How far, in tiles, to look for standing ground when a goal lands in rock.
const STANDING_REACH: i32 = 5;

/// The nearest spot to `goal` that a body could actually stand on.
///
/// A companion's station is a fixed offset behind whoever it follows, so it lands wherever that
/// puts it -- including inside a cliff. Walking at a goal in rock is a walk that can never arrive:
/// the router has nothing to give and the walker spends the rest of its life against the wall.
pub fn nearest_standing(goal: Vec2) -> Vec2 {
    let tile = world_to_tile(goal);
    if walkable(tile) {
        return goal;
    }

    let size = TILE_SIZE as f32;
    let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * size;
    (1..=STANDING_REACH)
        .flat_map(|ring| {
            (-ring..=ring).flat_map(move |dx| {
                [IVec2::new(dx, ring), IVec2::new(dx, -ring)]
                    .into_iter()
                    .chain([IVec2::new(ring, dx), IVec2::new(-ring, dx)])
            })
        })
        .map(|step| tile + step)
        .filter(|near| walkable(*near))
        .map(middle)
        .min_by(|a, b| {
            let far = |p: &Vec2| (*p - goal).length_squared();
            far(a).total_cmp(&far(b))
        })
        .unwrap_or(goal)
}

pub type Stands = (Vec2, Blocking);

pub fn settle(standing: Vec2, feet: f32, solids: &[Stands]) -> Vec2 {
    let mut standing = standing;
    for _ in 0..PASSES {
        // Resolve the deepest overlap each pass: resolving in turn makes two
        // adjoining footprints fight, leaving the walker inside one of them.
        let mut worst: Option<(Vec2, f32)> = None;
        for (here, blocking) in solids {
            let Some(deep) = depth(*blocking, standing - *here, feet) else {
                continue;
            };
            if worst.is_none_or(|(_, worse)| deep < worse) {
                worst = Some((*here + push_out(*blocking, standing - *here, feet), deep));
            }
        }
        let Some((out, _)) = worst else {
            break;
        };
        standing = out;
    }
    standing
}

/// Unlike [`depth`], the exact middle counts as inside. Use this to test a
/// free spot; use [`depth`] to push a body out of where it already is.
pub fn inside(blocking: Blocking, off: Vec2, feet: f32) -> bool {
    rareicon_world::props::inside_foot(blocking.half, off, feet)
}

#[cfg(test)]
pub fn taken(spot: Vec2, feet: f32, solids: &[Stands]) -> bool {
    solids
        .iter()
        .any(|(at, blocking)| inside(*blocking, spot - *at, feet))
}

/// Fraction of the way from edge (1) to middle (0), or `None` if clear. The
/// exact middle is `None` because a body's own footprint is in every list.
pub fn depth(blocking: Blocking, off: Vec2, feet: f32) -> Option<f32> {
    let half = blocking.half + Vec2::splat(feet);
    let away = (off / half).length();
    (away < 1.0 && away > 0.0).then_some(away)
}

/// Scales the offset out to the edge rather than stepping along a normal, so
/// the direction cannot flip near the middle.
pub fn push_out(blocking: Blocking, off: Vec2, feet: f32) -> Vec2 {
    // Growing the footprint by the walker's feet turns shape overlap into a
    // point-in-ellipse test.
    let half = blocking.half + Vec2::splat(feet);

    let unit = off / half;
    let away = unit.length();
    if away >= 1.0 || away == 0.0 {
        return off;
    }
    unit / away * half
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::TILE_SIZE;

    const BOULDER: Blocking = Blocking {
        half: Vec2::new(8.0, 5.8),
    };

    #[test]
    fn a_walker_who_steps_into_a_wall_is_put_back_on_the_ground() {
        // Somewhere with a wall in it: found by `height::where_the_tallest_walls_are`.
        let inside = Vec2::new(-2776.0, 6392.0);
        assert!(!walkable(world_to_tile(inside)), "the test wall has moved");

        let out = off_rock(inside).expect("a walker in rock is moved");
        assert!(
            walkable(world_to_tile(out)),
            "pushed out of one wall and into another at {out}"
        );
        assert!(off_rock(out).is_none(), "the push did not settle");
    }

    #[test]
    fn a_body_that_starts_inside_a_wall_comes_down_it_and_is_hurt_once() {
        let wall = Vec2::new(-2776.0, 6392.0);
        let drop =
            rareicon_world::height::fall(wall).expect("the test wall has no ground under it");

        let mut app = App::new();
        // No `TimePlugin`: it would write the real clock over the step advanced below, and a fall
        // of a tile and a half takes a tenth of a second of it.
        app.init_resource::<Time>()
            .add_message::<Hurt>()
            .add_systems(Update, bump_off_cliffs);
        let who = app
            .world_mut()
            .spawn((
                Player,
                Velocity(Vec2::ZERO),
                Transform::from_translation(wall.extend(0.0)),
            ))
            .id();

        // Long enough for the whole drop at `FALL_SPEED`, and then some standing at the bottom.
        let step = 1.0 / 60.0;
        let ticks = (wall.distance(drop.to) / (FALL_SPEED * step)).ceil() as usize + 30;
        let mut owed = Vec::new();
        for _ in 0..ticks {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.update();
            let world = app.world_mut();
            let mut blows = world.resource_mut::<Messages<Hurt>>();
            owed.extend(blows.drain().filter(|blow| blow.target == who));
        }

        let landed = app
            .world()
            .get::<Transform>(who)
            .expect("the player")
            .translation
            .truncate();
        assert!(
            walkable(world_to_tile(landed)),
            "still in the wall at {landed}"
        );
        assert_eq!(owed.len(), 1, "the drop was charged {} times", owed.len());
        assert_eq!(
            owed[0].amount,
            fall_hurt(drop.tiles) as u32 * crate::actor::stats::SCALE,
            "a {} tile drop cost the wrong amount",
            drop.tiles
        );
        assert!(
            app.world().get::<Falling>(who).is_none(),
            "still falling on the ground"
        );
    }

    #[test]
    fn a_step_into_rock_is_not_taken() {
        // Standing on the lip, walking south off it: the wall starts on the next tile down.
        let wall = Vec2::new(-2776.0, 6392.0);
        let standing = Vec2::new(wall.x, wall.y + TILE_SIZE as f32);
        assert!(walkable(world_to_tile(standing)), "the test lip has moved");
        assert!(!walkable(world_to_tile(wall)), "the test wall has moved");

        let out = slide(
            standing,
            Vec2::new(0.0, -8.0),
            rareicon_world::WorldTime::default(),
        );
        assert!(
            walkable(world_to_tile(out)),
            "walked into the wall at {out}"
        );
        assert_eq!(out.y, standing.y, "stepped south into rock");
    }

    #[test]
    fn a_walker_slides_along_a_wall_rather_than_sticking_to_it() {
        let wall = Vec2::new(-2776.0, 6392.0);
        let standing = Vec2::new(wall.x, wall.y + TILE_SIZE as f32);

        // South-east into the wall: the southward half is refused, the eastward half is not.
        let out = slide(
            standing,
            Vec2::new(6.0, -6.0),
            rareicon_world::WorldTime::default(),
        );
        assert!(out.x > standing.x, "stuck against the wall at {out}");
        assert!(walkable(world_to_tile(out)), "slid into the wall at {out}");
    }

    #[test]
    fn a_station_in_the_rock_is_moved_to_ground_beside_it() {
        let wall = Vec2::new(-2776.0, 6392.0);
        assert!(!walkable(world_to_tile(wall)), "the test wall has moved");

        let standing = nearest_standing(wall);
        assert!(
            walkable(world_to_tile(standing)),
            "still in the wall at {standing}"
        );
        assert!(
            standing.distance(wall) < (STANDING_REACH as f32 + 1.0) * TILE_SIZE as f32,
            "sent halfway across the world to {standing}"
        );
    }

    #[test]
    fn a_station_on_open_ground_is_left_where_it_is() {
        let open = Vec2::new(0.0, 0.0);
        assert_eq!(nearest_standing(open), open);
    }

    #[test]
    fn open_ground_is_left_alone() {
        let open = Vec2::new(0.0, 0.0);
        assert!(walkable(world_to_tile(open)), "the spawn is inside a wall");
        assert_eq!(off_rock(open), None);
    }

    #[test]
    fn walking_into_something_solid_puts_you_against_it_rather_than_through_it() {
        let half = BOULDER.half + Vec2::splat(FEET);

        let pushed = push_out(BOULDER, Vec2::new(1.0, 0.5), FEET);
        let unit = (pushed / half).length();
        assert!(
            (unit - 1.0).abs() < 1e-4,
            "pushed to {unit:.3} of the way out"
        );

        // A collision that moves something it wasn't touching teleports you
        // as you walk past.
        let outside = Vec2::new(half.x * 2.0, 0.0);
        assert_eq!(push_out(BOULDER, outside, FEET), outside);
    }

    fn scattered(count: usize) -> Vec<Stands> {
        let mut seed = 0x9e37_79b9_u32;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32
        };
        (0..count)
            .map(|_| {
                let at = Vec2::new(next(), next()) * 800.0 - 400.0;
                let half = Vec2::new(2.0 + next() * 14.0, 2.0 + next() * 10.0);
                (at, Blocking { half })
            })
            .collect()
    }

    #[test]
    fn the_index_answers_as_the_whole_list_would() {
        let every = scattered(600);
        let index = Solids::of(every.iter().copied());
        let mut scratch = Vec::new();
        for (walker, _) in scattered(400) {
            for feet in [FEET, 6.0, 16.0] {
                assert_eq!(
                    index.settle(walker, feet, &mut scratch),
                    settle(walker, feet, &every),
                    "settled differently from {walker} with feet {feet}"
                );
                assert_eq!(
                    index.taken(walker, feet),
                    taken(walker, feet, &every),
                    "disagreed on whether {walker} is taken"
                );
            }
        }
    }

    #[test]
    fn a_felled_solid_stops_blocking() {
        let mut app = App::new();
        app.init_resource::<Solids>().add_systems(PreUpdate, index);
        let at = Vec2::new(100.0, 40.0);
        let boulder = app
            .world_mut()
            .spawn((BOULDER, GlobalTransform::from_translation(at.extend(0.0))))
            .id();

        app.update();
        assert!(app.world().resource::<Solids>().taken(at, FEET));

        app.world_mut().entity_mut(boulder).remove::<Blocking>();
        app.update();
        assert!(!app.world().resource::<Solids>().taken(at, FEET));
    }

    #[test]
    fn being_pushed_out_never_drags_you_around_it() {
        for step in 0..16 {
            let turn = step as f32 / 16.0 * std::f32::consts::TAU;
            let inside = Vec2::new(turn.cos(), turn.sin()) * 0.6;
            let pushed = push_out(BOULDER, inside, FEET);
            assert!(
                pushed.normalize().dot(inside.normalize()) > 0.999,
                "pushed from {inside} to {pushed}"
            );
        }
    }
}
