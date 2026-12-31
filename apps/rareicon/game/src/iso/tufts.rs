//! Tufts of grass from the Grass Pack, laid flat over the lawn a two-by-two
//! block of tiles at a time, each with the pack's own shadow under it.
//!
//! Without the pack in `assets/grass` nothing is laid and nothing else notices.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use rareicon_world::terrain::{Footing, footing_at};

use super::ground::GroundMaterial;
use super::{K, along_the_ground, scene, squash};
use crate::scenery::built::shade::Shade;
use crate::world::chunk::{CHUNK_TILES, ChunkCoord};
use crate::world::forge::Pending;

pub(super) const BLADES: f32 = 0.03;

/// Twenty-five sheets, each a different lawn rather than a frame of one.
const SHEETS: usize = 25;
/// Each sheet a 9 x 9 grid of tufts, each drawn over a 64 x 32 diamond: two
/// of our tiles a side.
const COLUMNS: u32 = 9;
const CELL: Vec2 = Vec2::new(80.0, 48.0);
const ORIGIN: Vec2 = Vec2::new(40.0, 40.0);
const SHEET: Vec2 = Vec2::new(800.0, 512.0);
/// The diamond's middle inside a cell.
const MIDDLE: Vec2 = Vec2::new(40.0, 24.0);

/// Tiles round a trunk kept bare.
const ROUND_A_TRUNK: i32 = 2;

/// Out of a hundred blocks of lawn, how many grow a tuft.
const SHARE: u32 = 55;

/// The pack's greens bucketed by brightness and repainted in the grass's own
/// ramp, from the shade under a blade to its lit tip. Cut where a fifth, a
/// little under half, seven tenths and nine tenths of the pack's pixels fall.
const BRIGHTER_THAN: [f32; 4] = [59.7, 113.0, 168.1, 208.2];
pub(super) const RAMP: [[u8; 3]; 5] = [
    [52, 82, 60],
    [71, 104, 79],
    [90, 123, 80],
    [118, 143, 93],
    [150, 158, 96],
];

pub struct TuftsPlugin;

impl Plugin for TuftsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Laid>()
            .init_resource::<Pending<Planted>>()
            .add_systems(Startup, (ask_for_the_pack, cut_the_shapes))
            .add_systems(Update, (paint, lay).chain())
            .add_systems(Update, follow_the_sun);
    }
}

#[derive(Resource)]
struct Asked {
    tufts: Vec<Handle<Image>>,
    shades: Vec<Handle<Image>>,
}

/// One material pair per sheet, once the pack is painted.
#[derive(Resource)]
struct Painted(Vec<(Handle<GroundMaterial>, Handle<StandardMaterial>)>);

#[derive(Resource)]
struct Shapes(Vec<Handle<Mesh>>);

#[derive(Resource, Default)]
struct Laid(HashMap<ChunkCoord, Vec<Entity>>);

fn ask_for_the_pack(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(Asked {
        tufts: (1..=SHEETS)
            .map(|i| assets.load(format!("grass/tufts{i}.png")))
            .collect(),
        shades: (1..=SHEETS)
            .map(|i| assets.load(format!("grass/shade{i}.png")))
            .collect(),
    });
}

/// Flat on the ground, turned to face along it as the camera does, and
/// stretched down the screen by as much as the ground is foreshortened, so
/// the pack's pixels land on the screen's.
fn shape(tuft: u32) -> Mesh {
    let cell = UVec2::new(tuft % COLUMNS, tuft / COLUMNS).as_vec2();
    let lo = (ORIGIN + cell * CELL) / SHEET;
    let hi = lo + CELL / SHEET;
    let (left, right) = (-MIDDLE.x / K, (CELL.x - MIDDLE.x) / K);
    let (far, near) = (
        -MIDDLE.y / (K * squash()),
        (CELL.y - MIDDLE.y) / (K * squash()),
    );
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [left, 0.0, near],
            [right, 0.0, near],
            [right, 0.0, far],
            [left, 0.0, far],
        ],
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 4]);
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vec![[lo.x, hi.y], [hi.x, hi.y], [hi.x, lo.y], [lo.x, lo.y]],
    );
    mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    mesh
}

