//! Firing the weapon a figure holds. The left button fires, aimed or from
//! the hip: where the eye looks, closely with the sights up and loosely
//! without. A shot is a line from the muzzle, drawn for an instant, that
//! stops at the first prop, ground or drone in its way.

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

use crate::actors::camera::{Eye, Frame};
use crate::actors::figure::Figure;
use crate::actors::model::Weapon;
use crate::actors::people::Player;
use crate::actors::vitals::Vitals;
use crate::combat::hostile::{Shootable, Struck};
use crate::places::solid::Layer;
use crate::world::terrain::height;

/// Seconds from one shot to the next: a bolt worked by hand.
const BETWEEN: f32 = 0.45;
/// Metres a shot carries.
const RANGE: f32 = 800.0;
/// Radians a shot may stray from where the eye looks, aimed and not.
const AIMED: f32 = 0.002;
const FROM_THE_HIP: f32 = 0.045;
const DAMAGE: f32 = 45.0;
/// Metres a strike with the weapon reaches, radians either side of the way
/// the figure faces it reaches round, and what it takes off.
const REACH: f32 = 1.8;
const SWEEP: f32 = 0.87;
const BASH_DAMAGE: f32 = 30.0;
/// Radians the muzzle climbs with a shot, which the eye goes with.
const KICK: f32 = 0.012;
/// Seconds a shot's line, its flash and its strike are drawn for.
const DRAWN: f32 = 0.07;
/// The sight, in pixels: its dot, a tick's length, and how far the ticks
/// stand off the dot aimed and from the hip.
const DOT: f32 = 3.0;
const TICK: f32 = 9.0;
const CLOSED: f32 = 5.0;
const OPEN: f32 = 22.0;

pub mod smoke;

pub struct RiflePlugin;

impl Plugin for RiflePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(smoke::SmokePlugin)
            .add_systems(Startup, look)
            .add_systems(PostStartup, sight)
            .add_systems(
                Update,
                (fire, bash, fade, show_sight).run_if(crate::base::state::world_runs),
            );
    }
}

#[derive(Resource)]
pub struct Look {
    line: Handle<Mesh>,
    burst: Handle<Mesh>,
    glow: Handle<StandardMaterial>,
}

/// Drawn for an instant: seconds left of it.
#[derive(Component)]
struct Brief(f32);

/// The sight in the middle of the screen, and one of its four ticks, by
/// the way it lies from the middle.
#[derive(Component)]
struct Sight;
#[derive(Component)]
struct Tick(Vec2);
/// Under the sight: the rounds left of the magazine.
#[derive(Component)]
struct Rounds;

fn look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(Look {
        line: meshes.add(Cuboid::new(0.015, 0.015, 1.0)),
        burst: meshes.add(Sphere::new(0.5)),
        glow: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.9, 0.6),
            emissive: LinearRgba::rgb(14.0, 10.0, 4.0),
            unlit: true,
            ..default()
        }),
    });
}

fn sight(mut commands: Commands, eye: Query<Entity, With<Eye>>) {
    let Ok(eye) = eye.single() else {
        return;
    };
    let white = BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.85));
    commands
        .spawn((
            UiTargetCamera(eye),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            Visibility::Hidden,
            Sight,
        ))
        .with_children(|sight| {
            sight.spawn((
                Node {
                    width: Val::Px(DOT),
                    height: Val::Px(DOT),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                white,
            ));
            sight.spawn((
                Rounds,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(13.0),
                    ..default()
                },
                TextColor(Color::srgba(1.0, 1.0, 1.0, 0.8)),
                Node {
                    position_type: PositionType::Absolute,
                    top: Val::Percent(54.0),
                    ..default()
                },
            ));
            // Four ticks about the dot, each out along its own way.
            for way in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
                let (wide, high) = match way.x != 0.0 {
                    true => (TICK, 2.0),
                    false => (2.0, TICK),
                };
                sight.spawn((
                    Tick(way),
                    Node {
                        position_type: PositionType::Absolute,
                        width: Val::Px(wide),
                        height: Val::Px(high),
                        ..default()
                    },
                    white,
                ));
            }
        });
}

