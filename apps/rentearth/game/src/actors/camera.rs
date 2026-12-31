//! An orbit that turns freely about up and tilts from looking straight up at
//! the sky to straight down, kept above the ground.

use avian3d::prelude::{Collider, ColliderOf, ShapeCastConfig, SpatialQuery, SpatialQueryFilter};
use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::PerspectiveProjection;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;

use crate::world::anchor::{Carried, CarryApp, Rebased};

/// Down from level, where the camera starts, and how far it may tilt: short
/// of straight up or down, where its turn about up would flip.
const PITCH: f32 = 30.0_f32.to_radians();
const LOWEST: f32 = -89.0_f32.to_radians();
const HIGHEST: f32 = 89.0_f32.to_radians();
/// How far above the ground the camera keeps, and above the still sea.
const CLEAR: f32 = 0.6;
const SWELL_CLEAR: f32 = 1.2;

/// How far this side of a wall the camera is kept, and how near what it
/// follows a wall may push it.
/// Metres the eye stands to the right of and over what it follows with a
/// weapon aimed, and the share of its distance it comes in by.
const BESIDE: f32 = 0.65;
const OVER: f32 = 0.45;
const CLOSER: f32 = 0.35;
const OFF_WALLS: f32 = 0.4;
const CLOSEST_IN: f32 = 0.8;
/// The arm's pivot over what the orbit keeps in the middle: about the head,
/// so a cabin is seen over it. It does not move with the arm: raised as the
/// walls brought the eye in, it found room, went back out and came in again.
const PIVOT_UP: f32 = 0.5;
/// Within this the eye looks from the player's own eyes, the player put
/// away, and out past it again by this much they are drawn again.
const OWN_EYES: f32 = 0.6;
const OWN_EYES_OUT: f32 = 0.3;
/// The ball swept back from the pivot to find what stands between: as wide
/// as the near edge of the view, which a thin ray let graze a wall's corner
/// and look inside it.
const LENS: f32 = 0.3;
/// Metres round a ship's chasing eye kept clear of walls, swept back from
/// the ship to find what stands between.
const CHASE_LENS: f32 = 1.5;
/// How the arm's length follows what the walls leave it, as rates: in fast
/// but not at once, then held this many seconds once the way is clear before
/// going back out slowly. Snapped in and let out at once, a pillar or a door
/// frame seen past and not, frame by frame, pumped it in and out.
const ARM_IN: f32 = 22.0;
const ARM_HOLD: f32 = 0.4;
const ARM_OUT: f32 = 2.0;
/// Room kept behind the head under a low ceiling, the flatter tilts tried
/// for it, and how fast the eye comes down to one.
const ROOM: f32 = 2.0;
const DIP_STEPS: usize = 4;
const DIP_IN: f32 = 8.0;
/// The lens, and how wide it opens as the walls bring the eye in, eased at
/// this rate, so a cabin shows more than the follower's back; past about
/// 40° a hull beside the eye bulges.
const FOV: f32 = 30.0_f32.to_radians();
const FOV_CLOSE: f32 = 42.0_f32.to_radians();
const FOV_RATE: f32 = 3.0;
/// Metres what is followed may jump in a frame before the arm starts again
/// rather than easing after it.
const JUMPED: f32 = 8.0;

const NEAREST: f32 = 4.0;
const FARTHEST: f32 = 40.0;
/// Where the camera starts: at 16 m a figure's face was 19 pixels on a 1080p
/// screen and could not be read; at 10 m it is 30.
const START: f32 = 10.0;
const PIXELS_A_LINE: f32 = 40.0;

pub struct OrbitPlugin;

impl Plugin for OrbitPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Orbit {
            yaw: 0.0,
            pitch: PITCH,
            distance: START,
            focus: Vec3::ZERO,
            reach: ON_FOOT,
            frame: None,
        })
        .init_resource::<Sway>()
        .carry_resource::<Orbit>()
        .add_message::<Frame>()
        .add_systems(Startup, spawn)
        .add_systems(
            PostUpdate,
            (steer, follow, place)
                .chain()
                .in_set(crate::base::Phase::Orbit),
        )
        .add_systems(
            PostUpdate,
            framed
                .after(crate::base::Phase::Chase)
                .before(crate::base::Phase::Orbit),
        );
    }
}

impl Carried for Orbit {
    fn carry(&mut self, by: &Rebased) {
        self.focus.carry(by);
        self.yaw += by.yaw();
    }
}

