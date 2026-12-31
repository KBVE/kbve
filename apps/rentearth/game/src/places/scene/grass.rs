//! The city's grass: where the pack painted its tufts is kept as a map of
//! metre cells, each drawn near by a shared tile of blades and further off
//! by clumps of crossed cards in the pack's own grass, leaning in the wind.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::world::anchor::Rebased;

use crate::world::surface::{Effects, Surface, Surfaced, Sway};

pub struct GrassPlugin;

impl Plugin for GrassPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (sow, tread, shade).run_if(crate::base::state::world_runs),
        );
    }
}

/// Blades to a tile near and far, the metres each is drawn to, and the
/// metres over which one gives way to the other.
const NEAR_BLADES: usize = 140;
const FAR_BLADES: usize = 36;
const FAR_CLUMPS: usize = 5;
/// Where the grass is in the pack's atlas, and how big a card of it stands:
/// as the pack's own tuft has it.
const CARD_U: f32 = 0.426;
const CARD_V: std::ops::Range<f32> = 0.677..0.936;
const CARD: Vec2 = Vec2::new(0.5, 0.3);
const NEAR: f32 = 24.0;
const FAR: f32 = 70.0;
const FADE: f32 = 6.0;
/// How far a blade's tip leans with the wind, for its height.
const SWAYS: f32 = 0.6;
/// Metres from a painted tuft a blade may root, in a cell at the grass's
/// edge: a whole metre of blades there grew over a planter's rim.
const ROOTS_NEAR: f32 = 0.25;
/// Metres about the player the grass is trodden aside, and within which it
/// casts a shadow; and seconds between looks at which does.
const TREADS: f32 = 0.9;
const SHADED: f32 = 6.0;
const LOOKS: f32 = 0.5;

/// The grass's one material, to say where it is trodden.
#[derive(Resource)]
struct Lawn(Vec<Handle<Surfaced>>);

/// On a tile of near blades: one close to the player casts a shadow.
#[derive(Component)]
struct Near;

/// Where grass grows, under the city's root: each metre cell's floor and the
/// tufts the pack placed in it.
#[derive(Resource)]
pub struct Cover {
    root: Entity,
    cells: HashMap<(i32, i32), (f32, Vec<Vec2>)>,
    /// The pack's tuft, whose grass the far cards are drawn in.
    tuft: Option<String>,
}

impl Cover {
    pub fn of(tufts: &[Vec3], root: Entity) -> Self {
        let mut cells: HashMap<(i32, i32), (f32, Vec<Vec2>)> = HashMap::new();
        for at in tufts {
            let (floor, here) = cells
                .entry((at.x.floor() as i32, at.z.floor() as i32))
                .or_insert((at.y, Vec::new()));
            *floor = floor.max(at.y);
            here.push(at.xz());
        }
        Self {
            root,
            cells,
            tuft: None,
        }
    }

    /// The far cards drawn in the grass of the tuft at `gltf` (under the
    /// assets), rather than as fewer blades.
    pub fn drawn_from(mut self, gltf: Option<String>) -> Self {
        self.tuft = gltf;
        self
    }

    /// Whether every cell about this one grows grass too.
    fn inner(&self, (x, z): (i32, i32)) -> bool {
        (-1..=1).all(|i| (-1..=1).all(|j| self.cells.contains_key(&(x + i, z + j))))
    }

    /// The tufts in and about a cell, from its middle.
    fn about(&self, (x, z): (i32, i32)) -> Vec<Vec2> {
        let middle = Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
        (-1..=1)
            .flat_map(|i| (-1..=1).map(move |j| (x + i, z + j)))
            .filter_map(|cell| self.cells.get(&cell))
            .flat_map(|(_, tufts)| tufts.iter().map(|tuft| *tuft - middle))
            .collect()
    }
}

