//! Chunk streaming shared by every scattered thing. A new kind is a marker
//! implementing [`Scatter`] plus a system calling [`Spread::around`] with its
//! spawn closure; each chunk's contents hang off one parent so a single
//! despawn drops the chunk.

use std::marker::PhantomData;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::actor::player::Player;
use crate::world::chunk::ChunkCoord;
use crate::world::forge::Pending;
use crate::world::ring::{Footprint, Ring};

/// Implemented on the per-chunk parent marker, which also keys the resource:
/// `Spread<Planted>` and `Spread<Strewn>` stay separate by type.
pub trait Scatter: Component + Default {
    /// Chebyshev radius in chunks. Too small and things pop in at the view
    /// edge; too large and off-screen chunks cost for nothing.
    const RADIUS: i32;

    /// New chunks filled per frame. Crossing a boundary brings up to nine in
    /// at once, and filling them together was a 150 ms hitch; leftovers are
    /// picked up next frame. Same fight as `forge::COLLECT_BUDGET`.
    const BUDGET: usize = 1;
}

/// A loaded chunk whose contents no longer match what it was filled from, such
/// as ground the server has handed back to generation.
#[derive(Message, Clone, Copy, Debug)]
pub struct Restream(pub ChunkCoord);

#[derive(Resource)]
pub struct Spread<T: Scatter> {
    chunks: HashMap<ChunkCoord, Entity>,
    centre: Option<ChunkCoord>,
    /// What a view zoomed under the least stop draws; `None` at a whole stop.
    view: Option<Footprint>,
    of: PhantomData<T>,
}

impl<T: Scatter> Default for Spread<T> {
    fn default() -> Self {
        Self {
            chunks: HashMap::default(),
            centre: None,
            view: None,
            of: PhantomData,
        }
    }
}

/// Chunks a planned spread drops a frame: a chunk's despawn takes every body on
/// it, and a crossing leaves three behind at once.
pub const DROPS: usize = 1;

/// Chunks filled since last read. A static, not a resource, so a diagnostic
/// doesn't need a `ResMut` in the five generic callers of [`Spread::around`].
static FILLED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Read and cleared by [`crate::hitch`]: forge's `in_flight` doesn't cover
/// this streamer, which hid its stutter.
pub fn filled_since_last_asked() -> usize {
    FILLED.swap(0, std::sync::atomic::Ordering::Relaxed)
}

impl<T: Scatter> Spread<T> {
    /// The chunks round a centre this spread is laid to.
    fn ring(&self) -> Ring {
        Ring {
            radius: T::RADIUS,
            view: self.view,
            spare: 0,
        }
    }

