//! Stairs between the city's floors, kept in `stairs.json` beside its scene.
//! B marks the foot, N the head where the player stands or Shift+N where the eye looks,
//! Backspace removes the last.

use avian3d::prelude::{Collider, SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

use crate::world::anchor::{Carried, Rebased};
use serde::{Deserialize, Serialize};

use crate::actors::camera::Eye;
use crate::actors::people::Player;
use crate::places::solid::{Layer, prop};

const FILE: &str = "city/mega_city/stairs.json";
/// Metres a step rises at most, metres wide a flight is made, and how much
/// further it must go along than up.
const RISER: f32 = 0.18;
const WIDE: f32 = 2.2;
const SHALLOWEST: f32 = 1.3;
/// Metres off the eye looks for a ledge.
const SEEN: f32 = 80.0;

pub struct StairsPlugin;

impl Plugin for StairsPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.init_resource::<Flights>()
            .carry_resource::<Flights>()
            .add_systems(Startup, (look, read).chain())
            .add_systems(PostStartup, word)
            .add_systems(
                Update,
                (lay, say).chain().run_if(crate::base::state::world_runs),
            );
    }
}

/// A flight, in the city's frame.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct Flight {
    foot: [f32; 3],
    head: [f32; 3],
    wide: f32,
}

/// The flights there are, each with what it is drawn as, and the foot marked
/// for the next.
impl Carried for Flights {
    fn carry(&mut self, by: &Rebased) {
        self.foot.carry(by);
    }
}

#[derive(Resource, Default)]
struct Flights {
    laid: Vec<(Flight, Entity)>,
    /// How many of them were there as the game started, and are never taken up.
    stood: usize,
    foot: Option<Vec3>,
    /// What was last done, and seconds it has been said for.
    said: Option<(String, f32)>,
}

/// The line on the screen that says what was done, and the post of light at a
/// marked foot.
#[derive(Component)]
struct Word;
#[derive(Component)]
struct Post;

/// Seconds what was done stays on the screen.
const SAID_FOR: f32 = 5.0;

#[derive(Resource)]
struct Look {
    step: Handle<Mesh>,
    stone: Handle<StandardMaterial>,
    lit: Handle<StandardMaterial>,
}

fn look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(Look {
        step: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        stone: materials.add(StandardMaterial {
            base_color: Color::srgb(0.42, 0.44, 0.47),
            perceptual_roughness: 0.85,
            ..default()
        }),
        lit: materials.add(StandardMaterial {
            base_color: Color::srgb(0.3, 1.0, 0.5),
            emissive: LinearRgba::rgb(2.0, 9.0, 4.0),
            unlit: true,
            ..default()
        }),
    });
}