/// A tile of grass once, then one under the city for each cell grown.
fn sow(
    mut commands: Commands,
    cover: Option<Res<Cover>>,
    wind: Res<crate::world::wind::Wind>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Surfaced>>,
) {
    let Some(cover) = cover else {
        return;
    };
    let atlas = cover.tuft.as_deref().and_then(atlas);
    let carded = atlas.is_some();
    let far_tile = |seed: u32, keep: &dyn Fn(Vec2) -> bool| match carded {
        true => cards(FAR_CLUMPS, seed, keep),
        false => tile(FAR_BLADES, seed, keep),
    };
    let (near, far) = (
        meshes.add(tile(NEAR_BLADES, 1, |_| true)),
        meshes.add(far_tile(2, &|_| true)),
    );
    let swaying = Effects {
        sway: Some(Sway::Grass { strength: SWAYS }),
        ..default()
    };
    let material = materials.add(Surfaced {
        base: StandardMaterial {
            perceptual_roughness: 0.85,
            double_sided: true,
            cull_mode: None,
            ..default()
        },
        extension: Surface::of(&swaying, &wind),
    });
    let far_material = match atlas {
        Some(atlas) => materials.add(Surfaced {
            base: StandardMaterial {
                base_color_texture: Some(assets.load(atlas)),
                alpha_mode: AlphaMode::Mask(0.333),
                perceptual_roughness: 0.9,
                double_sided: true,
                cull_mode: None,
                ..default()
            },
            extension: Surface::of(&swaying, &wind),
        }),
        None => material.clone(),
    };
    commands.insert_resource(Lawn(vec![material.clone(), far_material.clone()]));
    let mut edges = 0;
    for (&cell, &(floor, _)) in &cover.cells {
        let (x, z) = cell;
        // Taller here and shorter there, cell by cell.
        let tall = 0.75 + (hash(x, z) >> 8 & 255) as f32 / 255.0 * 0.55;
        let at = Transform::from_xyz(x as f32 + 0.5, floor, z as f32 + 0.5)
            .with_scale(Vec3::new(1.0, tall, 1.0));
        // Within the grass one shared tile, turned so it does not repeat; at
        // its edge one of the cell's own, its blades only by what was painted.
        let (at, near, far) = match cover.inner(cell) {
            true => {
                let turn = hash(x, z) % 4;
                let turned = Quat::from_rotation_y(turn as f32 * std::f32::consts::FRAC_PI_2);
                (at.with_rotation(turned), near.clone(), far.clone())
            }
            false => {
                edges += 1;
                let tufts = cover.about(cell);
                let keep = |root: Vec2| tufts.iter().any(|tuft| tuft.distance(root) <= ROOTS_NEAR);
                let seed = hash(x, z);
                (
                    at,
                    meshes.add(tile(NEAR_BLADES, seed, keep)),
                    meshes.add(far_tile(seed ^ 1, &keep)),
                )
            }
        };
        let ranges = [
            (near, &material, 0.0..0.0, NEAR..NEAR + FADE),
            (far, &far_material, NEAR..NEAR + FADE, FAR..FAR + FADE),
        ];
        for (n, (mesh, drawn, start, end)) in ranges.iter().enumerate() {
            let mut tile = commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d((*drawn).clone()),
                at,
                VisibilityRange {
                    start_margin: start.clone(),
                    end_margin: end.clone(),
                    use_aabb: false,
                },
                NotShadowCaster,
                ChildOf(cover.root),
            ));
            if n == 0 {
                tile.insert(Near);
            }
        }
    }
    info!(
        "grass: {} metre cells sown, {edges} at its edges with blades of their own, far as {}",
        cover.cells.len(),
        if carded { "clumps of cards" } else { "blades" }
    );
    commands.remove_resource::<Cover>();
}

/// Where the player stands, for the grass about them to give way.
fn tread(
    lawn: Option<Res<Lawn>>,
    player: Query<&GlobalTransform, With<crate::actors::people::Player>>,
    mut buffers: ResMut<Assets<bevy::render::storage::ShaderBuffer>>,
    mut was: Local<Vec3>,
    mut moved: MessageReader<Rebased>,
) {
    // Moved, the tread is told again where it now is.
    if moved.read().count() > 0 {
        *was = Vec3::NAN;
    }
    let (Some(lawn), Ok(player)) = (lawn, player.single()) else {
        return;
    };
    let at = player.translation();
    if at.distance(*was) < 0.02 {
        return;
    }
    *was = at;
    if lawn.0.is_empty() {
        return;
    }
    let trodden = at.extend(TREADS);
    crate::base::held::put(&mut buffers, &crate::world::surface::TREADS, trodden);
}

