//! The city's own kit put down from in the game, kept in `additions.json`.
//! P up/away, `,` `.` piece, Y kind, J K turn, O L raise, Enter put, U undo.

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

use crate::actors::camera::Eye;
use crate::actors::people::Player;
use crate::places::scene::{ADDITIONS, Addition};
use crate::places::solid::Layer;

/// Radians a press turns the piece, metres off the eye looks for somewhere to
/// put it, and metres ahead of the player it is shown with nowhere.
const TURN: f32 = std::f32::consts::PI / 12.0;
const SEEN: f32 = 60.0;
const AHEAD: f32 = 4.0;
/// Metres a press raises or lowers the piece.
const NUDGE: f32 = 0.25;

pub struct KitPlugin;

impl Plugin for KitPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Kit>()
            .add_systems(PostStartup, word)
            .add_systems(
                Update,
                (choose, show)
                    .chain()
                    .run_if(crate::base::state::world_runs),
            );
    }
}

/// The kit.
#[derive(Resource, Default)]
struct Kit {
    up: bool,
    pieces: Vec<String>,
    chosen: usize,
    yaw: f32,
    /// Metres it is raised over standing on the place.
    lift: f32,
    /// Each piece's own extent, least and most, read as it is first chosen.
    extents: std::collections::HashMap<String, (Vec3, Vec3)>,
    shown: Option<(Entity, usize)>,
    /// What earlier runs put down, which the scene has drawn, and what this
    /// one has, each with what it is drawn as until the next start.
    before: Vec<Addition>,
    laid: Vec<(Addition, Entity)>,
    said: String,
}

impl Kit {
    /// The file is what earlier runs put down and then what this one has.
    fn write(&self, path: &std::path::Path) -> Result<usize, String> {
        let all: Vec<&Addition> = self
            .before
            .iter()
            .chain(self.laid.iter().map(|(add, _)| add))
            .collect();
        crate::base::kept::write(path, &all).map_err(|e| e.to_string())?;
        Ok(all.len())
    }
}

#[derive(Component)]
struct Word;

fn word(mut commands: Commands, eye: Query<Entity, With<Eye>>, mut kit: ResMut<Kit>) {
    if let Some(data) = crate::places::scene::data() {
        kit.pieces = data.pieces.keys().cloned().collect();
        kit.pieces.sort();
        kit.before = file()
            .as_deref()
            .and_then(std::path::Path::parent)
            .map(crate::places::scene::additions)
            .unwrap_or_default();
    }
    let Ok(eye) = eye.single() else {
        return;
    };
    commands
        .spawn((
            UiTargetCamera(eye),
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Percent(20.0),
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
                    font_size: FontSize::Px(17.0),
                    ..default()
                },
                TextColor(Color::srgb(1.0, 0.9, 0.55)),
            ));
        });
}

/// A piece's extent in its own frame, from the bounds its glTF gives each of
/// its meshes.
fn extent(path: &std::path::Path) -> Option<(Vec3, Vec3)> {
    let gltf: serde_json::Value = crate::base::kept::read(path)?;
    let accessors = gltf.get("accessors")?.as_array()?;
    let corner = |accessor: &serde_json::Value, which: &str| {
        let v = accessor.get(which)?.as_array()?;
        Some(Vec3::new(
            v.first()?.as_f64()? as f32,
            v.get(1)?.as_f64()? as f32,
            v.get(2)?.as_f64()? as f32,
        ))
    };
    gltf.get("meshes")?
        .as_array()?
        .iter()
        .filter_map(|mesh| mesh.get("primitives")?.as_array())
        .flatten()
        .filter_map(|part| {
            let at = part.get("attributes")?.get("POSITION")?.as_u64()? as usize;
            let accessor = accessors.get(at)?;
            Some((corner(accessor, "min")?, corner(accessor, "max")?))
        })
        .reduce(|(low, high), (min, max)| (low.min(min), high.max(max)))
}