/// The sight is out whenever the weapon is in hand: its ticks close about
/// the dot with the sights up and stand off it from the hip, by how far a
/// shot may stray.
fn show_sight(
    time: Res<Time>,
    mouse: Res<crate::actors::people::Sighting>,
    mut gap: Local<f32>,
    mut sight: Query<(&mut Visibility, &ComputedNode), With<Sight>>,
    mut ticks: Query<(&Tick, &mut Node)>,
    player: Query<&Figure, With<Player>>,
    mut rounds: Query<&mut Text, With<Rounds>>,
) {
    if let (Ok(figure), Ok(mut text)) = (player.single(), rounds.single_mut()) {
        let words = match figure.reloading {
            Some(_) => "reloading".to_owned(),
            None => format!(
                "{} / {}    smoke {}",
                figure.rounds,
                crate::actors::figure::MAGAZINE,
                figure.grenades
            ),
        };
        if text.0 != words {
            text.0 = words;
        }
    }
    let Ok((mut shown, frame)) = sight.single_mut() else {
        return;
    };
    shown.set_if_neq(match mouse.armed {
        true => Visibility::Inherited,
        false => Visibility::Hidden,
    });
    let wanted = match mouse.aiming {
        true => CLOSED,
        false => OPEN,
    };
    *gap += (wanted - *gap) * (1.0 - (-14.0 * time.delta_secs()).exp());
    let middle = frame.size() * frame.inverse_scale_factor() / 2.0;
    for (tick, mut node) in &mut ticks {
        let (wide, high) = match tick.0.x != 0.0 {
            true => (TICK, 2.0),
            false => (2.0, TICK),
        };
        let at = middle + tick.0 * (*gap + TICK / 2.0) - Vec2::new(wide, high) / 2.0;
        crate::ui::moved(&mut node, at.x, at.y, None);
    }
}

