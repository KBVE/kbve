//! When the world is worth uncovering: the frames resume long before the
//! ground is down. `first_frame` in `play.astro` decides whether the renderer
//! works, and this whether there is anything to see; a page never told
//! uncovers on its own deadline.

use bevy::prelude::*;

use crate::iso::{GroundBuilding, GroundLaid};
use crate::world::LOAD_RADIUS;

/// Frames drawn with a full ring before the page is told.
///
/// Not none: the frame the last chunk lands on is the frame its ground is
/// spawned on, and what they cost -- the texture upload, and compiling the
/// pipeline each material is first drawn with -- falls on the frames after it.
/// Telling the page on the landing frame uncovers the screen onto precisely
/// that work, which is the stall this is here to hide.
const WARM: u32 = 3;

/// How close to full the ring has to be.
///
/// `stream_chunks` asks for every coordinate in the square, so this is the
/// count the ground is laid for.
fn ring() -> usize {
    let side = (LOAD_RADIUS * 2 + 1) as usize;
    side * side
}

#[derive(Resource, Default)]
struct Settling {
    /// Frames the ring has been full for, reset by any chunk still to come.
    warmed: u32,
    told: bool,
}

/// Present once the cover has lifted and the player is playing.
#[derive(Resource)]
pub struct Uncovered;

/// How much of what the cover waits on holds, for the start menu to say while
/// it is up: the world is made ready behind it rather than after it.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preparing {
    pub held: usize,
    pub of: usize,
}

impl Preparing {
    pub fn ready(&self) -> bool {
        self.of > 0 && self.held == self.of
    }
}

pub struct ReadyPlugin;

impl Plugin for ReadyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Settling>()
            .init_resource::<Preparing>()
            // After `Streaming`, so a frame that completes the ring is counted
            // on the frame it completes it rather than the one after.
            .add_systems(Update, uncover.after(crate::GameSet::Streaming));
        crate::front::on_leaving(app, cover);
    }
}

/// The next way in waits on its own player, as the first did.
fn cover(mut settling: ResMut<Settling>, mut commands: Commands) {
    *settling = Settling::default();
    commands.remove_resource::<Uncovered>();
}

fn uncover(
    mut commands: Commands,
    laid: Res<GroundLaid>,
    building: Res<GroundBuilding>,
    mut settling: ResMut<Settling>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
    rehearsals: Query<Entity, With<crate::rehearse::Rehearsal>>,
    way: Option<Res<State<crate::front::Way>>>,
    arrived: Query<(), With<crate::actor::player::Player>>,
    wet: Option<Res<crate::world::water::Wet>>,
    mut preparing: ResMut<Preparing>,
    mut said: Local<[bool; 8]>,
) {
    if settling.told {
        return;
    }
    let way = way.map(|way| *way.get());
    let museum = way == Some(crate::front::Way::Museum);

    // Both, because they fail at different ends: the ring is short while chunks
    // are still being asked for, and `in_flight` is non-zero while the ones
    // asked for are still being built.
    let held = [
        (
            "the ground's ring is asked for",
            museum || laid.0.len() >= ring(),
        ),
        (
            "the ground asked for is built",
            museum || building.in_flight() == 0,
        ),
        (
            "every material is rehearsed",
            rehearsing.is_none_or(|rehearsing| rehearsing.done()),
        ),
        (
            "the routes are worked out",
            rareicon_world::warm::ROUTES.settled(),
        ),
        (
            "the watch is worked out",
            // Only a hosted world raises it; a realm's server already has.
            way != Some(crate::front::Way::Alone) || rareicon_world::warm::WATCH.settled(),
        ),
        // The two the start menu answers, after the world's own, then the water
        // surveyed round the body.
        (
            "a way to play is chosen",
            way != Some(crate::front::Way::Choosing),
        ),
        (
            "the player has arrived",
            !waits_for_a_body(crate::front::decided()) || museum || !arrived.is_empty(),
        ),
        (
            "the water's ring is surveyed",
            museum || arrived.is_empty() || wet.is_none_or(|wet| wet.ringed()),
        ),
    ];
    let world = &held[..held.len() - 3];
    preparing.set_if_neq(Preparing {
        held: world.iter().filter(|(_, holds)| *holds).count(),
        of: world.len(),
    });
    // Each said once, the first frame it holds: what a slow cover waited on
    // last is the one said last before it lifts.
    for ((what, holds), said) in held.iter().zip(said.iter_mut()) {
        if *holds && !*said {
            *said = true;
            info!("under the cover: {what}");
        }
    }
    if held.iter().any(|(_, holds)| !holds) {
        settling.warmed = 0;
        return;
    }

    settling.warmed += 1;
    if settling.warmed <= WARM {
        return;
    }

    settling.told = true;
    info!("the cover lifts");
    commands.insert_resource(Uncovered);
    for rehearsal in &rehearsals {
        commands.entity(rehearsal).despawn();
    }
    tell_the_page();
}