/// A piece's kind.
fn kind(piece: &str) -> &str {
    piece.split("__").next().unwrap_or(piece)
}

/// The first piece of the kind after the chosen one's, round to the first.
fn next_kind(pieces: &[String], chosen: usize) -> usize {
    let now = kind(&pieces[chosen]);
    (1..=pieces.len())
        .map(|step| (chosen + step) % pieces.len())
        .find(|at| kind(&pieces[*at]) != now)
        .unwrap_or(chosen)
}

fn file() -> Option<std::path::PathBuf> {
    Some(
        crate::assets_dir()
            .join(&crate::places::scene::data()?.folder)
            .join(ADDITIONS),
    )
}

fn choose(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut kit: ResMut<Kit>,
    shown: Query<&Transform>,
) {
    if kit.pieces.is_empty() {
        return;
    }
    if keys.just_pressed(KeyCode::KeyP) {
        kit.up = !kit.up;
        kit.said = String::new();
    }
    if !kit.up {
        return;
    }
    let count = kit.pieces.len();
    if keys.just_pressed(KeyCode::Period) {
        kit.chosen = (kit.chosen + 1) % count;
    }
    if keys.just_pressed(KeyCode::Comma) {
        kit.chosen = (kit.chosen + count - 1) % count;
    }
    if keys.just_pressed(KeyCode::KeyY) {
        kit.chosen = next_kind(&kit.pieces, kit.chosen);
    }
    if keys.just_pressed(KeyCode::KeyJ) {
        kit.yaw += TURN;
    }
    if keys.just_pressed(KeyCode::KeyK) {
        kit.yaw -= TURN;
    }
    if keys.just_pressed(KeyCode::KeyO) {
        kit.lift += NUDGE;
    }
    if keys.just_pressed(KeyCode::KeyL) {
        kit.lift -= NUDGE;
    }
    let Some(path) = file() else {
        return;
    };
    if keys.just_pressed(KeyCode::Enter)
        && let Some((ghost, _)) = kit.shown.take()
        && let Ok(at) = shown.get(ghost)
    {
        let city = crate::places::scene::city_frame()
            .compute_affine()
            .inverse();
        let add = Addition {
            piece: kit.pieces[kit.chosen].clone(),
            at: city.transform_point3(at.translation).to_array(),
            yaw: kit.yaw,
            scale: 1.0,
            size: None,
            quat: None,
            collides: None,
        };
        kit.laid.push((add, ghost));
        kit.said = match kit.write(&path) {
            Ok(all) => format!("put down, {all} in the file. Solid from the next start"),
            Err(error) => format!("not written: {error}"),
        };
    }
    if keys.just_pressed(KeyCode::KeyU) {
        kit.said = match kit.laid.pop() {
            Some((_, drawn)) => {
                commands.entity(drawn).despawn();
                match kit.write(&path) {
                    Ok(all) => format!("taken up, {all} left in the file"),
                    Err(error) => format!("not written: {error}"),
                }
            }
            None => "none of this run's to take up".into(),
        };
    }
}