/// A framing asked of the orbit from outside the camera: each field given
/// replaces the orbit's, and `tilt` is added to its pitch.
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct Frame {
    pub yaw: Option<f32>,
    pub pitch: Option<f32>,
    pub distance: Option<f32>,
    pub reach: Option<Vec2>,
    pub tilt: f32,
}

fn framed(mut frames: MessageReader<Frame>, mut orbit: ResMut<Orbit>) {
    for frame in frames.read() {
        orbit.yaw = frame.yaw.unwrap_or(orbit.yaw);
        orbit.pitch = frame.pitch.unwrap_or(orbit.pitch) + frame.tilt;
        orbit.distance = frame.distance.unwrap_or(orbit.distance);
        orbit.reach = frame.reach.unwrap_or(orbit.reach);
    }
}

#[derive(Resource)]
pub struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub focus: Vec3,
    /// How near and far a scroll may bring it: a figure's, or a flown
    /// ship's by its size.
    pub reach: Vec2,
    /// A ship turned on all its axes: the yaw and pitch are from it, not
    /// from the world.
    pub frame: Option<Quat>,
}

/// A figure's reach of the orbit.
pub const ON_FOOT: Vec2 = Vec2::new(NEAREST, FARTHEST);

/// How the ship it chases moves the eye: radians its lens opens past its
/// own, of its distance how far it falls behind, and radians it is shaken by.
#[derive(Resource, Clone, Copy, Default, Debug, PartialEq)]
pub struct Sway {
    pub widen: f32,
    pub back: f32,
    pub shake: f32,
}

impl Sway {
    /// The shake's turn `t` seconds in: none at all when it is still.
    pub fn turn(&self, t: f32) -> Quat {
        if self.shake <= 0.0 {
            return Quat::IDENTITY;
        }
        // Beats that do not fall in step, slower than a frame.
        let beat = |a: f32, b: f32| ((t * a).sin() + (t * b).sin()) * 0.5;
        Quat::from_euler(
            EulerRot::YXZ,
            beat(41.0, 67.3) * self.shake,
            beat(53.7, 78.1) * self.shake,
            beat(29.3, 47.9) * self.shake * 0.6,
        )
    }
}

/// The eye is stood elsewhere for a shot: the orbit leaves its lens and the
/// player as they are.
#[derive(Resource)]
pub struct Fixed;

/// The eye is a scene's to stand, for as long as this is in.
#[derive(Resource)]
pub struct Cinematic;

/// How high over what is followed the orbit looks, when not a figure's
/// metre: a ship stands at its soles.
#[derive(Component)]
pub struct LookedAt(pub f32);

/// What the orbit keeps in the middle.
#[derive(Component)]
pub struct Followed;

#[derive(Component)]
pub struct Eye;

fn spawn(mut commands: Commands) {
    // Shadows fade their LODs by distance from this eye, not from the
    // visor's camera at the origin, which Bevy would otherwise pick.
    let mut eye = commands.spawn((
        Eye,
        bevy::camera::ShadowLodOrigin,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: FOV,
            ..default()
        }),
    ));
    // Deferred, as meshlets need every opaque surface to be: the G-buffer is
    // written once and lit once a pixel, however many lights. Temporal
    // antialiasing jitters the frame by a fraction of a pixel and blends it
    // with the ones before, so hair cards' fine strands and every edge
    // resolve instead of crawling; deferred and TAA both want MSAA off.
    // Shadows are sampled a little differently each frame for TAA to average:
    // hard-filtered, their edges flickered across the face.
    eye.insert((
        Msaa::Off,
        bevy::core_pipeline::prepass::DeferredPrepass,
        TemporalAntiAliasing::default(),
        bevy::light::ShadowFilteringMethod::Temporal,
        // What a jet's heat bends is read through this.
        bevy::pbr::ScreenSpaceTransmission::default(),
    ));
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn steer(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut orbit: ResMut<Orbit>,
    pilots: Query<(), With<crate::craft::ship::Aboard>>,
    (map, mouse_flight, sighting): (
        Option<Res<crate::world::map::MapView>>,
        Option<Res<crate::craft::ship::MouseFlight>>,
        Option<Res<crate::actors::people::Sighting>>,
    ),
) {
    // With the map up the mouse turns the map.
    if map.is_some_and(|map| map.open) {
        return;
    }
    let mut turn = 0.0;
    // Flying, Q and E slide the ship and the chase turns the camera.
    // Nor with Ctrl held, when they roll the player aside.
    if pilots.is_empty() && !keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) {
        if keys.pressed(KeyCode::KeyQ) {
            turn += 1.0;
        }
        if keys.pressed(KeyCode::KeyE) {
            turn -= 1.0;
        }
    }
    orbit.yaw += turn * 1.6 * time.delta_secs();
    // Flown by the mouse, its motion aims the ship (`ship::aim`).
    let flying = mouse_flight.is_some_and(|m| m.0);
    // With a weapon in hand the left button fires; aiming, the mouse turns
    // the eye with no button held.
    let sighting = sighting.map(|s| *s).unwrap_or_default();
    let dragged = match sighting.armed && pilots.is_empty() {
        true => sighting.aiming || buttons.pressed(MouseButton::Right),
        false => buttons.any_pressed([MouseButton::Left, MouseButton::Right]),
    };
    if !flying && dragged {
        orbit.yaw -= motion.delta.x * 0.006;
        orbit.pitch = (orbit.pitch + motion.delta.y * 0.004).clamp(LOWEST, HIGHEST);
    }
    // A trackpad scrolls in pixels, tens to a gesture: taken as lines, one swipe
    // throws the zoom from one clamp to the other.
    let lines = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta,
        MouseScrollUnit::Pixel => scroll.delta / PIXELS_A_LINE,
    };
    orbit.yaw -= lines.x * 0.08;
    // Clamped only on a scroll, so a shot may stand further off than play.
    if lines.y != 0.0 {
        orbit.distance =
            (orbit.distance * (-lines.y * 0.1).exp()).clamp(orbit.reach.x, orbit.reach.y);
    }
}