/// Near blades close to the player cast their shadows, and the rest none.
fn shade(
    mut commands: Commands,
    time: Res<Time>,
    mut since: Local<f32>,
    player: Query<&GlobalTransform, With<crate::actors::people::Player>>,
    tiles: Query<(Entity, &GlobalTransform, Has<NotShadowCaster>), With<Near>>,
) {
    *since += time.delta_secs();
    if *since < LOOKS {
        return;
    }
    *since = 0.0;
    let Ok(player) = player.single() else {
        return;
    };
    for (tile, at, shadowless) in &tiles {
        let close = at.translation().distance(player.translation()) < SHADED;
        match (close, shadowless) {
            (true, true) => {
                commands.entity(tile).remove::<NotShadowCaster>();
            }
            (false, false) => {
                commands.entity(tile).insert(NotShadowCaster);
            }
            _ => {}
        }
    }
}

fn hash(x: i32, z: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x27d4_eb2d) ^ (z as u32).wrapping_mul(0x1656_67b1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^ (h >> 13)
}

/// The image the pack's tuft at `gltf` draws its grass from, as an asset
/// path: read off the glTF, whose name for it is a hash.
fn atlas(gltf: &str) -> Option<String> {
    let text = std::fs::read_to_string(crate::assets_dir().join(gltf)).ok()?;
    let file: serde_json::Value = serde_json::from_str(&text).ok()?;
    let texture =
        file["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64()?;
    let image = file["textures"][texture as usize]["source"].as_u64()?;
    let uri = file["images"][image as usize]["uri"].as_str()?;
    let mut path: Vec<&str> = gltf.split('/').collect();
    path.pop();
    for part in uri.split('/') {
        match part {
            ".." => {
                path.pop();
            }
            part => path.push(part),
        }
    }
    Some(path.join("/"))
}

/// A metre's square of up to `clumps`, each three or four cards of the
/// pack's grass crossed at uneven angles, leant out and sized each its own,
/// the soil's colour at their foot; only those whose middle `keep` takes.
fn cards(clumps: usize, seed: u32, keep: &dyn Fn(Vec2) -> bool) -> Mesh {
    let mut state = seed.wrapping_mul(0x85eb_ca6b) | 1;
    let mut roll = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as f32 / u32::MAX as f32
    };
    let (mut places, mut normals, mut uvs, mut colours, mut faces) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for _ in 0..clumps {
        let middle = Vec3::new(roll() - 0.5, 0.0, roll() - 0.5) * 0.8;
        let planes = 3 + usize::from(roll() > 0.5);
        let first_turn = roll() * std::f32::consts::PI;
        let size = CARD * (0.7 + roll() * 0.6);
        if !keep(middle.xz()) {
            continue;
        }
        for p in 0..planes {
            let turn =
                first_turn + p as f32 * std::f32::consts::PI / planes as f32 + (roll() - 0.5) * 0.4;
            let across = Vec3::new(turn.cos(), 0.0, turn.sin());
            let facing = Vec3::new(-turn.sin(), 0.0, turn.cos());
            // Leant out from the clump's middle, so seen from above it opens.
            let lean = Quat::from_axis_angle(
                across,
                (0.09 + roll() * 0.26) * if roll() > 0.5 { 1.0 } else { -1.0 },
            );
            let up = lean * Vec3::Y;
            let at = middle + facing * (roll() - 0.5) * 0.08;
            let normal = (lean * facing).to_array();
            let first = places.len() as u32;
            for (side, high) in [(-0.5, 0.0), (0.5, 0.0), (0.5, 1.0), (-0.5, 1.0)] {
                places.push((at + across * side * size.x + up * high * size.y).to_array());
                normals.push(normal);
                uvs.push([
                    (side + 0.5) * CARD_U,
                    CARD_V.end - high * (CARD_V.end - CARD_V.start),
                ]);
                let shade = SOIL.lerp(Vec3::ONE, (high / 0.4).min(1.0));
                colours.push([shade.x, shade.y, shade.z, 1.0]);
            }
            faces.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, places);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    mesh.insert_indices(Indices::U32(faces));
    mesh
}

const SOIL: Vec3 = Vec3::new(0.1, 0.085, 0.045);
const GREEN: Vec3 = Vec3::new(0.12, 0.24, 0.07);

/// A metre's square of up to `blades`, each a tapering strip bent over
/// toward its tip, darker at the root, its place, turn and height from
/// `seed`; only those whose root `keep` takes.
fn tile(blades: usize, seed: u32, keep: impl Fn(Vec2) -> bool) -> Mesh {
    const SEGMENTS: usize = 4;
    let mut state = seed.wrapping_mul(0x9e37_79b9) | 1;
    let mut roll = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as f32 / u32::MAX as f32
    };
    let (mut places, mut normals, mut uvs, mut colours, mut faces) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for _ in 0..blades {
        let root = Vec3::new(roll() - 0.5, 0.0, roll() - 0.5);
        // Leant off upright a little each, so from above a blade is a leaf
        // and not a line.
        let lean = Quat::from_axis_angle(
            Vec3::new(roll() - 0.5, 0.0, roll() - 0.5).normalize_or(Vec3::X),
            roll() * 0.45,
        );
        let turn = lean * Quat::from_rotation_y(roll() * std::f32::consts::TAU);
        let (tall, wide, bend) = (
            0.15 + roll() * 0.35,
            0.03 + roll() * 0.02,
            0.04 + roll() * 0.1,
        );
        let (side, ahead, up) = (turn * Vec3::X, turn * Vec3::Z, turn * Vec3::Y);
        let tip = Vec3::new(0.78, 0.8, 0.42) + Vec3::new(0.1, 0.06, 0.0) * roll();
        if !keep(root.xz()) {
            continue;
        }
        let first = places.len() as u32;
        for s in 0..=SEGMENTS {
            let t = s as f32 / SEGMENTS as f32;
            let middle = root + up * tall * t + ahead * bend * t * t;
            let half = wide * 0.5 * (1.0 - t);
            // The soil's own colour at the root, so the blade grows out of
            // it rather than standing on it.
            let shade = match t < 0.3 {
                true => SOIL.lerp(GREEN, t / 0.3),
                false => GREEN.lerp(tip * Vec3::new(0.55, 0.75, 0.3), (t - 0.3) / 0.7),
            };
            let facing = (ahead - up * 2.0 * bend * t / tall).normalize();
            for (n, offset) in [(-half, 0.0), (half, 1.0)] {
                places.push((middle + side * n).to_array());
                normals.push(facing.to_array());
                uvs.push([offset, t]);
                colours.push([shade.x, shade.y, shade.z, 1.0]);
            }
        }
        for s in 0..SEGMENTS as u32 {
            let (a, b) = (first + s * 2, first + s * 2 + 1);
            let (c, d) = (a + 2, b + 2);
            faces.extend([a, c, b, b, c, d]);
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, places);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    mesh.insert_indices(Indices::U32(faces));
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tufts_are_kept_as_metre_cells_at_their_highest_floor() {
        let cover = Cover::of(
            &[
                Vec3::new(0.2, 0.7, 0.3),
                Vec3::new(0.8, 1.3, 0.9),
                Vec3::new(1.1, 0.7, 0.1),
            ],
            Entity::PLACEHOLDER,
        );
        assert_eq!(cover.cells.len(), 2);
        assert_eq!(cover.cells[&(0, 0)].0, 1.3);
        assert_eq!(cover.cells[&(0, 0)].1.len(), 2);
        assert!(!cover.inner((0, 0)));
    }

    #[test]
    fn a_clump_is_three_or_four_cards_of_four_corners() {
        let mesh = cards(1, 7, &|_| true);
        assert!([12, 16].contains(&mesh.count_vertices()));
        assert_eq!(cards(4, 7, &|_| false).count_vertices(), 0);
    }

    #[test]
    fn the_atlas_is_found_beside_the_tuft() {
        let found = atlas("city/mega_city/pieces/vegetation__sm_grass_01.gltf");
        if let Some(found) = found {
            assert!(found.starts_with("city/mega_city/textures/"), "{found}");
        }
    }

    #[test]
    fn a_tile_holds_its_blades_within_its_metre() {
        assert_eq!(tile(10, 1, |_| false).count_vertices(), 0);
        let mesh = tile(10, 1, |_| true);
        assert_eq!(mesh.count_vertices(), 10 * 10);
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(places)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("positions");
        };
        assert!(
            places
                .iter()
                .all(|p| p[0].abs() < 0.95 && p[2].abs() < 0.95 && p[1] > -0.03 && p[1] < 0.55)
        );
    }
}