/// The piece chosen is shown where it would be put, and named.
#[allow(clippy::too_many_arguments)]
fn show(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut kit: ResMut<Kit>,
    player: Query<&Transform, (With<Player>, Without<Word>)>,
    eye: Query<&GlobalTransform, With<Eye>>,
    solids: SpatialQuery,
    mut places: Query<&mut Transform, (Without<Player>, Without<Word>)>,
    mut words: Query<&mut Text, With<Word>>,
) {
    // Put away with nothing left up: nothing to do, and the kit untouched.
    if !kit.up && kit.shown.is_none() && words.single().is_ok_and(|t| t.0.is_empty()) {
        return;
    }
    let chosen = kit.pieces.get(kit.chosen).cloned();
    if let (Some(piece), Some(data)) = (chosen.as_ref(), crate::places::scene::data())
        && !kit.extents.contains_key(piece)
        && let Some(file) = data.pieces.get(piece)
    {
        let path = crate::assets_dir().join(&data.folder).join(&file.gltf);
        let found = extent(&path).unwrap_or((Vec3::ZERO, Vec3::ZERO));
        kit.extents.insert(piece.clone(), found);
    }
    let (low, high) = chosen
        .as_ref()
        .and_then(|piece| kit.extents.get(piece).copied())
        .unwrap_or((Vec3::ZERO, Vec3::ZERO));
    let line = match (kit.up, chosen.as_ref()) {
        (true, Some(piece)) => {
            let size = high - low;
            format!(
                "kit {}/{}: {}  {:.1} x {:.1} x {:.1} m, raised {:+.2}   [ , . piece | Y kind | J K turn | O L raise lower | Enter put | U undo | P away ]   {}",
                kit.chosen + 1,
                kit.pieces.len(),
                piece,
                size.x,
                size.y,
                size.z,
                kit.lift,
                kit.said
            )
        }
        _ => String::new(),
    };
    if let Ok(mut text) = words.single_mut()
        && text.0 != line
    {
        text.0 = line;
    }
    if !kit.up {
        if let Some((ghost, _)) = kit.shown.take() {
            commands.entity(ghost).despawn();
        }
        return;
    }
    let (Some(data), Ok(player), Ok(eye)) =
        (crate::places::scene::data(), player.single(), eye.single())
    else {
        return;
    };
    let at = solids
        .cast_ray(
            eye.translation(),
            eye.forward(),
            SEEN,
            true,
            &SpatialQueryFilter::from_mask(Layer::Prop),
        )
        .map(|hit| eye.translation() + *eye.forward() * hit.distance)
        .unwrap_or_else(|| {
            let ahead = eye.forward().with_y(0.0).normalize_or_zero();
            player.translation + ahead * AHEAD
        });
    let turn = crate::places::scene::city_frame().rotation * Quat::from_rotation_y(kit.yaw);
    let middle = Vec3::new((low.x + high.x) / 2.0, low.y, (low.z + high.z) / 2.0);
    let place =
        Transform::from_translation(at - turn * middle + Vec3::Y * kit.lift).with_rotation(turn);
    match kit.shown {
        Some((ghost, chosen)) if chosen == kit.chosen => {
            if let Ok(mut shown) = places.get_mut(ghost) {
                *shown = place;
            }
        }
        stale => {
            if let Some((ghost, _)) = stale {
                commands.entity(ghost).despawn();
            }
            let Some(piece) = data.pieces.get(&kit.pieces[kit.chosen]) else {
                return;
            };
            let scene =
                GltfAssetLabel::Scene(0).from_asset(format!("{}/{}", data.folder, piece.gltf));
            let ghost = commands
                .spawn((WorldAssetRoot(assets.load(scene)), place))
                .id();
            kit.shown = Some((ghost, kit.chosen));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_staircase_is_under_its_own_origin() {
        let stairs = crate::assets_dir().join("city/mega_city/pieces/stairs__sm_stairs_small.gltf");
        if !crate::places::scene::pieces::fetched(&stairs) {
            return;
        }
        let (low, high) = extent(&stairs).expect("its bounds");
        assert!(low.y < -3.0 && high.y < 0.5, "{low} {high}");
        assert!(high.x > 20.0, "{high}");
    }

    #[test]
    fn the_next_kind_is_the_first_piece_of_another_name() {
        let pieces: Vec<String> = ["a__1", "a__2", "b__1", "c__1"].map(String::from).into();
        assert_eq!(next_kind(&pieces, 0), 2);
        assert_eq!(next_kind(&pieces, 1), 2);
        assert_eq!(next_kind(&pieces, 3), 0);
        assert_eq!(kind("stairs__sm_stairs_small"), "stairs");
    }
}
