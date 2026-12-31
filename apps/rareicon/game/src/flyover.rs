//! What the start menu stands over: the place play opens on, drifted over at
//! the hour it is while the player chooses, then glided down onto the player
//! once they have and the cover lifts. Streaming it is what lays that place
//! behind the menu, so choosing enters what is already built.
//!
//! It never writes the player or `CameraAnchor`: `iso::follow` reads it in
//! their place while it is up, and play takes the view back where it left it.

use bevy::prelude::*;

use crate::actor::camera::{CameraAnchor, MainCamera};
use crate::front::Way;
use crate::world::Watched;
use crate::world::chunk::TILE_SIZE;
use crate::world::ready::Uncovered;

/// Where the view is, while the menu's backdrop has it.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct Flyover {
    pub at: Vec2,
    home: Vec2,
    since: f32,
    glide: Option<Glide>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Glide {
    from: Vec2,
    through: f32,
}

/// The drift's reach round its home, in world units. Small, so what it looks
/// at never leaves the view: a lap of fourteen tiles round the spawn spent
/// most of its time over empty grass.
const REACH: Vec2 = Vec2::new(1.25 * TILE_SIZE as f32, 0.75 * TILE_SIZE as f32);

/// Seconds a lap takes. Slow enough to read a street by, never a pan.
const LAP: f32 = 120.0;

/// Where the view stands from what it looks at, so the subject sits right of
/// the middle, clear of the menu's panel. Equal steps along both axes are a
/// step straight across the screen (`iso::on_screen`).
const ASIDE: Vec2 = Vec2::splat(-2.75 * TILE_SIZE as f32);

/// Within this of the gate north of the spawn, the gate is what the menu
/// looks at: its ring, paving and cart, and the house past it. A spawn moved
/// further off (`RAREICON_SPAWN`) is looked at itself.
const NEAR_THE_GATE: f32 = 32.0 * TILE_SIZE as f32;

pub fn subject(spawn: Vec2) -> Vec2 {
    let gate = rareicon_world::gates::POSTS[0].stands;
    match spawn.distance(gate) <= NEAR_THE_GATE {
        true => gate,
        false => spawn,
    }
}

/// Seconds the view takes down onto the player.
pub const GLIDE: f32 = 1.6;

/// Further than this from where the view is, a player is cut to rather than
/// glided to: the ground between was never laid.
const GLIDES_WITHIN: f32 = 40.0 * TILE_SIZE as f32;

/// Where the drift is `seconds` in: a slow ellipse, wider across the screen.
pub fn drift(home: Vec2, seconds: f32) -> Vec2 {
    let turn = std::f32::consts::TAU * seconds / LAP;
    home + Vec2::new(turn.cos(), turn.sin()) * REACH
}