/// A number from nought to one that differs shot to shot.
fn chance(seed: f32) -> f32 {
    (seed.sin() * 43_758.547).fract().abs()
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn fire(
    mut commands: Commands,
    time: Res<Time>,
    buttons: Res<ButtonInput<MouseButton>>,
    look: Res<Look>,
    sights: Res<crate::actors::people::Sighting>,
    map: Option<Res<crate::world::map::MapView>>,
    mut frames: MessageWriter<Frame>,
    mut since: Local<f32>,
    mut player: Query<(&mut Figure, &Weapon), (With<Player>, Without<crate::craft::ship::Aboard>)>,
    eye: Query<&GlobalTransform, With<Eye>>,
    places: Query<&GlobalTransform>,
    solids: Option<SpatialQuery>,
    mut drones: Query<(&GlobalTransform, &mut Vitals, &Shootable, &mut Struck)>,
) {
    *since += time.delta_secs();
    let (Ok((mut figure, weapon)), Ok(eye)) = (player.single_mut(), eye.single()) else {
        return;
    };
    figure.fired += time.delta_secs();
    if !weapon.in_hand()
        || figure.helpless()
        || !buttons.just_pressed(MouseButton::Left)
        || *since < BETWEEN
        || map.is_some_and(|map| map.open)
    {
        return;
    }
    let (socket, muzzle) = weapon.muzzle();
    let Ok(from) = places.get(socket).map(|at| at.transform_point(muzzle)) else {
        return;
    };
    *since = 0.0;
    if figure.reloading.is_some() {
        return;
    }
    if figure.rounds == 0 {
        figure.clicked = 0.0;
        return;
    }
    figure.rounds -= 1;
    figure.fired = 0.0;
    // What stops a line from `at` along `way`: metres to it, and the drone
    // if it was one.
    let stopped =
        |at: Vec3,
         way: Dir3,
         drones: &Query<(&GlobalTransform, &mut Vitals, &Shootable, &mut Struck)>| {
            let mut far = RANGE;
            if let Some(hit) = solids.as_ref().and_then(|solids| {
                solids.cast_ray(
                    at,
                    way,
                    RANGE,
                    true,
                    &SpatialQueryFilter::from_mask(Layer::Prop),
                )
            }) {
                far = far.min(hit.distance);
            }
            // The ground has no solid of its own: stepped along until under it.
            let mut along = 0.0;
            while along < far {
                let p = at + *way * along;
                if p.y < height(p.x, p.z) {
                    far = along;
                    break;
                }
                along += 1.5;
            }
            let mut struck = None;
            for (index, (drone, _, shootable, _)) in drones.iter().enumerate() {
                let to = drone.translation() + Vec3::Y * shootable.centre - at;
                let reach = to.dot(*way);
                if reach > 0.0 && reach < far && (to - *way * reach).length() < shootable.radius {
                    far = reach;
                    struck = Some(index);
                }
            }
            (far, struck)
        };
    // Where the eye looks, strayed by how steadily the weapon is held.
    let stray = match sights.aiming {
        true => AIMED,
        false => FROM_THE_HIP,
    };
    let now = time.elapsed_secs();
    let looked = Quat::from_axis_angle(*eye.right(), (chance(now * 91.7) - 0.5) * 2.0 * stray)
        * Quat::from_axis_angle(*eye.up(), (chance(now * 37.3) - 0.5) * 2.0 * stray)
        * *eye.forward();
    let Ok(looked) = Dir3::new(looked) else {
        return;
    };
    let (seen, _) = stopped(eye.translation(), looked, &drones);
    let meant = eye.translation() + *looked * seen;
    // And from the muzzle to there, which may meet something nearer.
    let Ok(way) = Dir3::new(meant - from) else {
        return;
    };
    let (far, struck) = stopped(from, way, &drones);
    if let Some((_, mut vitals, _, mut shot)) =
        struck.and_then(|index| drones.iter_mut().nth(index))
    {
        vitals.health.spend(DAMAGE);
        shot.from = from;
    }
    let to = from + *way * far;
    let lit = (
        MeshMaterial3d(look.glow.clone()),
        bevy::light::NotShadowCaster,
    );
    commands.spawn((
        Brief(DRAWN),
        Mesh3d(look.line.clone()),
        lit.clone(),
        Transform::from_translation(from.midpoint(to))
            .looking_to(*way, Vec3::Y)
            .with_scale(Vec3::new(1.0, 1.0, far)),
    ));
    for (at, size) in [(from, 0.18), (to, 0.3)] {
        commands.spawn((
            Brief(DRAWN),
            Mesh3d(look.burst.clone()),
            lit.clone(),
            Transform::from_translation(at).with_scale(Vec3::splat(size)),
        ));
    }
    frames.write(Frame {
        tilt: -KICK,
        ..default()
    });
}

/// A strike with the weapon lands, as it reaches furthest, on the nearest
/// foe in front within reach, who takes it from where the striker stands.
fn bash(
    time: Res<Time>,
    player: Query<(&Figure, &Transform), With<Player>>,
    mut foes: Query<(&GlobalTransform, &mut Vitals, &mut Struck), With<Shootable>>,
) {
    let Ok((figure, at)) = player.single() else {
        return;
    };
    let lands = crate::actors::figure::BASH_LANDS;
    if !(figure.bashed >= lands && figure.bashed - time.delta_secs() < lands) {
        return;
    }
    let nearest = foes
        .iter_mut()
        .filter_map(|(place, vitals, struck)| {
            let off = reaches(figure.yaw, at.translation.xz(), place.translation().xz())?;
            Some((off, vitals, struck))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, mut vitals, mut struck)) = nearest {
        vitals.health.spend(BASH_DAMAGE);
        struck.from = at.translation;
    }
}

/// Metres to a foe at `to` that a strike from `at`, facing `yaw`, reaches.
fn reaches(yaw: f32, at: Vec2, to: Vec2) -> Option<f32> {
    let facing = Vec2::new(-yaw.sin(), -yaw.cos());
    let way = to - at;
    let off = way.length();
    (off < REACH && (off < 0.3 || facing.angle_to(way).abs() < SWEEP)).then_some(off)
}

/// A shot drawn from `from` to `to`: its line, and a burst at each end.
pub fn shot(commands: &mut Commands, look: &Look, from: Vec3, to: Vec3) {
    let Ok(way) = Dir3::new(to - from) else {
        return;
    };
    let lit = (
        MeshMaterial3d(look.glow.clone()),
        bevy::light::NotShadowCaster,
    );
    commands.spawn((
        Brief(DRAWN),
        Mesh3d(look.line.clone()),
        lit.clone(),
        Transform::from_translation(from.midpoint(to))
            .looking_to(*way, Vec3::Y)
            .with_scale(Vec3::new(1.0, 1.0, from.distance(to))),
    ));
    for (at, size) in [(from, 0.18), (to, 0.3)] {
        commands.spawn((
            Brief(DRAWN),
            Mesh3d(look.burst.clone()),
            lit.clone(),
            Transform::from_translation(at).with_scale(Vec3::splat(size)),
        ));
    }
}

fn fade(mut commands: Commands, time: Res<Time>, mut brief: Query<(Entity, &mut Brief)>) {
    for (entity, mut left) in &mut brief {
        left.0 -= time.delta_secs();
        if left.0 <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strike_reaches_what_is_close_and_in_front() {
        assert!(reaches(0.0, Vec2::ZERO, Vec2::new(0.0, -1.5)).is_some());
        assert!(
            reaches(0.0, Vec2::ZERO, Vec2::new(0.0, 1.5)).is_none(),
            "behind"
        );
        assert!(
            reaches(0.0, Vec2::ZERO, Vec2::new(0.0, -2.5)).is_none(),
            "too far"
        );
        assert!(
            reaches(
                std::f32::consts::FRAC_PI_2,
                Vec2::ZERO,
                Vec2::new(-1.0, 0.0)
            )
            .is_some()
        );
    }
}