fn cut_the_shapes(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    commands.insert_resource(Shapes(
        (0..COLUMNS * COLUMNS)
            .map(|tuft| meshes.add(shape(tuft)))
            .collect(),
    ));
}

fn repainted(rgba: [u8; 4]) -> [u8; 4] {
    if rgba[3] == 0 {
        return rgba;
    }
    let bright = 0.3 * rgba[0] as f32 + 0.59 * rgba[1] as f32 + 0.11 * rgba[2] as f32;
    let step = BRIGHTER_THAN.iter().filter(|cut| bright >= **cut).count();
    let [r, g, b] = RAMP[step];
    [r, g, b, 255]
}

/// Once, when the whole pack has loaded.
fn paint(
    mut commands: Commands,
    asked: Option<Res<Asked>>,
    painted: Option<Res<Painted>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
    built: Option<Res<Shade>>,
) {
    let (Some(asked), None) = (asked, painted) else {
        return;
    };
    let all_here = asked
        .tufts
        .iter()
        .chain(&asked.shades)
        .all(|sheet| images.get(sheet).is_some_and(|image| image.data.is_some()));
    if !all_here {
        return;
    }
    let mut pairs = Vec::with_capacity(SHEETS);
    for (tufts, shade) in asked.tufts.iter().zip(&asked.shades) {
        if let Some(mut sheet) = images.get_mut(tufts)
            && let Some(data) = sheet.data.as_mut()
        {
            for texel in data.as_chunks_mut::<4>().0 {
                *texel = repainted(*texel);
            }
        }
        pairs.push((
            grounds.add(GroundMaterial::new(tufts.clone(), 0.5, built.as_deref())),
            materials.add(StandardMaterial {
                base_color_texture: Some(shade.clone()),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                cull_mode: None,
                ..default()
            }),
        ));
    }
    commands.insert_resource(Painted(pairs));
}

/// The pack's shade is each blade thrown along the ground by the sun, so it
/// goes with the sun as a figure's does, rather than lying as dark at midnight
/// as at noon. Written only when it moves by a step the eye could see: each
/// write uploads every sheet's material again.
fn follow_the_sun(
    painted: Option<Res<Painted>>,
    clock: Res<crate::world::daylight::TimeOfDay>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(painted) = painted else { return };
    let wanted = crate::actor::shadow::shade(crate::world::daylight::sun_stepped(clock.clock));
    for (_, shade) in &painted.0 {
        if materials
            .get(shade)
            .is_some_and(|m| m.base_color.alpha() == wanted)
        {
            continue;
        }
        if let Some(mut material) = materials.get_mut(shade) {
            material.base_color.set_alpha(wanted);
        }
    }
}

/// Two tiles a side all at one height, all grass, and the tiles in front it
/// hangs over the same: nothing grows half over a drop or onto a path.
///
/// Nor round a trunk: drawn over the foot of a tree, a tuft cut across it, and
/// the trunk shaking under an axe slid under grass that stayed put.
fn lawn(block: IVec2) -> bool {
    let round_a_trunk = (-ROUND_A_TRUNK..=ROUND_A_TRUNK + 1).any(|y| {
        (-ROUND_A_TRUNK..=ROUND_A_TRUNK + 1)
            .any(|x| rareicon_world::props::trunk_cell(block + IVec2::new(x, y)).is_some())
    });
    if round_a_trunk {
        return false;
    }
    let level = rareicon_world::height(block);
    [
        (0, 0),
        (1, 0),
        (0, 1),
        (1, 1),
        (0, -1),
        (1, -1),
        (2, 0),
        (2, 1),
        (2, -1),
    ]
    .into_iter()
    .all(|(x, y)| {
        let tile = block + IVec2::new(x, y);
        rareicon_world::height(tile) == level
            && rareicon_world::flight_at(tile).is_none()
            && !rareicon_world::is_face(tile)
            && matches!(footing_at(tile), Footing::Grass | Footing::DryGrass)
    })
}

