//! The tilesets, rocks, rock faces, water and cliffs.
//!
//! No chunk is streamed here, so each is laid as a small patch through the
//! ground's own pieces: a tileset's tiles laid up into a lawn, a stone's card
//! and a face cut by `iso::ground`, a pond's surface from `world::water`, and
//! a stretch of the realm where a cliff turns a corner, laid as a chunk is.
//! `world::cliffs` is not here: nothing draws it in the isometric view, where
//! the rock faces stand at every drop.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite_render::AlphaMode2d;
use bevy::tasks::{block_on, poll_once};
use bevy_tasker::SpawnedTask;

use crate::front::Way;
use crate::iso::ground::{
    Blocks, Built, Face, GroundMaterial, Stack, TILE_BYTES, WallMaterial, lay, lay_over, rock_face,
    rocks, stone_card,
};
use crate::iso::{ground_at, scene};
use crate::museum::{Exhibit, Hall, Knob, Shown, Wing, open, plinth};
use crate::world::Ground;
use crate::world::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
use crate::world::water::{
    MASK_TILES, SCALE, SURFACE, Surface, Survey, WaterMaterial, open_sea, survey, wet_tile,
};

pub struct GroundPlugin;

impl Plugin for GroundPlugin {
    fn build(&self, app: &mut App) {
        // In `Update`, not on entering: a museum asked for at launch is
        // entered before `Startup` has built what these draw from, and the
        // height of the floor is the drainage's, which a frame never waits on.
        app.init_resource::<Pond>()
            .init_resource::<Cliff>()
            .add_systems(OnExit(Way::Museum), forget)
            .add_systems(
                Update,
                (
                    lay_tilesets.run_if(resource_exists::<Ground>),
                    (
                        raise_rocks.run_if(not(resource_exists::<Walls>)),
                        (cut_faces, dress_rocks).run_if(resource_exists::<Walls>),
                        climb
                            .run_if(resource_exists::<Walls>)
                            .run_if(resource_exists::<Stack>),
                    )
                        .chain(),
                    (pour_the_sea, fill_the_pond).run_if(resource_exists::<Surface>),
                )
                    .run_if(open)
                    .run_if(crate::world::ground_ready),
            );
    }
}

/// Plinths kept for the tilesets, so the rocks after them do not move when one
/// is added.
const TILESETS: usize = 16;

/// The rocks by the size `tools/kit` grew them at.
const SIZES: [(&str, &str); 5] = [
    ("pebble", "Pebbles"),
    ("small", "Small Rocks"),
    ("middling", "Middling Rocks"),
    ("big", "Big Rocks"),
    ("cluster", "Rock Clusters"),
];
const ROCKS: usize = TILESETS;
const FACES: usize = ROCKS + SIZES.len();

fn sea_at() -> usize {
    FACES + rareicon_world::ground::all().len()
}

/// One empty plinth past the sea: a pond is a chunk across, wider than the
/// wing's spacing.
fn pond_at() -> usize {
    sea_at() + 2
}

/// Clear of the pond, which reaches half a chunk round a middle half a chunk
/// off its plinth.
fn cliff_at() -> usize {
    pond_at() + 3
}

/// Tiles across the stretch of cliff shown, a plinth's width.
const CLIFF_SIDE: i32 = 16;

/// The widest a tileset's swatch is laid, in tiles: a grass set of every
/// three-tone corner runs to 81.
const MOST_ACROSS: usize = 9;

/// Tiles a face's block stands on, each way.
const BLOCK: f32 = 3.0;

const STONE: &str = "stone";
const TURN: &str = "turn";
const GROUND: &str = "ground";

#[derive(Resource)]
struct Walls(Handle<WallMaterial>);

#[derive(Component)]
struct Rock;

#[derive(Component)]
struct Tileset;

#[derive(Component)]
struct Block;

#[derive(Component)]
struct Sea;

#[derive(Resource, Default)]
enum Pond {
    #[default]
    Unlooked,
    Looking(SpawnedTask<Option<(ChunkCoord, Survey)>>),
    Looked,
}

#[derive(Resource, Default)]
enum Cliff {
    #[default]
    Unlooked,
    Looking(SpawnedTask<Option<(IVec2, i32, Blocks)>>),
    Looked,
}

fn tiles(at: Vec2) -> Vec2 {
    at / TILE_SIZE as f32
}