/// Only a run that raised the menu waits for its body: the view lands on it
/// as the cover lifts. A decided run, which is every browser's, lifts as it
/// always did, so a body lost on the way in cannot hold the cover forever.
fn waits_for_a_body(decided: Option<crate::front::Way>) -> bool {
    decided.is_none()
}

/// What `play.astro` waits on.
#[cfg(target_arch = "wasm32")]
fn tell_the_page() {
    crate::page::tell("ready");
}

#[cfg(not(target_arch = "wasm32"))]
fn tell_the_page() {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::ChunkCoord;

    use bevy::ecs::system::RunSystemOnce;

    fn world_with(chunks: usize) -> App {
        let mut app = App::new();
        app.init_resource::<Settling>()
            .init_resource::<GroundBuilding>()
            .init_resource::<GroundLaid>()
            .init_resource::<Preparing>();
        app.world_mut().spawn(crate::actor::player::Player);
        for n in 0..chunks {
            app.world_mut()
                .resource_mut::<GroundLaid>()
                .0
                .insert(ChunkCoord(IVec2::new(n as i32, 0)), Vec::new());
        }
        app
    }

    fn run(app: &mut App) {
        app.world_mut().run_system_once(uncover).expect("ran");
    }

    #[test]
    fn a_short_ring_is_not_worth_uncovering() {
        let mut app = world_with(ring() - 1);
        for _ in 0..WARM + 4 {
            run(&mut app);
        }
        assert!(
            !app.world().resource::<Settling>().told,
            "the page was told about a world with a hole in it"
        );
    }

    /// The world is made ready behind the menu and says so, and the cover
    /// still lifts only on a way chosen and a body arrived.
    #[test]
    fn a_world_ready_under_the_menu_waits_for_a_way_and_a_body() {
        let mut app = world_with(ring());
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(crate::front::Way::Choosing);
        let players: Vec<Entity> = app
            .world_mut()
            .query_filtered::<Entity, With<crate::actor::player::Player>>()
            .iter(app.world())
            .collect();
        for player in players {
            app.world_mut().despawn(player);
        }
        for _ in 0..WARM + 4 {
            run(&mut app);
        }
        assert!(app.world().resource::<Preparing>().ready());
        assert!(
            !app.world().resource::<Settling>().told,
            "lifted on the menu"
        );

        app.world_mut()
            .resource_mut::<NextState<crate::front::Way>>()
            .set(crate::front::Way::Realm);
        app.world_mut()
            .run_schedule(bevy::state::state::StateTransition);
        for _ in 0..WARM + 4 {
            run(&mut app);
        }
        assert!(
            !app.world().resource::<Settling>().told,
            "lifted before a body"
        );

        app.world_mut().spawn(crate::actor::player::Player);
        for _ in 0..WARM + 1 {
            run(&mut app);
        }
        assert!(app.world().resource::<Settling>().told);
    }

    #[test]
    fn water_still_being_surveyed_holds_the_cover() {
        let mut app = world_with(ring());
        app.init_resource::<crate::world::water::Wet>();
        for _ in 0..WARM + 4 {
            run(&mut app);
        }
        assert!(
            !app.world().resource::<Settling>().told,
            "uncovered onto a ring with no water surveyed"
        );
    }

    #[test]
    fn a_run_the_page_decided_never_waits_for_a_body() {
        assert!(!waits_for_a_body(Some(crate::front::Way::Alone)));
        assert!(!waits_for_a_body(Some(crate::front::Way::Realm)));
        assert!(waits_for_a_body(None));
    }

    #[test]
    fn a_full_ring_is_told_only_after_it_has_been_drawn() {
        let mut app = world_with(ring());

        for frame in 1..=WARM {
            run(&mut app);
            assert!(
                !app.world().resource::<Settling>().told,
                "told on frame {frame}, before the ground had been drawn"
            );
        }

        run(&mut app);
        assert!(
            app.world().resource::<Settling>().told,
            "a full ring drawn {WARM} times over never uncovered the screen"
        );
    }

    /// A chunk arriving mid-warm is the player having walked, and the frames
    /// counted so far were of a world that is short again.
    #[test]
    fn a_chunk_still_to_come_starts_the_warm_over() {
        let mut app = world_with(ring());
        run(&mut app);

        app.world_mut()
            .resource_mut::<GroundLaid>()
            .0
            .remove(&ChunkCoord(IVec2::new(0, 0)));
        run(&mut app);
        assert_eq!(app.world().resource::<Settling>().warmed, 0);

        app.world_mut()
            .resource_mut::<GroundLaid>()
            .0
            .insert(ChunkCoord(IVec2::new(0, 0)), Vec::new());
        for _ in 0..WARM {
            run(&mut app);
        }
        assert!(
            !app.world().resource::<Settling>().told,
            "the warm carried over the gap instead of starting again"
        );
    }
}