    /// Drops chunks out of range and calls `fill` for each new one with the
    /// chunk and the parent its contents should hang off.
    pub fn around(
        &mut self,
        commands: &mut Commands,
        centre: ChunkCoord,
        mut fill: impl FnMut(&mut Commands, ChunkCoord, Entity),
    ) {
        // Everything held was in range of this centre last time, so a full
        // spread that hasn't moved has nothing to drop or fill.
        let ring = self.ring();
        if self.centre == Some(centre) && self.chunks.len() == ring.round(centre).count() {
            return;
        }
        self.centre = Some(centre);

        // Despawn first so entities are freed before new ones spawn.
        self.chunks.retain(|coord, parent| {
            if ring.holds(centre, *coord) {
                return true;
            }
            commands.entity(*parent).despawn();
            false
        });

        // An empty spread has nothing on screen to stutter, so the first
        // fill takes everything rather than leaving the player in a void.
        let budget = match self.chunks.is_empty() {
            true => usize::MAX,
            false => T::BUDGET.max(1),
        };

        // Nearest first so the budget fills what the player walks into, not
        // a far corner.
        let mut wanted: Vec<ChunkCoord> = ring
            .round(centre)
            .filter(|coord| !self.chunks.contains_key(coord))
            .collect();
        wanted.sort_by_key(|coord| centre.ring_distance(*coord));

        for coord in wanted.into_iter().take(budget) {
            // At the origin so children use world coordinates directly; it
            // needs its own transform and visibility for either to propagate.
            let parent = commands
                .spawn((
                    T::default(),
                    Transform::default(),
                    Visibility::default(),
                    InheritedVisibility::default(),
                ))
                .id();

            fill(commands, coord, parent);
            self.chunks.insert(coord, parent);
            FILLED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// [`Spread::around`] with each chunk's contents worked out on a worker:
    /// `plan` hands back the job for a chunk, plain data only, and `place`
    /// spawns what it made under the chunk's parent.
    ///
    /// What a chunk holds asks the world about water, edges, structures and
    /// roads, and the first question in a region lays the region out -- whole
    /// seconds, on a frame. So nothing is worked out here; a chunk is filled
    /// when its plan lands, [`Scatter::BUDGET`] a frame, and dropped
    /// [`DROPS`] a frame.
    pub fn around_planned<P, J>(
        &mut self,
        commands: &mut Commands,
        centre: ChunkCoord,
        planning: &mut Pending<P>,
        plan: impl Fn(ChunkCoord) -> J,
        mut place: impl FnMut(&mut Commands, ChunkCoord, Entity, P),
    ) where
        P: Send + Sync + 'static,
        J: FnOnce() -> P + Send + 'static,
    {
        let ring = self.ring();
        // A plan put off for a province is not in flight, so a full count alone
        // could hide a chunk still to come behind one still to go.
        if self.centre == Some(centre)
            && self.chunks.len() == ring.round(centre).count()
            && self.chunks.keys().all(|coord| ring.holds(centre, *coord))
        {
            return;
        }
        self.centre = Some(centre);

        let mut dropped = 0;
        self.chunks.retain(|coord, parent| {
            if ring.holds(centre, *coord) || dropped == DROPS {
                return true;
            }
            commands.entity(*parent).despawn();
            dropped += 1;
            false
        });
        planning.keep(|coord| ring.holds(centre, coord));

        let empty = !self.chunks.keys().any(|coord| ring.holds(centre, *coord));
        let mut wanted: Vec<ChunkCoord> = ring
            .round(centre)
            .filter(|coord| !self.chunks.contains_key(coord))
            .collect();
        // Nearest first, so the queue works on what the player walks into.
        wanted.sort_by_key(|coord| centre.ring_distance(*coord));
        for coord in wanted {
            if !planning.building(coord) {
                planning.start(coord, plan(coord));
            }
        }

        let budget = match empty {
            true => usize::MAX,
            false => T::BUDGET.max(1),
        };
        for (coord, made) in planning.collect(budget) {
            if !ring.holds(centre, coord) || self.chunks.contains_key(&coord) {
                continue;
            }
            let parent = commands
                .spawn((
                    T::default(),
                    Transform::default(),
                    Visibility::default(),
                    InheritedVisibility::default(),
                ))
                .id();
            place(commands, coord, parent, made);
            self.chunks.insert(coord, parent);
            FILLED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// [`Spread::forget`] for a planned spread: a plan still in flight was
    /// worked out from what has since changed.
    pub fn forget_planned<P: Send + Sync + 'static>(
        &mut self,
        commands: &mut Commands,
        restream: &mut MessageReader<Restream>,
        planning: &mut Pending<P>,
    ) {
        for Restream(coord) in restream.read() {
            planning.forget(*coord);
            if let Some(parent) = self.chunks.remove(coord) {
                commands.entity(parent).despawn();
            }
        }
    }

    /// Drops each restreamed chunk so the next [`Spread::around`] fills it
    /// again, in the same frame as long as nothing nearer is waiting.
    #[cfg(test)]
    pub fn forget(&mut self, commands: &mut Commands, restream: &mut MessageReader<Restream>) {
        for Restream(coord) in restream.read() {
            if let Some(parent) = self.chunks.remove(coord) {
                commands.entity(parent).despawn();
            }
        }
    }

    pub fn held(&self) -> impl Iterator<Item = ChunkCoord> + '_ {
        self.chunks.keys().copied()
    }

    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    pub fn loaded(&self) -> usize {
        self.chunks.len()
    }
}

/// Lays a spread of scenery out to the window's edges while the view is zoomed
/// under the least stop, and back to [`Scatter::RADIUS`] at a whole stop.
pub fn widen<T: Scatter>(
    mut spread: ResMut<Spread<T>>,
    zoom: Option<Res<crate::actor::camera::PixelZoom>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
) {
    let view = crate::world::under_view(zoom.as_deref(), &windows);
    if spread.view != view {
        spread.view = view;
        // Another shape can hold as many chunks, which a count cannot tell.
        spread.centre = None;
    }
}

/// `None` before the player spawns, which an `Update` system can't rule out.
pub fn centred_on(player: &Query<&Transform, With<Player>>) -> Option<ChunkCoord> {
    player
        .single()
        .ok()
        .map(|at| ChunkCoord::from_world(at.translation.truncate()))
}

/// [`centred_on`] for what is drawn where the view is, wherever the body.
pub fn viewed_from(
    player: &Query<&Transform, With<Player>>,
    pan: &crate::actor::camera::Pan,
) -> Option<ChunkCoord> {
    player
        .single()
        .ok()
        .map(|at| ChunkCoord::from_world(at.translation.truncate() + pan.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Component, Default)]
    struct Thing;

    impl Scatter for Thing {
        const RADIUS: i32 = 1;
    }

    #[test]
    fn walking_into_a_chunk_fills_it_and_walking_out_drops_it() {
        let mut world = World::new();
        let mut spread = Spread::<Thing>::default();

        let mut filled = Vec::new();
        world.commands().queue(|_: &mut World| {});
        let mut commands = world.commands();
        spread.around(&mut commands, ChunkCoord(IVec2::ZERO), |_, coord, _| {
            filled.push(coord);
        });
        assert_eq!(filled.len(), 9, "a radius of one is nine chunks");
        assert_eq!(spread.loaded(), 9);

        // Refilling held chunks every frame would respawn the world.
        let mut again = Vec::new();
        let mut commands = world.commands();
        spread.around(&mut commands, ChunkCoord(IVec2::ZERO), |_, coord, _| {
            again.push(coord);
        });
        assert!(again.is_empty(), "the same ground was filled twice");

        // One chunk east: three out at once, three in over [`Scatter::BUDGET`]-
        // limited frames.
        let mut moved = Vec::new();
        for _ in 0..Thing::BUDGET.max(1) {
            let mut commands = world.commands();
            spread.around(
                &mut commands,
                ChunkCoord(IVec2::new(1, 0)),
                |_, coord, _| {
                    moved.push(coord);
                },
            );
        }
        assert_eq!(
            moved.len(),
            Thing::BUDGET.max(1),
            "one frame filled more than its budget"
        );
        assert!(
            moved.iter().all(|coord| coord.0.x == 2),
            "the new column is the far side of where the player went"
        );

        for _ in 0..3 {
            let mut commands = world.commands();
            spread.around(
                &mut commands,
                ChunkCoord(IVec2::new(1, 0)),
                |_, coord, _| {
                    moved.push(coord);
                },
            );
        }
        assert_eq!(moved.len(), 3, "the column never finished arriving");
        assert_eq!(spread.loaded(), 9, "the spread grew rather than moved");
    }

    #[test]
    fn walking_back_refills_what_was_dropped() {
        let mut world = World::new();
        let mut spread = Spread::<Thing>::default();
        let mut walk = |spread: &mut Spread<Thing>, to: IVec2, frames: usize| {
            let mut filled = Vec::new();
            for _ in 0..frames {
                let mut commands = world.commands();
                spread.around(&mut commands, ChunkCoord(to), |_, coord, _| {
                    filled.push(coord);
                });
            }
            filled
        };

        walk(&mut spread, IVec2::ZERO, 1);
        walk(&mut spread, IVec2::X, 4);
        let back = walk(&mut spread, IVec2::ZERO, 4);

        assert_eq!(back.len(), 3, "the dropped column never came back");
        assert!(back.iter().all(|coord| coord.0.x == -1));
        assert_eq!(spread.loaded(), 9);
        assert!(walk(&mut spread, IVec2::ZERO, 2).is_empty());
    }

    #[test]
    fn a_budget_spends_itself_on_the_ground_nearest_the_player() {
        let mut world = World::new();
        let mut spread = Spread::<Thing>::default();

        let mut commands = world.commands();
        spread.around(&mut commands, ChunkCoord(IVec2::ZERO), |_, _, _| {});

        // Two east: the player's own chunk is new but some of the ring is
        // held; an emptied spread would fill in one go on purpose.
        let moved = ChunkCoord(IVec2::new(2, 0));
        let mut first = Vec::new();
        let mut commands = world.commands();
        spread.around(&mut commands, moved, |_, coord, _| first.push(coord));

        assert_eq!(first.len(), Thing::BUDGET.max(1));
        assert_eq!(
            first[0], moved,
            "the budget went somewhere other than under the player"
        );
    }

    #[test]
    fn a_restreamed_chunk_is_filled_again_and_nothing_else_is() {
        let mut app = App::new();
        app.add_message::<Restream>()
            .insert_resource(Spread::<Thing>::default())
            .init_resource::<Filled>()
            .add_systems(Update, fill);
        app.update();
        app.world_mut().resource_mut::<Filled>().0.clear();

        let twice = ChunkCoord(IVec2::new(1, -1));
        app.world_mut().write_message(Restream(twice));
        app.update();
        assert_eq!(app.world().resource::<Filled>().0, vec![twice]);
    }

    /// Frames of `around_planned` at `centre` until nothing is in flight,
    /// with what each frame placed and dropped.
    fn plant_at(
        world: &mut World,
        spread: &mut Spread<Thing>,
        planning: &mut Pending<IVec2>,
        centre: ChunkCoord,
    ) -> Vec<(Vec<ChunkCoord>, usize)> {
        let mut frames = Vec::new();
        let waited = std::time::Instant::now();
        loop {
            let before = spread.loaded();
            let mut placed = Vec::new();
            let mut commands = world.commands();
            spread.around_planned(
                &mut commands,
                centre,
                planning,
                |coord| move || coord.0,
                |_, coord, _, made| {
                    assert_eq!(made, coord.0, "a chunk was given another's plan");
                    placed.push(coord);
                },
            );
            world.flush();
            let dropped = before + placed.len() - spread.loaded();
            frames.push((placed, dropped));
            let wanted = spread.ring().round(centre).count();
            if planning.in_flight() == 0 && spread.loaded() == wanted {
                return frames;
            }
            assert!(waited.elapsed().as_secs() < 10, "the plans never landed");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn a_planned_spread_fills_as_plans_land_and_drops_a_little_a_frame() {
        let mut world = World::new();
        let mut spread = Spread::<Thing>::default();
        let mut planning = Pending::<IVec2>::default();

        let first = plant_at(
            &mut world,
            &mut spread,
            &mut planning,
            ChunkCoord(IVec2::ZERO),
        );
        let placed: usize = first.iter().map(|(placed, _)| placed.len()).sum();
        assert_eq!(placed, 9, "a radius of one is nine chunks");

        let east = plant_at(&mut world, &mut spread, &mut planning, ChunkCoord(IVec2::X));
        for (placed, dropped) in &east {
            assert!(
                placed.len() <= Thing::BUDGET.max(1),
                "{} landed at once",
                placed.len()
            );
            assert!(*dropped <= DROPS, "{dropped} dropped at once");
        }
        let placed: usize = east.iter().map(|(placed, _)| placed.len()).sum();
        assert_eq!(placed, 3, "one chunk east is three new");
        // Planted out while three were still to go: a spread that stops
        // asking would hold six forever.
        assert!(
            spread
                .held()
                .all(|coord| coord.ring_distance(ChunkCoord(IVec2::X)) <= 1)
        );
    }

    #[test]
    fn a_view_zoomed_under_the_least_stop_is_planted_to_its_corners_and_back() {
        use crate::actor::camera::{MIN_ZOOM, PixelZoom};
        use crate::world::ring::tests::{WINDOWS, seen};
        use bevy::ecs::system::RunSystemOnce;
        use bevy::window::{PrimaryWindow, WindowResolution};

        let mut world = World::new();
        world.init_resource::<Spread<Thing>>();
        let window = world.spawn((Window::default(), PrimaryWindow)).id();
        world.insert_resource(PixelZoom::default());
        world.resource_mut::<PixelZoom>().level = MIN_ZOOM;
        for size in WINDOWS {
            let resolution = WindowResolution::new(size.x as u32, size.y as u32);
            world.get_mut::<Window>(window).unwrap().resolution = resolution;
            for (under, drawn) in [(1, 0.5), (2, 0.25)] {
                world.resource_mut::<PixelZoom>().under = under;
                world.run_system_once(widen::<Thing>).unwrap();
                let ring = world.resource::<Spread<Thing>>().ring();
                for chunk in seen(size, drawn) {
                    assert!(
                        ring.holds(ChunkCoord(IVec2::ZERO), chunk),
                        "{chunk:?} is bare: {size} at {drawn}"
                    );
                }
            }
        }

        let mut spread = world.remove_resource::<Spread<Thing>>().unwrap();
        let mut planning = Pending::<IVec2>::default();
        let centre = ChunkCoord(IVec2::ZERO);
        plant_at(&mut world, &mut spread, &mut planning, centre);
        for chunk in seen(WINDOWS[2], 0.25) {
            assert!(spread.held().any(|held| held == chunk), "{chunk:?} is bare");
        }

        world.insert_resource(spread);
        world.resource_mut::<PixelZoom>().under = 0;
        world.run_system_once(widen::<Thing>).unwrap();
        let mut spread = world.remove_resource::<Spread<Thing>>().unwrap();
        assert_eq!(spread.view, None, "still wide at a whole stop");
        for (_, dropped) in plant_at(&mut world, &mut spread, &mut planning, centre) {
            assert!(dropped <= DROPS, "{dropped} dropped at once");
        }
        assert!(spread.held().all(|coord| centre.ring_distance(coord) <= 1));
    }

    #[test]
    fn a_restream_throws_away_a_plan_still_in_flight() {
        let mut planning = Pending::<IVec2>::default();
        let coord = ChunkCoord(IVec2::new(2, 3));
        planning.start(coord, || IVec2::ZERO);
        planning.forget(coord);
        assert!(!planning.building(coord));
        assert!(planning.drain_now().is_empty());
    }

    #[derive(Resource, Default)]
    struct Filled(Vec<ChunkCoord>);

    fn fill(
        mut commands: Commands,
        mut spread: ResMut<Spread<Thing>>,
        mut restream: MessageReader<Restream>,
        mut filled: ResMut<Filled>,
    ) {
        spread.forget(&mut commands, &mut restream);
        spread.around(&mut commands, ChunkCoord(IVec2::ZERO), |_, coord, _| {
            filled.0.push(coord);
        });
    }
}