/// How fast the camera catches up with what it follows, as a rate of
/// closing the gap: locked to it, every start, stop and turn jerked the view.
const CATCH_UP: f32 = 9.0;

#[allow(clippy::type_complexity)]
fn follow(
    time: Res<Time>,
    mut orbit: ResMut<Orbit>,
    followed: Query<(&Transform, Option<&LookedAt>, Has<crate::craft::ship::Ship>), With<Followed>>,
    mut placed: Local<bool>,
    mut was: Local<Option<Vec3>>,
    mut moved: MessageReader<Rebased>,
    borne: Option<Res<crate::craft::launch::Borne>>,
) {
    for by in moved.read() {
        was.carry(by);
    }
    let Ok((at, looked, ship)) = followed.single() else {
        *was = None;
        return;
    };
    // `RENTEARTH_LIFT=<m>` looks that much higher on what it follows, for a
    // shot of a face.
    static LIFT: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    let lift = *LIFT.get_or_init(|| {
        crate::base::dev::get("RENTEARTH_LIFT")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0)
    });
    let target = at.translation + Vec3::Y * (looked.map_or(1.0, |l| l.0) + lift);
    // The first frame goes straight there rather than sweeping in from the
    // world's origin.
    let blend = match *placed {
        true => 1.0 - (-CATCH_UP * time.delta_secs()).exp(),
        false => 1.0,
    };
    // A ship is carried by its own motion and eased only for what is left:
    // eased alone, the focus trailed it by its speed over CATCH_UP, 70 m at
    // cruise, by more or less as each frame ran long or short.
    if ship && let Some(was) = *was {
        orbit.focus += target - was;
    }
    // Afoot aboard a flown ship, it is borne as they are.
    if let Some(by) = borne.and_then(|borne| borne.0).filter(|_| !ship) {
        orbit.focus = by.transform_point3(orbit.focus);
    }
    *was = Some(target);
    orbit.focus = orbit.focus.lerp(target, blend);
    *placed = true;
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn place(
    orbit: Res<Orbit>,
    solids: Option<SpatialQuery>,
    bodies: Query<&ColliderOf>,
    followed: Query<(Entity, Has<crate::craft::ship::Ship>), With<Followed>>,
    mut eye: Query<(&mut Transform, &mut Projection), With<Eye>>,
    mut player: Query<
        (Entity, &mut Visibility, Has<crate::craft::ship::Aboard>),
        With<crate::actors::people::Player>,
    >,
    time: Res<Time>,
    sighting: Option<Res<crate::actors::people::Sighting>>,
    mut arm: Local<Arm>,
    (fixed, cinematic, sway): (
        Option<Res<Fixed>>,
        Option<Res<Cinematic>>,
        Option<Res<Sway>>,
    ),
    mut moved: MessageReader<Rebased>,
) {
    for by in moved.read() {
        arm.pivot.carry(by);
    }
    let Ok((mut transform, mut lens)) = eye.single_mut() else {
        return;
    };
    let dt = time.delta_secs();
    let ease = |rate: f32| 1.0 - (-rate * dt).exp();
    let yawed = Quat::from_rotation_y(orbit.yaw);
    // With a weapon in hand the eye stands to the right of what it follows
    // and over its shoulder, and nearer with the sights up: looked at from
    // straight behind, the sight in the middle of the screen lay on the
    // holder's own back.
    let sighting = sighting.map(|s| *s).unwrap_or_default();
    let wanted = match (sighting.armed, sighting.aiming) {
        (_, true) => 1.0,
        (true, false) => 0.6,
        _ => 0.0,
    };
    arm.shouldered += (wanted - arm.shouldered) * ease(10.0);
    let pivot = orbit.focus
        + Vec3::Y
            * if followed.single().is_ok_and(|(_, ship)| ship) {
                0.0
            } else {
                PIVOT_UP
            }
        + (yawed * Vec3::X * BESIDE + Vec3::Y * OVER) * arm.shouldered;
    let nearer = 1.0 - CLOSER * ((arm.shouldered - 0.6) / 0.4).clamp(0.0, 1.0);
    let (own, ship) = followed
        .single()
        .map_or((None, false), |(e, ship)| (Some(e), ship));
    let theirs = |solid: Entity| bodies.get(solid).is_ok_and(|of| Some(of.body) != own);
    // Under a low ceiling the eye comes down level with the head rather than
    // in to it, where the player was put away and drawn again as it bumped.
    let dip = match &solids {
        Some(solids) if !ship && orbit.pitch > 0.0 && orbit.distance <= orbit.reach.y => {
            let room = orbit.distance.min(ROOM);
            let clear = |pitch: f32| {
                let way = Quat::from_euler(EulerRot::YXZ, orbit.yaw, -pitch, 0.0) * Dir3::Z;
                solids
                    .cast_shape_predicate(
                        &Collider::sphere(LENS),
                        pivot,
                        Quat::IDENTITY,
                        way,
                        &ShapeCastConfig {
                            max_distance: room + OFF_WALLS,
                            target_distance: 0.0,
                            compute_contact_on_penetration: false,
                            ignore_origin_penetration: true,
                        },
                        &SpatialQueryFilter::from_mask(crate::places::solid::Layer::Prop),
                        &theirs,
                    )
                    .is_none()
            };
            match clear(orbit.pitch) {
                true => 0.0,
                false => (1..=DIP_STEPS)
                    .map(|k| orbit.pitch * (1.0 - k as f32 / DIP_STEPS as f32))
                    .find(|&pitch| clear(pitch))
                    .map_or(orbit.pitch, |pitch| orbit.pitch - pitch),
            }
        }
        _ => 0.0,
    };
    arm.dip += (dip - arm.dip)
        * match dip > arm.dip {
            true => ease(DIP_IN),
            false => ease(ARM_OUT),
        };
    let looked = Quat::from_euler(EulerRot::YXZ, orbit.yaw, -(orbit.pitch - arm.dip), 0.0);
    let turned = orbit.frame.map_or(looked, |frame| frame * looked);
    let sway = sway
        .filter(|_| ship)
        .map_or_else(Sway::default, |sway| *sway);
    let back = turned * Vec3::Z;
    // A shot may stand as far off as it likes, past the reach a scroll is
    // held to; a jump (a teleport, a ship boarded) starts the arm again.
    let fresh = arm.pivot.is_none_or(|was| was.distance(pivot) > JUMPED) || arm.own != own;
    arm.pivot = Some(pivot);
    arm.own = own;
    let mut distance = orbit.distance * (1.0 + sway.back);
    let ball = if ship { CHASE_LENS } else { LENS };
    if let (Some(solids), true, Ok(back_way)) =
        (&solids, ship || distance <= orbit.reach.y, Dir3::new(back))
    {
        // Brought in to this side of whatever solid stands between it and
        // what it follows: among the city's walls it stood inside them and
        // looked out through their backs. What it follows is itself solid, a
        // ship, and is looked through.
        let free = solids
            .cast_shape_predicate(
                &Collider::sphere(ball),
                pivot,
                Quat::IDENTITY,
                back_way,
                &ShapeCastConfig {
                    max_distance: distance + OFF_WALLS,
                    target_distance: 0.0,
                    compute_contact_on_penetration: false,
                    ignore_origin_penetration: true,
                },
                &SpatialQueryFilter::from_mask(crate::places::solid::Layer::Prop),
                &theirs,
            )
            .map_or(distance, |hit| match ship {
                true => hit.distance.min(distance),
                false => (hit.distance - OFF_WALLS + LENS).clamp(0.0, distance),
            });
        let now = match (fresh, arm.length) {
            (true, _) | (_, None) => {
                arm.held = 0.0;
                free
            }
            // A ship's chase comes in at once: eased, it looked into a
            // tower's rooms as it swept through the wall.
            (false, Some(was)) if free < was => {
                arm.held = ARM_HOLD;
                match ship {
                    true => free,
                    false => was + (free - was) * ease(ARM_IN),
                }
            }
            (false, Some(was)) => {
                arm.held = (arm.held - dt).max(0.0);
                match arm.held > 0.0 {
                    true => was,
                    false => was + (free - was) * ease(ARM_OUT),
                }
            }
        };
        arm.length = Some(now);
        distance = now;
    } else {
        arm.length = None;
    }
    let mut at = pivot + back * distance * nearer;
    // Tilted up, or level with a hill behind, the orbit would put the camera
    // underground; it stays on the ground's surface at the same tilt, so
    // tilting up from there looks up at the sky.
    // Nor under the sea, which draws nothing from beneath yet; past the
    // swell's height, so a crest does not wash over the lens.
    at.y = at.y.max(crate::world::terrain::height(at.x, at.z) + CLEAR);
    if crate::world::planet::now().land.sea {
        at.y = at.y.max(crate::world::terrain::SEA + SWELL_CLEAR);
    }
    let shaken = match crate::ui::still() {
        true => turned,
        false => turned * sway.turn(time.elapsed_secs_wrapped()),
    };
    transform.set_if_neq(Transform::from_translation(at).with_rotation(shaken));
    if fixed.is_some() || cinematic.is_some() {
        return;
    }
    let own_eyes = match arm.put_away {
        true => arm.length.is_some_and(|k| k < OWN_EYES + OWN_EYES_OUT),
        false => arm.length.is_some_and(|k| k < OWN_EYES),
    };
    if let Ok((who, mut seen, aboard)) = player.single_mut()
        && own == Some(who)
        && !aboard
    {
        if own_eyes != arm.put_away {
            *seen = if own_eyes {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            arm.put_away = own_eyes;
        }
    } else {
        arm.put_away = false;
    }
    let cut = match ship {
        true => 0.0,
        false => 1.0 - (distance / orbit.distance.max(CLOSEST_IN)).clamp(0.0, 1.0),
    };
    let fov = FOV + (FOV_CLOSE - FOV) * cut + sway.widen;
    if let Projection::Perspective(lens) = &mut *lens {
        let eased = lens.fov + (fov - lens.fov) * ease(FOV_RATE);
        if (lens.fov - eased).abs() > 1e-5 {
            lens.fov = eased;
        }
    }
}

/// The arm between the pivot and the eye, as it was last frame: its length,
/// seconds it is held before going back out, the pivot and whose it was,
/// how far over the shoulder it is, and whether the player is put away.
#[derive(Default)]
struct Arm {
    length: Option<f32>,
    held: f32,
    pivot: Option<Vec3>,
    own: Option<Entity>,
    shouldered: f32,
    put_away: bool,
    dip: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eye_shakes_only_when_it_is_shaken_and_never_past_its_most() {
        assert_eq!(Sway::default().turn(3.7), Quat::IDENTITY);
        let shaken = Sway {
            shake: 0.05,
            ..default()
        };
        for k in 0..200 {
            let turn = shaken.turn(k as f32 * 0.013).angle_between(Quat::IDENTITY);
            assert!(turn <= 0.05 * 1.6, "{turn}");
        }
    }

    #[test]
    fn a_frame_sets_what_it_gives_and_tilts_by_the_rest() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Frame>()
            .insert_resource(Orbit {
                yaw: 1.0,
                pitch: 0.5,
                distance: 10.0,
                focus: Vec3::ZERO,
                reach: ON_FOOT,
                frame: None,
            })
            .add_systems(Update, framed);
        app.world_mut().write_message(Frame {
            yaw: Some(2.0),
            distance: Some(30.0),
            ..default()
        });
        app.world_mut().write_message(Frame {
            tilt: -0.1,
            ..default()
        });
        app.update();
        let orbit = app.world().resource::<Orbit>();
        assert_eq!(
            (orbit.yaw, orbit.distance, orbit.reach),
            (2.0, 30.0, ON_FOOT)
        );
        assert!((orbit.pitch - 0.4).abs() < 1e-6);
    }
}