fn image(pixels: Vec<u8>, wide: u32, high: u32) -> Image {
    Image::new(
        Extent3d {
            width: wide,
            height: high,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// A flat lawn from `low` in tiles, `size` tiles across and deep, with `image`
/// laid over it north first, as a chunk's lawn is.
fn lawn(low: Vec2, size: Vec2, h: f32) -> Mesh {
    let mut lawn = Built::default();
    let at = |x: f32, y: f32| scene(low + size * Vec2::new(x, y), h);
    lawn.quad(
        [at(0.0, 0.0), at(1.0, 0.0), at(1.0, 1.0), at(0.0, 1.0)],
        Vec3::Y,
        [[1.0; 4]; 4],
    );
    lawn.uv
        .extend([[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
    lawn.mesh()
}

/// Every tile of a tileset, laid in rows over the grass's first as the ground
/// lays each layer over the ones below it.
fn swatch(set: &[u8], under: Option<&[u8]>, alpha: AlphaMode2d) -> (Vec<u8>, UVec2) {
    let count = set.len() / TILE_BYTES;
    let across = (count as f32).sqrt().ceil().clamp(1.0, MOST_ACROSS as f32) as usize;
    let down = count.div_ceil(across).min(MOST_ACROSS);
    let size = TILE_SIZE as usize;
    let wide = across * size;
    let mut pixels = vec![0u8; wide * down * size * 4];
    for nth in 0..(across * down).min(count) {
        let mut tile = [0u8; TILE_BYTES];
        if let Some(under) = under {
            tile.copy_from_slice(&under[..TILE_BYTES]);
        }
        lay_over(
            &mut tile,
            &set[nth * TILE_BYTES..(nth + 1) * TILE_BYTES],
            alpha,
        );
        let (ox, oy) = ((nth % across) * size, (nth / across) * size);
        for row in 0..size {
            let into = ((oy + row) * wide + ox) * 4;
            pixels[into..into + size * 4]
                .copy_from_slice(&tile[row * size * 4..(row + 1) * size * 4]);
        }
    }
    (pixels, UVec2::new(across as u32, down as u32))
}

fn lay_tilesets(
    mut commands: Commands,
    ground: Res<Ground>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut lawns: ResMut<Assets<GroundMaterial>>,
    laid: Query<(), With<Tileset>>,
) {
    if !laid.is_empty() {
        return;
    }
    let pixels = |images: &Assets<Image>, set: &Handle<Image>| {
        images.get(set).and_then(|image| image.data.clone())
    };
    let mut layers: Vec<_> = ground.0.iter().collect();
    layers.sort_by(|a, b| a.z.total_cmp(&b.z));
    let under = layers
        .first()
        .and_then(|floor| pixels(&images, &floor.tileset));
    for (n, layer) in layers.into_iter().enumerate().take(TILESETS) {
        let Some(set) = pixels(&images, &layer.tileset) else {
            continue;
        };
        let under = match layer.alpha {
            AlphaMode2d::Opaque => None,
            _ => under.as_deref(),
        };
        let (laid, size) = swatch(&set, under, layer.alpha);
        let texture = images.add(image(laid, size.x * TILE_SIZE, size.y * TILE_SIZE));
        let at = tiles(plinth(Wing::Ground, n));
        let size = size.as_vec2();
        let low = at - Vec2::new(size.x / 2.0, 0.0);
        commands.spawn((
            Hall,
            Exhibit {
                wing: Wing::Ground,
                n,
                name: layer.name.replace('-', " "),
                slug: layer.name.into(),
                sheet: String::new(),
            },
            Shown::still(),
            Tileset,
            Mesh3d(meshes.add(lawn(low, size, ground_at(at)))),
            MeshMaterial3d(lawns.add(GroundMaterial::new(texture, 0.0, None))),
        ));
    }
}

fn ground_knob() -> Knob {
    Knob {
        name: GROUND.into(),
        options: rareicon_world::ground::all()
            .iter()
            .map(|ground| ground.name.clone())
            .collect(),
        at: 0,
    }
}

/// Each stone of a size, by the name `tools/kit` packed it under less its turn.
fn stones_of(size: &str) -> Vec<String> {
    let mut stones: Vec<String> = rocks()
        .stones
        .keys()
        .filter_map(|key| key.rsplit_once('_'))
        .filter(|(stone, _)| stone.split('_').next() == Some(size))
        .map(|(stone, _)| stone.to_owned())
        .collect();
    stones.dedup();
    stones
}

fn turns_of(stone: &str) -> Vec<String> {
    rocks()
        .stones
        .keys()
        .filter_map(|key| key.rsplit_once('_'))
        .filter(|(of, _)| *of == stone)
        .map(|(_, turn)| turn.to_owned())
        .collect()
}

fn raise_rocks(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut walls: ResMut<Assets<WallMaterial>>,
) {
    let material = walls.add(WallMaterial::baked(&mut images, None));
    commands.insert_resource(Walls(material.clone()));
    for (size, (kind, name)) in SIZES.into_iter().enumerate() {
        let stones = stones_of(kind);
        let Some(first) = stones.first() else {
            continue;
        };
        let n = ROCKS + size;
        commands.spawn((
            Hall,
            Exhibit {
                wing: Wing::Ground,
                n,
                name: name.into(),
                slug: format!("rocks/{kind}"),
                sheet: "src/iso/rocks.png".into(),
            },
            Shown {
                knobs: vec![
                    Knob {
                        name: TURN.into(),
                        options: turns_of(first),
                        at: 0,
                    },
                    Knob {
                        name: STONE.into(),
                        options: stones,
                        at: 0,
                    },
                    ground_knob(),
                ],
                ..Shown::still()
            },
            Rock,
            Mesh3d::default(),
            MeshMaterial3d(material.clone()),
            NoFrustumCulling,
        ));
    }
}

fn dress_rocks(
    mut meshes: ResMut<Assets<Mesh>>,
    mut rocks_shown: Query<(&Exhibit, &Shown, &mut Mesh3d), (With<Rock>, Changed<Shown>)>,
) {
    for (exhibit, shown, mut mesh) in &mut rocks_shown {
        let Some(stone) = shown
            .knobs
            .iter()
            .find(|knob| knob.name == STONE)
            .and_then(|knob| knob.options.get(knob.at))
        else {
            continue;
        };
        let turn = shown
            .knobs
            .iter()
            .find(|knob| knob.name == TURN)
            .and_then(|knob| knob.options.get(knob.at))
            .map_or("t0", String::as_str);
        let Some(art) = rocks().stones.get(&format!("{stone}_{turn}")) else {
            continue;
        };
        let at = tiles(plinth(Wing::Ground, exhibit.n));
        let stone = rareicon_world::boulders::Boulder {
            at,
            radius: art.radius,
            tall: art.tall,
            seed: exhibit.n as u32,
        };
        let mut walls = Built::default();
        stone_card(
            &mut walls,
            &stone,
            art,
            ground_at(at),
            shown.knob(GROUND).unwrap_or(0),
        );
        mesh.0 = meshes.add(walls.mesh());
    }
}

/// A block of each ground standing a level above the floor, every side of it
/// a face, its top the grass's first tile.
#[allow(clippy::too_many_arguments)]
fn cut_faces(
    mut commands: Commands,
    walls: Res<Walls>,
    ground: Option<Res<Ground>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut lawns: ResMut<Assets<GroundMaterial>>,
    cut: Query<(), With<Block>>,
) {
    if !cut.is_empty() {
        return;
    }
    let grass = ground
        .as_ref()
        .and_then(|ground| ground.0.iter().min_by(|a, b| a.z.total_cmp(&b.z)))
        .and_then(|floor| images.get(&floor.tileset))
        .and_then(|image| image.data.clone())
        .map(|set| {
            let (across, wide) = (BLOCK as usize, TILE_SIZE as usize * 4);
            let mut top = Vec::with_capacity(TILE_BYTES * across * across);
            for line in 0..across * TILE_SIZE as usize {
                let row = line % TILE_SIZE as usize;
                for _ in 0..across {
                    top.extend_from_slice(&set[row * wide..(row + 1) * wide]);
                }
            }
            images.add(image(
                top,
                BLOCK as u32 * TILE_SIZE,
                BLOCK as u32 * TILE_SIZE,
            ))
        });
    let rise = rareicon_world::height::LEVEL_RISE as f32;
    for (nth, row) in rareicon_world::ground::all().iter().enumerate() {
        let n = FACES + nth;
        let at = tiles(plinth(Wing::Ground, n));
        let low = at - Vec2::new(BLOCK / 2.0, 0.0);
        let (floor, lip) = (ground_at(at), ground_at(at) + rise);
        let corner = |x: f32, y: f32| low + Vec2::new(x, y) * BLOCK;
        let mut cut = Built::default();
        for (face, (a, b, out)) in [
            (corner(1.0, 0.0), corner(0.0, 0.0), Vec2::NEG_Y),
            (corner(1.0, 1.0), corner(1.0, 0.0), Vec2::X),
            (corner(0.0, 1.0), corner(1.0, 1.0), Vec2::Y),
            (corner(0.0, 0.0), corner(0.0, 1.0), Vec2::NEG_X),
        ]
        .into_iter()
        .enumerate()
        {
            rock_face(
                &mut cut,
                Face {
                    a,
                    b,
                    lip: [lip; 2],
                    foot: [floor; 2],
                    out,
                    face,
                    ground: nth,
                    held: [true; 2],
                },
                |_| 0.0,
            );
        }
        let mut block = commands.spawn((
            Hall,
            Exhibit {
                wing: Wing::Ground,
                n,
                name: row.name.clone(),
                slug: row.r#ref.clone(),
                sheet: "src/iso/rock_face.png".into(),
            },
            Shown::still(),
            Block,
            Mesh3d(meshes.add(cut.mesh())),
            MeshMaterial3d(walls.0.clone()),
            NoFrustumCulling,
        ));
        if let Some(grass) = &grass {
            block.with_child((
                Mesh3d(meshes.add(lawn(low, Vec2::splat(BLOCK), lip))),
                MeshMaterial3d(lawns.add(GroundMaterial::new(grass.clone(), 0.0, None))),
            ));
        }
    }
}

/// Where the museum's water stands: `pond` is the corner of its mask in world
/// units, as the shader reads it.
fn water(
    surface: &Surface,
    dye: &crate::world::water::Dye,
    middle: Vec2,
    mask: Handle<Image>,
    sea: Handle<Image>,
    harbour: Option<Handle<Image>>,
) -> (WaterMaterial, Transform) {
    let corner = middle - Vec2::splat((MASK_TILES * TILE_SIZE) as f32 / 2.0);
    let material = WaterMaterial {
        pond: Vec4::new(corner.x, corner.y, SCALE, f32::from(harbour.is_some())),
        mask,
        plumes: dye.0.clone(),
        bed: surface.1.clone(),
        sea,
        harbour: harbour.unwrap_or_else(|| surface.4.clone()),
    };
    let at = tiles(middle);
    (
        material,
        Transform::from_translation(scene(at, ground_at(at) + SURFACE)),
    )
}

/// Open water, cut to the wing's spacing: its mask is the same everywhere.
fn pour_the_sea(
    mut commands: Commands,
    surface: Res<Surface>,
    dye: Res<crate::world::water::Dye>,
    mut materials: ResMut<Assets<WaterMaterial>>,
    poured: Query<(), With<Sea>>,
) {
    if !poured.is_empty() {
        return;
    }
    let n = sea_at();
    let share = Wing::Ground.spacing().x * 0.75 / crate::world::chunk::CHUNK_SPAN;
    let middle = plinth(Wing::Ground, n) + Vec2::Y * Wing::Ground.spacing().x * 0.375;
    let (material, at) = water(
        &surface,
        &dye,
        middle,
        surface.2.clone(),
        surface.3.clone(),
        None,
    );
    commands.spawn((
        Hall,
        Exhibit {
            wing: Wing::Ground,
            n,
            name: "Open Sea".into(),
            slug: "water".into(),
            sheet: String::new(),
        },
        Shown::still(),
        Sea,
        Mesh3d(surface.0.clone()),
        MeshMaterial3d(materials.add(material)),
        at.with_scale(Vec3::new(share, 1.0, share)),
        NoFrustumCulling,
    ));
}

/// Rings of chunks searched out from the realm's middle for a pond.
const SEARCHED: i32 = 24;

/// A pond with shore enough to see, rather than a puddle or a lake's middle.
const SHORE: std::ops::Range<f32> = 0.2..0.6;

fn a_pond() -> Option<(ChunkCoord, Survey)> {
    let tiles = (CHUNK_TILES * CHUNK_TILES) as f32;
    (0..=SEARCHED)
        .flat_map(|ring| {
            (-ring..=ring)
                .flat_map(move |y| (-ring..=ring).map(move |x| IVec2::new(x, y)))
                .filter(move |step| step.x.abs().max(step.y.abs()) == ring)
        })
        .map(ChunkCoord)
        .filter(|coord| !open_sea(*coord))
        .find(|coord| {
            let origin = coord.origin_tile();
            let wet = (0..CHUNK_TILES as i32)
                .flat_map(|y| (0..CHUNK_TILES as i32).map(move |x| IVec2::new(x, y)))
                .filter(|step| wet_tile(origin + *step))
                .count();
            SHORE.contains(&(wet as f32 / tiles))
        })
        .map(|coord| (coord, survey(coord)))
}

fn fill_the_pond(
    mut commands: Commands,
    mut pond: ResMut<Pond>,
    surface: Res<Surface>,
    dye: Res<crate::world::water::Dye>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<WaterMaterial>>,
) {
    let found = match &mut *pond {
        Pond::Unlooked => {
            *pond = Pond::Looking(bevy_tasker::spawn(async { a_pond() }));
            return;
        }
        Pond::Looking(task) => match block_on(poll_once(task)) {
            Some(found) => found,
            None => return,
        },
        Pond::Looked => return,
    };
    *pond = Pond::Looked;
    let Some((coord, Survey::Mask(found))) = found else {
        warn!("the museum found no pond in {SEARCHED} rings of the realm's middle");
        return;
    };
    let (mask, sea, harbour) = *found;
    let n = pond_at();
    let middle = plinth(Wing::Ground, n) + Vec2::Y * crate::world::chunk::CHUNK_SPAN / 2.0;
    let (material, at) = water(
        &surface,
        &dye,
        middle,
        images.add(mask),
        images.add(sea),
        harbour.map(|harbour| images.add(harbour)),
    );
    commands.spawn((
        Hall,
        Exhibit {
            wing: Wing::Ground,
            n,
            name: "Pond".into(),
            slug: format!("water/{},{}", coord.0.x, coord.0.y),
            sheet: String::new(),
        },
        Shown::still(),
        Mesh3d(surface.0.clone()),
        MeshMaterial3d(materials.add(material)),
        at,
        NoFrustumCulling,
    ));
}

/// The low corner of a stretch of the realm with a cliff turning a corner in
/// its middle, cut on the diagonal as the world cuts one, and its lowest
/// level. Near the realm's middle the land steps a level at a face, so this
/// is what the blocks of rock face do not show: a lip that wanders, a corner
/// chamfered, the scree and stones at its foot. Every tile of it and the ring
/// round it above the sea's level: a shore's corners are sunk by the water,
/// which the museum's flat floor answers instead.
fn a_cliff() -> Option<(IVec2, i32)> {
    let height = rareicon_world::height::height;
    let half = CLIFF_SIDE / 2;
    (0..=SEARCHED)
        .flat_map(|ring| {
            (-ring..=ring)
                .flat_map(move |y| (-ring..=ring).map(move |x| IVec2::new(x, y)))
                .filter(move |step| step.x.abs().max(step.y.abs()) == ring)
        })
        .map(ChunkCoord)
        .filter(|coord| !open_sea(*coord))
        .flat_map(|coord| {
            let origin = coord.origin_tile();
            (0..CHUNK_TILES as i32)
                .flat_map(move |y| (0..CHUNK_TILES as i32).map(move |x| origin + IVec2::new(x, y)))
        })
        .filter(|tile| rareicon_world::chamfer::cut(*tile).is_some())
        .find_map(|tile| {
            let low = tile - IVec2::splat(half);
            let lowest = (-1..=CLIFF_SIDE)
                .flat_map(|y| (-1..=CLIFF_SIDE).map(move |x| height(low + IVec2::new(x, y))))
                .min()?;
            (lowest > 0).then_some((low, lowest))
        })
}

fn climb(
    mut commands: Commands,
    mut cliff: ResMut<Cliff>,
    stack: Res<Stack>,
    walls: Res<Walls>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut lawns: ResMut<Assets<GroundMaterial>>,
) {
    let found = match &mut *cliff {
        Cliff::Unlooked => {
            let stack = stack.0.clone();
            // Building, as a chunk's job is: a corner is cut only clear of
            // the roads, and the stairs and paths it lays are theirs.
            *cliff = Cliff::Looking(bevy_tasker::spawn(async move {
                rareicon_world::settle::network::building(|| {
                    a_cliff().map(|(low, lowest)| (low, lowest, lay(low, CLIFF_SIDE, &stack)))
                })
            }));
            return;
        }
        Cliff::Looking(task) => match block_on(poll_once(task)) {
            Some(found) => found,
            None => return,
        },
        Cliff::Looked => return,
    };
    *cliff = Cliff::Looked;
    let Some((low, lowest, blocks)) = found else {
        warn!("the museum found no cliff in {SEARCHED} rings of the realm's middle");
        return;
    };
    let n = cliff_at();
    let at = tiles(plinth(Wing::Ground, n));
    let side = CLIFF_SIDE as f32;
    let moved = at - Vec2::new(side / 2.0, 0.0) - low.as_vec2();
    let lowered = ground_at(at) - (lowest * rareicon_world::height::LEVEL_RISE) as f32;
    let texels = CLIFF_SIDE as u32 * TILE_SIZE;
    let grass = images.add(image(blocks.grass, texels, texels));
    let mut cliff = commands.spawn((
        Hall,
        Exhibit {
            wing: Wing::Ground,
            n,
            name: "Cliff".into(),
            slug: format!(
                "cliff/{},{}",
                low.x + CLIFF_SIDE / 2,
                low.y + CLIFF_SIDE / 2
            ),
            sheet: "src/iso/rock_face.png".into(),
        },
        Shown::still(),
        Transform::from_translation(scene(moved, lowered)),
        Visibility::default(),
    ));
    // None is spawned empty, as a chunk's is not.
    if !blocks.walls.is_empty() {
        cliff.with_child((
            Mesh3d(meshes.add(blocks.walls.mesh())),
            MeshMaterial3d(walls.0.clone()),
            NoFrustumCulling,
        ));
    }
    if !blocks.lawn.is_empty() {
        cliff.with_child((
            Mesh3d(meshes.add(blocks.lawn.mesh())),
            MeshMaterial3d(lawns.add(GroundMaterial::new(grass, 0.0, None))),
            NoFrustumCulling,
        ));
    }
}

fn forget(mut commands: Commands, mut pond: ResMut<Pond>, mut cliff: ResMut<Cliff>) {
    *pond = Pond::default();
    *cliff = Cliff::default();
    commands.remove_resource::<Walls>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::platform::collections::HashSet;

    #[test]
    fn every_size_of_rock_has_stones_and_every_stone_its_turns() {
        let mut seen = 0;
        for (size, _) in SIZES {
            let stones = stones_of(size);
            assert!(!stones.is_empty(), "no {size} stones");
            for stone in &stones {
                assert!(!turns_of(stone).is_empty(), "{stone} has no turns");
                seen += turns_of(stone).len();
            }
        }
        assert_eq!(seen, rocks().stones.len(), "a stone is in no size");
    }

    #[test]
    fn no_two_ground_exhibits_share_a_plinth() {
        let plinths: Vec<usize> = (0..TILESETS)
            .chain((0..SIZES.len()).map(|size| ROCKS + size))
            .chain((0..rareicon_world::ground::all().len()).map(|nth| FACES + nth))
            .chain([sea_at(), pond_at(), cliff_at()])
            .collect();
        let unique: HashSet<usize> = plinths.iter().copied().collect();
        assert_eq!(unique.len(), plinths.len());
    }

    #[test]
    fn a_cliff_keeps_clear_of_the_pond_beside_it() {
        let gap = (cliff_at() - pond_at()) as f32 * Wing::Ground.spacing().x;
        let reach = crate::world::chunk::CHUNK_SPAN + (CLIFF_SIDE as u32 * TILE_SIZE) as f32 / 2.0;
        assert!(gap >= reach, "the cliff stands in the pond");
    }

    #[test]
    fn the_cliff_shown_turns_a_corner_above_the_sea_and_is_laid_with_its_faces() {
        let (low, lowest) = a_cliff().expect("a cliff near the realm's middle");
        let middle = low + IVec2::splat(CLIFF_SIDE / 2);
        assert!(lowest > 0, "laid on a shore");
        assert!(rareicon_world::chamfer::cut(middle).is_some());
        assert!(!lay(low, CLIFF_SIDE, &[]).walls.is_empty());
    }

    #[test]
    fn a_pond_keeps_clear_of_the_sea_beside_it() {
        let gap = (pond_at() - sea_at()) as f32 * Wing::Ground.spacing().x;
        let reach = crate::world::chunk::CHUNK_SPAN / 2.0 + Wing::Ground.spacing().x * 0.375;
        assert!(gap >= reach, "the pond laps over the sea");
    }

    #[test]
    fn a_swatch_shows_every_tile_of_a_small_set_and_is_square_enough() {
        let set = vec![255u8; TILE_BYTES * 16];
        let (pixels, size) = swatch(&set, None, AlphaMode2d::Opaque);
        assert_eq!(size, UVec2::new(4, 4));
        assert_eq!(pixels.len(), TILE_BYTES * 16);
    }
}