/// Where a chunk grows its tufts, and which: worked out on a worker, since
/// every block asks nine tiles of the world.
struct Planted(Vec<(Vec3, usize, usize)>);

fn plant(coord: ChunkCoord) -> Planted {
    let mut planted = Vec::new();
    let origin = coord.origin_tile();
    for y in (0..CHUNK_TILES as i32).step_by(2) {
        for x in (0..CHUNK_TILES as i32).step_by(2) {
            let block = origin + IVec2::new(x, y);
            let roll = rareicon_world::hash(block + IVec2::new(3301, 919));
            if roll % 100 >= SHARE || !lawn(block) {
                continue;
            }
            let ground = scene(
                block.as_vec2() + Vec2::ONE,
                (rareicon_world::height(block) * rareicon_world::height::LEVEL_RISE) as f32,
            );
            planted.push((
                ground,
                ((roll / 100) % (COLUMNS * COLUMNS)) as usize,
                (roll / 8100) as usize % SHEETS,
            ));
        }
    }
    Planted(planted)
}

/// A couple of chunks at a time, nearest first, as the ground is.
const AT_ONCE: usize = 2;

fn lay(
    mut commands: Commands,
    loaded: Res<crate::world::LoadedChunks>,
    painted: Option<Res<Painted>>,
    shapes: Res<Shapes>,
    mut laid: ResMut<Laid>,
    mut planting: ResMut<Pending<Planted>>,
    player: Query<&Transform, With<crate::actor::player::Player>>,
) {
    let Some(painted) = painted else { return };
    if !loaded.is_changed() && planting.in_flight() == 0 && laid.0.len() == loaded.0.len() {
        return;
    }
    laid.0.retain(|coord, entities| {
        let keep = loaded.0.contains(coord);
        if !keep {
            for entity in entities.drain(..) {
                commands.entity(entity).despawn();
            }
        }
        keep
    });
    let here = player.single().map_or(ChunkCoord(IVec2::ZERO), |at| {
        ChunkCoord::from_world(at.translation.truncate())
    });
    let mut wanted: Vec<ChunkCoord> = loaded
        .0
        .iter()
        .filter(|coord| !laid.0.contains_key(*coord) && !planting.building(**coord))
        .copied()
        .collect();
    wanted.sort_by_key(|coord| here.ring_distance(*coord));
    for coord in wanted
        .into_iter()
        .take(AT_ONCE.saturating_sub(planting.in_flight()))
    {
        planting.start(coord, move || plant(coord));
    }
    let flat = along_the_ground();
    for (coord, planted) in planting.collect(crate::world::forge::COLLECT_BUDGET) {
        if !loaded.0.contains(&coord) {
            continue;
        }
        let mut entities = Vec::with_capacity(planted.0.len() * 2);
        for (ground, tuft, sheet) in planted.0 {
            let (grass, shade) = &painted.0[sheet];
            let shape = &shapes.0[tuft];
            entities.push(
                commands
                    .spawn((
                        Mesh3d(shape.clone()),
                        MeshMaterial3d(shade.clone()),
                        Transform::from_translation(ground + Vec3::Y * 0.01).with_rotation(flat),
                    ))
                    .id(),
            );
            entities.push(
                commands
                    .spawn((
                        Mesh3d(shape.clone()),
                        MeshMaterial3d(grass.clone()),
                        Transform::from_translation(ground + Vec3::Y * BLADES).with_rotation(flat),
                    ))
                    .id(),
            );
        }
        laid.0.insert(coord, entities);
    }
}