fn word(mut commands: Commands, eye: Query<Entity, With<Eye>>) {
    let Ok(eye) = eye.single() else {
        return;
    };
    commands
        .spawn((
            UiTargetCamera(eye),
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Percent(14.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|line| {
            line.spawn((
                Word,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(18.0),
                    ..default()
                },
                TextColor(Color::srgb(0.6, 1.0, 0.7)),
            ));
        });
}

/// What was done is on the screen a while, and a marked foot has its post.
fn say(
    mut commands: Commands,
    time: Res<Time>,
    look: Res<Look>,
    mut flights: ResMut<Flights>,
    mut words: Query<&mut Text, With<Word>>,
    posts: Query<Entity, With<Post>>,
) {
    let shown = match flights.said.as_mut() {
        Some((_, since)) if *since > SAID_FOR => {
            flights.said = None;
            String::new()
        }
        Some((said, since)) => {
            *since += time.delta_secs();
            said.clone()
        }
        None => String::new(),
    };
    if let Ok(mut text) = words.single_mut()
        && text.0 != shown
    {
        text.0 = shown;
    }
    match (flights.foot, posts.iter().next()) {
        (Some(foot), None) => {
            commands.spawn((
                Post,
                Mesh3d(look.step.clone()),
                MeshMaterial3d(look.lit.clone()),
                Transform::from_translation(foot + Vec3::Y * 1.0)
                    .with_scale(Vec3::new(0.08, 2.0, 0.08)),
                bevy::light::NotShadowCaster,
            ));
        }
        (None, Some(post)) => commands.entity(post).despawn(),
        _ => {}
    }
}

fn path() -> std::path::PathBuf {
    crate::assets_dir().join(FILE)
}

fn read(mut commands: Commands, look: Res<Look>, mut flights: ResMut<Flights>) {
    let Some(written) = crate::base::kept::read::<Vec<Flight>>(&path()) else {
        return;
    };
    for flight in written {
        if let Some(drawn) = build(&mut commands, &look, flight) {
            flights.laid.push((flight, drawn));
        }
    }
    flights.stood = flights.laid.len();
    info!("stairs: {} flights", flights.laid.len());
}

impl Flights {
    /// The last flight put down this run taken up.
    fn take_up(&mut self) -> Option<Entity> {
        let (_, drawn) = (self.laid.len() > self.stood).then(|| self.laid.pop())??;
        Some(drawn)
    }
}

fn write(flights: &Flights) {
    let all: Vec<Flight> = flights.laid.iter().map(|(flight, _)| *flight).collect();
    if let Err(error) = crate::base::kept::write(&path(), &all) {
        warn!("stairs: not written to {}: {error}", path().display());
    }
}

/// How many steps a flight of `rise` metres has, and whether one going `run`
/// metres along is a flight at all.
fn steps(rise: f32, run: f32) -> Option<usize> {
    (rise > 0.3 && run >= rise * SHALLOWEST).then(|| (rise / RISER).ceil() as usize)
}

/// A flight made.
fn build(commands: &mut Commands, look: &Look, flight: Flight) -> Option<Entity> {
    let city = crate::places::scene::city_frame();
    let foot = city.transform_point(Vec3::from(flight.foot));
    let head = city.transform_point(Vec3::from(flight.head));
    let along = (head - foot).with_y(0.0);
    let (rise, run) = (head.y - foot.y, along.length());
    let count = steps(rise, run)?;
    let way = along / run;
    let turn = Quat::from_rotation_arc(Vec3::NEG_Z, way);
    let (tread, riser) = (run / count as f32, rise / count as f32);
    let flight_entity = commands
        .spawn((
            Transform::from_translation(foot).with_rotation(turn),
            Visibility::default(),
        ))
        .with_children(|parts| {
            for n in 0..count {
                let high = riser * (n + 1) as f32;
                parts.spawn((
                    Mesh3d(look.step.clone()),
                    MeshMaterial3d(look.stone.clone()),
                    Transform::from_xyz(0.0, high / 2.0, -tread * (n as f32 + 0.5))
                        .with_scale(Vec3::new(flight.wide, high, tread)),
                ));
            }
            let slope = (rise / run).atan();
            let long = run.hypot(rise);
            let thick = 0.3;
            let middle = Vec3::new(0.0, rise / 2.0, -run / 2.0)
                - Quat::from_rotation_x(slope) * Vec3::Y * thick / 2.0;
            parts.spawn((
                Transform::from_translation(middle).with_rotation(Quat::from_rotation_x(slope)),
                prop(Collider::cuboid(flight.wide, thick, long)),
            ));
        })
        .id();
    Some(flight_entity)
}

/// Flights are put down and taken away from in the game.
#[allow(clippy::too_many_arguments)]
fn lay(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    look: Res<Look>,
    mut flights: ResMut<Flights>,
    mut decks: ResMut<crate::actors::people::decks::Decks>,
    player: Query<&Transform, With<Player>>,
    eye: Query<&GlobalTransform, With<Eye>>,
    solids: SpatialQuery,
) {
    let Ok(at) = player.single() else {
        return;
    };
    if keys.just_pressed(KeyCode::KeyB) {
        flights.foot = Some(at.translation);
        flights.said = Some((
            "stairs: foot marked. N puts the head where you stand, V where you look".into(),
            0.0,
        ));
    }
    if keys.just_pressed(KeyCode::Backspace) {
        let said = match flights.take_up() {
            Some(drawn) => {
                commands.entity(drawn).despawn();
                write(&flights);
                decks.redo();
                format!("stairs: last flight removed, {} left", flights.laid.len())
            }
            None => "stairs: none to remove".into(),
        };
        flights.said = Some((said, 0.0));
    }
    let eyed = keys.just_pressed(KeyCode::KeyN)
        && keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let asked = keys.just_pressed(KeyCode::KeyN);
    let head = if keys.just_pressed(KeyCode::KeyN) && !eyed {
        Some(at.translation)
    } else if eyed {
        eye.single().ok().and_then(|eye| {
            let hit = solids.cast_ray(
                eye.translation(),
                eye.forward(),
                SEEN,
                true,
                &SpatialQueryFilter::from_mask(Layer::Prop),
            )?;
            Some(eye.translation() + *eye.forward() * hit.distance)
        })
    } else {
        None
    };
    let (Some(head), Some(foot)) = (head, flights.foot) else {
        if asked {
            let said = match flights.foot {
                None => "stairs: mark the foot first, with B",
                Some(_) => "stairs: nothing built under the crosshair to put the head on",
            };
            flights.said = Some((said.into(), 0.0));
        }
        return;
    };
    let (foot, head) = match foot.y <= head.y {
        true => (foot, head),
        false => (head, foot),
    };
    let city = crate::places::scene::city_frame()
        .compute_affine()
        .inverse();
    let flight = Flight {
        foot: city.transform_point3(foot).to_array(),
        head: city.transform_point3(head).to_array(),
        wide: WIDE,
    };
    let (up, along) = (head.y - foot.y, (head - foot).with_y(0.0).length());
    let said = match build(&mut commands, &look, flight) {
        Some(drawn) => {
            flights.laid.push((flight, drawn));
            flights.foot = None;
            write(&flights);
            decks.redo();
            format!(
                "stairs: flight laid, {up:.1} m up over {along:.1} m. {} in all. Backspace removes it",
                flights.laid.len()
            )
        }
        None => format!(
            "stairs: not laid: {up:.1} m up over {along:.1} m. It must go up, and {SHALLOWEST} times as far along"
        ),
    };
    flights.said = Some((said, 0.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_flight_put_down_this_run_is_taken_up() {
        let flight = Flight {
            foot: [0.0; 3],
            head: [5.0, 2.7, 0.0],
            wide: 2.0,
        };
        let (old, new) = (Entity::from_raw_u32(1), Entity::from_raw_u32(2));
        let mut flights = Flights {
            laid: vec![(flight, old.unwrap()), (flight, new.unwrap())],
            stood: 1,
            ..default()
        };
        assert_eq!(flights.take_up(), new);
        assert_eq!(flights.take_up(), None);
        assert_eq!(flights.laid.len(), 1);
    }

    #[test]
    fn a_flight_has_a_step_to_each_riser_and_is_no_ladder() {
        assert_eq!(steps(2.7, 5.0), Some(15));
        assert_eq!(steps(2.7, 3.0), None, "too steep");
        assert_eq!(steps(0.1, 5.0), None, "nothing to go up");
        assert_eq!(steps(-2.0, 5.0), None, "down is another's up");
    }
}