/// Eased both ends, so the glide neither lurches off nor lands with a bump.
pub fn ease(through: f32) -> f32 {
    let t = through.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Flyover {
    pub fn over(home: Vec2) -> Self {
        Flyover {
            at: drift(home, 0.0),
            home,
            since: 0.0,
            glide: None,
        }
    }

    pub fn gliding(&self) -> bool {
        self.glide.is_some()
    }

    /// One frame on: drifting, or `onto` the place play's view stands at.
    /// `true` once the glide has landed and the view is play's again.
    pub fn step(&mut self, dt: f32, landing: Option<Vec2>) -> bool {
        match (self.glide.as_mut(), landing) {
            (None, None) => {
                self.since += dt;
                self.at = drift(self.home, self.since);
                false
            }
            (None, Some(onto)) => {
                if onto.distance(self.at) > GLIDES_WITHIN {
                    return true;
                }
                self.glide = Some(Glide {
                    from: self.at,
                    through: 0.0,
                });
                false
            }
            (Some(glide), onto) => {
                glide.through += dt / GLIDE;
                let onto = onto.unwrap_or(self.at);
                self.at = glide.from.lerp(onto, ease(glide.through));
                glide.through >= 1.0
            }
        }
    }
}

pub struct FlyoverPlugin;

impl Plugin for FlyoverPlugin {
    fn build(&self, app: &mut App) {
        if crate::front::decided().is_some() {
            return;
        }
        let flyover = launch();
        app.insert_resource(flyover)
            .insert_resource(Watched(Some(flyover.at)))
            .add_systems(
                Update,
                (fly, quiet_the_play_view)
                    .chain()
                    .after(crate::GameSet::Movement)
                    .before(crate::GameSet::Camera),
            );
        crate::front::on_leaving(app, take_off);
        // The watch a hosted world raises on its first tick, worked out while
        // the player chooses rather than under the cover after.
        #[cfg(feature = "host")]
        bevy_tasker::spawn(async {
            rareicon_world::warm::watch();
        })
        .detach();
    }
}

fn launch() -> Flyover {
    Flyover::over(subject(crate::actor::player::spawn_at()) + ASIDE)
}

/// Over the place play opens on, as at launch: the menu stands where the next
/// way in arrives, not where the last one left.
fn take_off(mut commands: Commands) {
    let flyover = launch();
    commands.insert_resource(flyover);
    commands.insert_resource(Watched(Some(flyover.at)));
}

/// Glides once a way is chosen and the cover has lifted, onto where play's own
/// camera has already followed the player.
fn fly(
    time: Res<Time<Real>>,
    way: Res<State<Way>>,
    uncovered: Option<Res<Uncovered>>,
    anchor: Query<&CameraAnchor>,
    flyover: Option<ResMut<Flyover>>,
    mut watched: ResMut<Watched>,
    mut commands: Commands,
) {
    let Some(mut flyover) = flyover else {
        return;
    };
    let landing = (*way.get() != Way::Choosing && uncovered.is_some())
        .then(|| anchor.single().ok().map(|anchor| anchor.0))
        .flatten();
    if flyover.step(time.delta_secs(), landing) {
        info!("the view is play's");
        commands.remove_resource::<Flyover>();
        watched.set_if_neq(Watched(None));
        return;
    }
    if !flyover.gliding() {
        watched.set_if_neq(Watched(Some(flyover.at)));
    }
}

/// Play's interface is not drawn while the backdrop is up: it is given to
/// play's own camera, which draws nothing, and the menu and the options are
/// drawn by a camera of their own. Once the backdrop goes, the sky view draws it.
fn quiet_the_play_view(
    mut commands: Commands,
    flyover: Option<Res<Flyover>>,
    play: Query<(Entity, Has<IsDefaultUiCamera>), With<MainCamera>>,
    sky: Query<(Entity, Has<IsDefaultUiCamera>), With<crate::iso::SkyView>>,
) {
    let up = flyover.is_some();
    let drawn_by = |marked: bool, wanted: bool, camera: Entity, commands: &mut Commands| match (
        marked, wanted,
    ) {
        (false, true) => {
            commands.entity(camera).insert(IsDefaultUiCamera);
        }
        (true, false) => {
            commands.entity(camera).remove::<IsDefaultUiCamera>();
        }
        _ => {}
    };
    for (camera, marked) in &play {
        drawn_by(marked, up, camera, &mut commands);
    }
    for (camera, marked) in &sky {
        drawn_by(marked, !up, camera, &mut commands);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drift_stays_round_home_and_moves_slowly() {
        let home = Vec2::new(40.0, -12.0);
        let mut was = drift(home, 0.0);
        for frame in 1..=(LAP * 60.0) as u32 {
            let at = drift(home, frame as f32 / 60.0);
            assert!((at - home).abs().cmple(REACH + 0.01).all());
            assert!(
                at.distance(was) < 1.0,
                "a frame jumped {}",
                at.distance(was)
            );
            was = at;
        }
    }

    /// All the way round a lap, the gate stands right of the view's middle,
    /// where the menu's panel is not, and inside the view.
    #[test]
    fn the_gate_stays_in_view_and_clear_of_the_panel() {
        let gate = subject(Vec2::ZERO);
        assert_eq!(gate, rareicon_world::gates::POSTS[0].stands);
        for second in 0..LAP as u32 {
            let seen = crate::iso::on_screen(gate - drift(gate + ASIDE, second as f32));
            let tile = TILE_SIZE as f32;
            assert!(seen.x > 1.5 * tile, "under the panel at {second}s");
            assert!(seen.length() < 6.0 * tile, "out of view at {second}s");
        }
    }

    #[test]
    fn a_spawn_moved_far_off_is_looked_at_itself() {
        let far = Vec2::new(4000.0, -2500.0);
        assert_eq!(subject(far), far);
    }

    #[test]
    fn the_glide_lands_on_play_s_view_and_hands_it_back() {
        let mut flyover = Flyover::over(Vec2::ZERO);
        flyover.step(5.0, None);
        let onto = Vec2::new(20.0, 30.0);
        assert!(!flyover.step(1.0 / 60.0, Some(onto)));
        let mut frames = 0;
        while !flyover.step(1.0 / 60.0, Some(onto)) {
            frames += 1;
            assert!(frames < 200, "the glide never landed");
        }
        assert!(flyover.at.distance(onto) < 0.01);
        assert!(frames as f32 / 60.0 >= GLIDE * 0.9);
    }

    #[test]
    fn a_player_far_off_is_cut_to() {
        let mut flyover = Flyover::over(Vec2::ZERO);
        assert!(flyover.step(1.0 / 60.0, Some(Vec2::splat(GLIDES_WITHIN * 2.0))));
    }

    fn menu() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .insert_state(Way::Choosing)
            .init_resource::<Watched>()
            .insert_resource(Flyover::over(Vec2::ZERO))
            .add_systems(Update, (fly, quiet_the_play_view).chain());
        app
    }

    /// The flyover is the view's alone: the player's place and play's camera
    /// are where play left them, however long the menu is up.
    #[test]
    fn the_flyover_never_moves_the_player_or_play_s_camera() {
        let mut app = menu();
        let anchor = app
            .world_mut()
            .spawn((
                MainCamera,
                Camera::default(),
                CameraAnchor(Vec2::new(3.0, 4.0)),
            ))
            .id();
        let player = app
            .world_mut()
            .spawn((
                crate::actor::player::Player,
                Transform::from_xyz(7.0, 8.0, 0.0),
            ))
            .id();
        for _ in 0..30 {
            app.update();
        }
        let world = app.world();
        assert_eq!(
            world.get::<CameraAnchor>(anchor).unwrap().0,
            Vec2::new(3.0, 4.0)
        );
        assert_eq!(
            world.get::<Transform>(player).unwrap().translation,
            Vec3::new(7.0, 8.0, 0.0)
        );
        assert!(world.get::<IsDefaultUiCamera>(anchor).is_some());
        assert!(world.resource::<Watched>().0.is_some());
    }

    #[test]
    fn choosing_alone_does_not_land_before_the_cover_lifts() {
        let mut app = menu();
        app.world_mut()
            .spawn((MainCamera, Camera::default(), CameraAnchor(Vec2::ZERO)));
        app.world_mut()
            .resource_mut::<NextState<Way>>()
            .set(Way::Alone);
        for _ in 0..10 {
            app.update();
        }
        assert!(!app.world().resource::<Flyover>().gliding());

        app.insert_resource(Uncovered);
        app.update();
        assert!(app.world().resource::<Flyover>().gliding());
    }
}
