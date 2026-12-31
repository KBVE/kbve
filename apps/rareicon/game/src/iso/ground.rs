//! The ground as blocks: every loaded chunk's tiles at their height, a wall
//! wherever one stands above its neighbour, and the grass laid over the tops.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use bevy::sprite_render::AlphaMode2d;
use std::sync::Arc;

use super::{corner, scene};
use crate::actor::blood::StainField;
use crate::scenery::built::shade::{self, Relief, Shade, ShadeView};
use crate::world::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
use crate::world::forge::Pending;

pub struct GroundPlugin;

impl Plugin for GroundPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<GroundMaterial>::default())
            .add_plugins(MaterialPlugin::<WallMaterial>::default())
            .init_resource::<Laid>()
            .init_resource::<Relief>()
            .init_resource::<Pending<Blocks>>()
            .add_systems(Startup, compile)
            .add_systems(Update, (stack, stream).chain())
            .add_systems(
                PostUpdate,
                (follow_the_shade, follow_the_blood, turn_the_lawn),
            );
    }
}

/// The lawn, or a tuft over it: what lies on the ground, and so takes the
/// shade of what is built round about.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(crate) struct GroundMaterial {
    #[texture(0)]
    #[sampler(1)]
    image: Handle<Image>,
    #[uniform(2)]
    mask: Vec4,
    #[texture(20)]
    field: Option<Handle<Image>>,
    #[uniform(21)]
    shade: ShadeView,
    #[texture(22)]
    blood: Option<Handle<Image>>,
    #[uniform(23)]
    blood_view: Vec4,
    #[uniform(24)]
    lawns: Lawns,
    /// [`super::globals`], for how far through the seasons the year is.
    #[texture(25, sample_type = "float", filterable = false)]
    globals: Handle<Image>,
}

/// Habitats the lawn's shader holds, and what it holds of each: the colours
/// the grassland's lawn is baked in, swapped for the habitat's own, then its
/// spring, autumn and winter tints.
const MOST_HABITATS: usize = 8;
const BAKED: usize = 7;
const HABITAT_COLOURS: usize = BAKED + 3;

/// What the lawn and its tufts are baked in, as `world::terrain` paints them,
/// and what each habitat of `docs/habitatdb` paints them as instead, in bytes
/// over a channel; a tint's share in its `w`.
#[derive(Clone, Copy, ShaderType)]
pub(super) struct Lawns {
    baked: [Vec4; BAKED],
    habitats: [Vec4; MOST_HABITATS * HABITAT_COLOURS],
}

impl Lawns {
    fn baked() -> Self {
        use crate::world::terrain::{DRY_GRASS, DRY_GRASS_TIP, PALETTE};
        let bytes = |rgb: [u8; 3]| Vec4::new(rgb[0] as f32, rgb[1] as f32, rgb[2] as f32, 1.0);
        let tufts = super::tufts::RAMP;
        let baked = [
            bytes(PALETTE[0]),
            bytes(PALETTE[1]),
            bytes(PALETTE[2]),
            bytes(DRY_GRASS),
            bytes(DRY_GRASS_TIP),
            bytes(tufts[0]),
            bytes(tufts[1]),
        ];
        let byte = |c: &rareicon_world::ground::Color| Vec4::new(c.r, c.g, c.b, 1.0) * 255.0;
        let mut habitats = [Vec4::ZERO; MOST_HABITATS * HABITAT_COLOURS];
        let all = rareicon_world::habitat::all();
        assert!(
            all.len() <= MOST_HABITATS,
            "more habitats than the lawn's shader holds"
        );
        for (at, habitat) in all.iter().enumerate() {
            let lawn = rareicon_world::habitat::lawn(habitat);
            let row = &mut habitats[at * HABITAT_COLOURS..(at + 1) * HABITAT_COLOURS];
            let colours = lawn
                .grass
                .iter()
                .chain(lawn.dry.iter())
                .chain(lawn.dry_tip.iter())
                .chain(lawn.tufts.iter().take(2));
            for (slot, colour) in row.iter_mut().zip(colours) {
                *slot = byte(colour);
            }
            for (slot, tint) in
                row[BAKED..]
                    .iter_mut()
                    .zip([&lawn.spring, &lawn.autumn, &lawn.winter])
            {
                let Some(tint) = tint else { continue };
                if let Some(toward) = &tint.toward {
                    *slot = byte(toward).truncate().extend(tint.mix);
                }
            }
        }
        Lawns { baked, habitats }
    }
}

impl GroundMaterial {
    /// `mask` is the alpha below which a texel is not there, nought for none.
    pub(crate) fn new(image: Handle<Image>, mask: f32, shade: Option<&Shade>) -> Self {
        GroundMaterial {
            image,
            mask: Vec4::new(mask, 0.0, 0.0, 0.0),
            field: shade.and_then(|shade| shade.field.clone()),
            shade: shade.map_or_else(ShadeView::default, |shade| shade.view),
            blood: None,
            blood_view: Vec4::ZERO,
            lawns: Lawns::baked(),
            globals: super::globals::GLOBALS,
        }
    }
}

impl Material for GroundMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        match self.mask.x > 0.0 {
            true => AlphaMode::Mask(self.mask.x),
            false => AlphaMode::Opaque,
        }
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

const SHADER: Handle<Shader> = uuid_handle!("a63c0e58-2d71-4b9f-8e14-57c9b2d0f3a6");

/// A wall's face: what each pixel of it is read off `rock_face.png`, which
/// `tools/kit` models in Blender, and painted in the region's colours, so it
/// runs on across tiles.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(crate) struct WallMaterial {
    #[texture(0)]
    rock_face: Handle<Image>,
    /// `rocks.png`: every boulder `tools/kit` grows in Blender, as tones.
    #[texture(1)]
    rocks: Handle<Image>,
    #[uniform(2)]
    grounds: Grounds,
    #[texture(20)]
    field: Option<Handle<Image>>,
    #[uniform(21)]
    shade: ShadeView,
    #[uniform(24)]
    lawns: Lawns,
    #[texture(25, sample_type = "float", filterable = false)]
    globals: Handle<Image>,
}

/// Grounds the wall's shader holds, and what it holds of each: rock in five
/// tones, its line, earth in five, moss in two, its share of moss, and its
/// face's bands from the lip down, at most four.
const MOST_GROUNDS: usize = 8;
const GROUND_COLOURS: usize = 18;
const BANDS_AT: usize = 14;
const MOST_BANDS: usize = 4;

/// Every ground of `docs/grounddb` as the wall's shader paints from it, in
/// bytes over a channel as the rows write them.
#[derive(Clone, Copy, ShaderType)]
struct Grounds {
    colours: [Vec4; MOST_GROUNDS * GROUND_COLOURS],
}

impl Grounds {
    fn baked() -> Self {
        let mut colours = [Vec4::ZERO; MOST_GROUNDS * GROUND_COLOURS];
        let byte = |c: &rareicon_world::ground::Color| Vec4::new(c.r, c.g, c.b, 1.0) * 255.0;
        let grounds = rareicon_world::ground::all();
        assert!(
            grounds.len() <= MOST_GROUNDS,
            "more grounds than the wall's shader holds"
        );
        for (at, ground) in grounds.iter().enumerate() {
            let row = &mut colours[at * GROUND_COLOURS..(at + 1) * GROUND_COLOURS];
            for (slot, colour) in row.iter_mut().zip(
                ground
                    .rock
                    .iter()
                    .chain(ground.rock_line.iter())
                    .chain(ground.earth.iter())
                    .chain(ground.moss.iter()),
            ) {
                *slot = byte(colour);
            }
            let moss = ground
                .stones
                .as_ref()
                .map_or(0.0, |stones| stones.moss_share);
            row[BANDS_AT - 1] = Vec4::new(moss, 0.0, 0.0, 0.0);
            assert!(
                ground.face.len() <= MOST_BANDS,
                "{}: more face bands than the wall's shader holds",
                ground.r#ref
            );
            for (slot, band) in row[BANDS_AT..].iter_mut().zip(&ground.face) {
                *slot = Vec4::new(band.layer as f32, band.from_share, band.from_tiles, 1.0);
            }
        }
        Grounds { colours }
    }
}

/// Every boulder's tones, as `tools/kit/pack_rocks.py` packed them.
fn baked_rocks() -> Image {
    Image::from_buffer(
        include_bytes!("rocks.png"),
        bevy::image::ImageType::Extension("png"),
        bevy::image::CompressedImageFormats::NONE,
        false,
        bevy::image::ImageSampler::nearest(),
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("rocks.png is baked into the build")
}

/// Each pixel of a face, as baked: what it is, its tone and its height.
fn baked_face() -> Image {
    Image::from_buffer(
        include_bytes!("rock_face.png"),
        bevy::image::ImageType::Extension("png"),
        bevy::image::CompressedImageFormats::NONE,
        false,
        bevy::image::ImageSampler::nearest(),
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("rock_face.png is baked into the build")
}

impl WallMaterial {
    pub(crate) fn baked(images: &mut Assets<Image>, shade: Option<&Shade>) -> Self {
        WallMaterial {
            rock_face: images.add(baked_face()),
            rocks: images.add(baked_rocks()),
            grounds: Grounds::baked(),
            field: shade.and_then(|shade| shade.field.clone()),
            shade: shade.map_or_else(ShadeView::default, |shade| shade.view),
            lawns: Lawns::baked(),
            globals: super::globals::GLOBALS,
        }
    }
}

impl Material for WallMaterial {
    fn fragment_shader() -> ShaderRef {
        WALL_SHADER.into()
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

const WALL_SHADER: Handle<Shader> = uuid_handle!("4e1d7a3c-9b52-4f08-a6c1-d3e85f2b7094");
const LAWN_SHADER: Handle<Shader> = uuid_handle!("7c3e5a91-2b4d-4e86-9f17-d05a8c6b3e42");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &LAWN_SHADER,
        crate::iso::wesl(include_str!("lawn.wesl"), "embedded://rareicon/lawn.wesl"),
    );
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(include_str!("ground.wesl"), "rareicon/iso/ground.wesl"),
    );
    let _ = shaders.insert(
        &WALL_SHADER,
        crate::iso::wesl(include_str!("wall.wesl"), "rareicon/iso/wall.wesl"),
    );
}

/// Every lawn, tuft and wall told the field as it is laid again and the sun
/// as it moves. Compared through `get` first: `get_mut` alone re-uploads.
fn follow_the_shade(
    shade: Option<Res<Shade>>,
    mut materials: ResMut<Assets<GroundMaterial>>,
    mut walls: ResMut<Assets<WallMaterial>>,
) {
    let Some(shade) = shade.filter(|shade| shade.is_changed()) else {
        return;
    };
    let stale: Vec<AssetId<GroundMaterial>> = materials
        .iter()
        .filter(|(_, drawn)| drawn.field != shade.field || drawn.shade != shade.view)
        .map(|(id, _)| id)
        .collect();
    for id in stale {
        if let Some(mut drawn) = materials.get_mut(id) {
            drawn.field = shade.field.clone();
            drawn.shade = shade.view;
        }
    }
    let stale: Vec<AssetId<WallMaterial>> = walls
        .iter()
        .filter(|(_, drawn)| drawn.field != shade.field || drawn.shade != shade.view)
        .map(|(id, _)| id)
        .collect();
    for id in stale {
        if let Some(mut drawn) = walls.get_mut(id) {
            drawn.field = shade.field.clone();
            drawn.shade = shade.view;
        }
    }
}

/// How far into spring, autumn and winter the year is, for the lawn: each
/// rising from nought at the turn into it to one at its middle and back,
/// summer the rest, so the four always come to one.
pub(crate) fn seasons(through: f32) -> Vec3 {
    let height = |middle: f32| {
        let off = (through - middle).rem_euclid(1.0);
        (1.0 - off.min(1.0 - off) * rareicon_world::clock::SEASONS as f32).max(0.0)
    };
    Vec3::new(height(0.125), height(0.625), height(0.875))
}

fn turn_the_lawn(
    calendar: Res<crate::world::calendar::Calendar>,
    clock: Res<crate::world::daylight::TimeOfDay>,
    mut globals: ResMut<super::globals::Globals>,
) {
    let turned = seasons(calendar.through(clock.clock)).extend(0.0);
    super::globals::Globals::set(&mut globals, super::globals::Slot::Season, turned);
}

/// As [`follow_the_shade`], for what was spilled; a lawn laid since takes it
/// at the next laying.
fn follow_the_blood(
    stains: Option<Res<StainField>>,
    mut materials: ResMut<Assets<GroundMaterial>>,
) {
    let Some(stains) = stains.filter(|stains| stains.is_changed()) else {
        return;
    };
    let stale: Vec<AssetId<GroundMaterial>> = materials
        .iter()
        .filter(|(_, drawn)| drawn.blood != stains.field || drawn.blood_view != stains.view)
        .map(|(id, _)| id)
        .collect();
    for id in stale {
        if let Some(mut drawn) = materials.get_mut(id) {
            drawn.blood = stains.field.clone();
            drawn.blood_view = stains.view;
        }
    }
}

/// The chunks whose ground is down, and what it was laid as.
#[derive(Resource, Default)]
pub(crate) struct Laid(pub(crate) HashMap<ChunkCoord, Vec<Entity>>);

/// The chunks whose ground is being built.
pub(crate) type Building = Pending<Blocks>;

/// The 2D ground's tile layers, bottom first, with their tilesets' pixels:
/// every one of them is laid into a chunk's one texture here, so the shore,
/// the sand, the paths and the pond bed are the ground's own.
pub(crate) struct Layer {
    tiles: fn(IVec2) -> Option<u16>,
    pixels: Arc<[u8]>,
    alpha: AlphaMode2d,
}

#[derive(Resource, Clone)]
pub(crate) struct Stack(pub(crate) Arc<Vec<Layer>>);

pub(crate) const TILE_BYTES: usize = (TILE_SIZE * TILE_SIZE * 4) as usize;

/// Once the ground's tilesets are built, which is at startup.
fn stack(
    mut commands: Commands,
    ground: Option<Res<crate::world::Ground>>,
    stacked: Option<Res<Stack>>,
    images: Res<Assets<Image>>,
) {
    let (Some(ground), None) = (ground, stacked) else {
        return;
    };
    let mut layers = Vec::new();
    for layer in &ground.0 {
        let Some(pixels) = images
            .get(&layer.tileset)
            .and_then(|image| image.data.clone())
        else {
            return;
        };
        layers.push((
            layer.z,
            Layer {
                tiles: layer.tiles,
                pixels: pixels.into(),
                alpha: layer.alpha,
            },
        ));
    }
    layers.sort_by(|a, b| a.0.total_cmp(&b.0));
    commands.insert_resource(Stack(Arc::new(
        layers.into_iter().map(|(_, layer)| layer).collect(),
    )));
}

/// One tile with every layer over it, rows north first.
fn laid_up(tile: IVec2, stack: &[Layer]) -> [u8; TILE_BYTES] {
    let mut out = [0u8; TILE_BYTES];
    for layer in stack {
        let Some(index) = (layer.tiles)(tile) else {
            continue;
        };
        let from = index as usize * TILE_BYTES;
        let Some(source) = layer.pixels.get(from..from + TILE_BYTES) else {
            continue;
        };
        lay_over(&mut out, source, layer.alpha);
    }
    out
}

pub(crate) fn lay_over(out: &mut [u8], source: &[u8], alpha: AlphaMode2d) {
    for (into, texel) in out
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(source.as_chunks::<4>().0)
    {
        match alpha {
            AlphaMode2d::Blend => {
                let a = texel[3] as u32;
                for c in 0..3 {
                    into[c] = ((texel[c] as u32 * a + into[c] as u32 * (255 - a)) / 255) as u8;
                }
                into[3] = into[3].max(texel[3]);
            }
            AlphaMode2d::Mask(cut) => {
                if texel[3] as f32 >= cut * 255.0 {
                    *into = [texel[0], texel[1], texel[2], 255];
                }
            }
            AlphaMode2d::Opaque => *into = [texel[0], texel[1], texel[2], 255],
        }
    }
}

#[derive(Default)]
pub(crate) struct Built {
    position: Vec<[f32; 3]>,
    normal: Vec<[f32; 3]>,
    colour: Vec<[f32; 4]>,
    pub(crate) uv: Vec<[f32; 2]>,
    uv_b: Vec<[f32; 2]>,
    index: Vec<u32>,
}

impl Built {
    pub(crate) fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    pub(crate) fn quad(&mut self, corners: [Vec3; 4], normal: Vec3, colour: [[f32; 4]; 4]) {
        let base = self.position.len() as u32;
        for (at, colour) in corners.iter().zip(colour) {
            self.position.push(at.to_array());
            self.normal.push(normal.to_array());
            self.colour.push(colour);
        }
        self.index
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    pub(crate) fn mesh(self) -> Mesh {
        let textured = !self.uv.is_empty();
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.position);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normal);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colour);
        if textured {
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uv);
        }
        if !self.uv_b.is_empty() {
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, self.uv_b);
        }
        mesh.insert_indices(Indices::U32(self.index));
        mesh
    }
}

/// One chunk, built off the frame.
pub(crate) struct Blocks {
    /// Every top but the stairs, drawn over the chunk's ground.
    pub(crate) lawn: Built,
    /// Where one tile stands above the next, the stones and the stairs: `uv`
    /// is along the wall and down from its lip, in tiles, and `uv_b` how far
    /// it drops and which way it faces.
    pub(crate) walls: Built,
    pub(crate) grass: Vec<u8>,
    relief: Vec<u8>,
}

/// Each side a wall can stand on: which way down it faces, its two corners
/// left to right as it is seen, and its normal in the scene.
const SIDES: [(IVec2, [(i32, i32); 2], Vec3); 4] = [
    (IVec2::NEG_Y, [(1, 0), (0, 0)], Vec3::Z),
    (IVec2::X, [(1, 1), (1, 0)], Vec3::X),
    (IVec2::Y, [(0, 1), (1, 1)], Vec3::NEG_Z),
    (IVec2::NEG_X, [(0, 0), (0, 1)], Vec3::NEG_X),
];

/// Columns a tile of wall is cut into along it, and rows a tile of drop.
const ACROSS: usize = 4;
const DOWN_A_TILE: f32 = 4.0;

/// How far the rock stands out over its foot and back under its lip, in
/// tiles. Out no further than a walker's feet keep from the wall, so nobody
/// is drawn standing in stone the walk rule let them reach.
const BULGE: f32 = 0.15;
const HOLLOW: f32 = 0.42;

/// Depth below the lip the rock takes to go from the lip's line to its own.
const LIP_HELD: f32 = 0.45;

/// How far a lip wanders out over the drop and back into the plateau, in
/// tiles. Back no further than a walker's feet keep from the edge, so nobody
/// on top is drawn standing over air.
const LIP_OUT: f32 = 0.3;
const LIP_IN: f32 = 0.2;

/// A tile corner's height as the edge toward `dir` meets it. A cut tile's two
/// edges round its low corner are at the low half's level, its other two at
/// its own, though both pairs share the corners the diagonal runs between.
fn edge_corner(tile: IVec2, (cx, cy): (i32, i32), dir: IVec2) -> f32 {
    match super::cut_at(tile) {
        Some(cut)
            if dir == IVec2::new(cut.low.x * 2 - 1, 0)
                || dir == IVec2::new(0, cut.low.y * 2 - 1) =>
        {
            cut.to as f32 * rareicon_world::height::LEVEL_RISE as f32
        }
        _ => corner(tile, cx, cy),
    }
}

/// The lip and foot heights of the wall on `tile`'s `dir` side, if one stands.
fn stands(tile: IVec2, dir: IVec2, [a, b]: [(i32, i32); 2]) -> Option<([f32; 2], [f32; 2])> {
    let next = tile + dir;
    let mine = [edge_corner(tile, a, dir), edge_corner(tile, b, dir)];
    let theirs = [
        edge_corner(next, (a.0 - dir.x, a.1 - dir.y), -dir),
        edge_corner(next, (b.0 - dir.x, b.1 - dir.y), -dir),
    ];
    (mine[0] > theirs[0] + 1e-4 || mine[1] > theirs[1] + 1e-4).then_some((mine, theirs))
}

/// How far a lip wanders at `along`, a distance down its wall in tiles.
fn wander(along: f32, seed: f32) -> f32 {
    let broad = rareicon_world::noise::field(Vec2::new(along * 0.55, seed));
    let fine = rareicon_world::noise::field(Vec2::new(along * 2.1, seed + 9.0));
    ((broad - 0.45) * 1.1 + (fine - 0.5) * 0.35).clamp(-LIP_IN, LIP_OUT)
}

/// How far the lip of the wall on `tile`'s `dir` side stands out from the
/// tile's edge, `t` of the way from its first corner to its second: the one
/// line the lawn's edge and the wall's top both follow, so neither leaves a
/// gap. Nought where the wall turns a corner.
fn lip_shift(tile: IVec2, dir: IVec2, ends: [(i32, i32); 2], t: f32) -> f32 {
    let [a, b] = ends.map(|(x, y)| (tile + IVec2::new(x, y)).as_vec2());
    let step = (b - a).as_ivec2();
    let turns = (t < 1e-4 && stands(tile - step, dir, ends).is_none())
        || (t > 1.0 - 1e-4 && stands(tile + step, dir, ends).is_none());
    if turns {
        return 0.0;
    }
    let at = a.lerp(b, t);
    let along = if dir.x == 0 { at.x } else { at.y };
    wander(along, dir.x as f32 * 31.0 + dir.y as f32 * 57.0 + 200.0)
}

/// A lawn whose tile has a wall on any side, as a grid with every vertex on a
/// walled edge moved to the lip's line.
fn lawn_edged(lawn: &mut Built, tile: IVec2, uv: impl Fn(Vec2) -> [f32; 2]) -> bool {
    let walled: Vec<_> = SIDES
        .into_iter()
        .filter(|(dir, ends, _)| stands(tile, *dir, *ends).is_some())
        .collect();
    if walled.is_empty() {
        return false;
    }
    let n = ACROSS;
    let point = |i: usize, j: usize| {
        let local = Vec2::new(i as f32, j as f32) / n as f32;
        let mut shift = Vec2::ZERO;
        for (dir, ends, _) in &walled {
            let [a, b] = ends.map(|(x, y)| Vec2::new(x as f32, y as f32));
            let off = (local - a).perp_dot(b - a);
            if off.abs() < 1e-4 {
                let t = (local - a).dot(b - a);
                shift += dir.as_vec2() * lip_shift(tile, *dir, *ends, t);
            }
        }
        let south = lerp(corner(tile, 0, 0), corner(tile, 1, 0), local.x);
        let north = lerp(corner(tile, 0, 1), corner(tile, 1, 1), local.x);
        let at = tile.as_vec2() + local;
        (scene(at + shift, lerp(south, north, local.y)), uv(at))
    };
    for j in 0..n {
        for i in 0..n {
            let corners = [
                point(i, j),
                point(i + 1, j),
                point(i + 1, j + 1),
                point(i, j + 1),
            ];
            lawn.quad(corners.map(|(at, _)| at), Vec3::Y, [[1.0; 4]; 4]);
            lawn.uv.extend(corners.map(|(_, uv)| uv));
        }
    }
    true
}

/// One run of rock between two lawns: from `a` to `b` on the ground, in tiles,
/// its lip and foot heights at each end, falling toward `out`.
pub(crate) struct Face {
    pub(crate) a: Vec2,
    pub(crate) b: Vec2,
    pub(crate) lip: [f32; 2],
    pub(crate) foot: [f32; 2],
    pub(crate) out: Vec2,
    pub(crate) face: usize,
    /// The ground it is cut into, as `rareicon_world::ground` indexes them.
    pub(crate) ground: usize,
    /// Whether each end meets another face turning a corner, where the two
    /// are held to the corner's own line or they pull apart.
    pub(crate) held: [bool; 2],
}

/// Tiles up from its foot the rock leans out over the ground, a slope of
/// earth and stone that meets the scree below it flush.
const APRON: f32 = 0.5;

/// A face as a grid of facets, each pushed out or back by where it is, so the
/// rock has lumps that catch the light and its foot is not a ruled line. Its
/// top follows `shift`, the line the lawn above it keeps to.
pub(crate) fn rock_face(walls: &mut Built, face: Face, shift: impl Fn(f32) -> f32) {
    let Face {
        a,
        b,
        lip,
        foot,
        out,
        face,
        ground,
        held,
    } = face;
    let normal = Vec3::new(out.x, 0.0, -out.y);
    let run = (b - a).normalize();
    // Screen pixels to a tile along this face, so the shader lays one of its
    // pixels on each of the screen's whichever way the face turns.
    let density = density(run);
    let along = |p: Vec2| p.dot(run);
    let drop = (lip[0] - foot[0]).max(lip[1] - foot[1]);
    let rows = (drop * DOWN_A_TILE).ceil().max(1.0) as usize;
    let seed = face as f32 * 17.0;
    let point = |i: usize, j: usize| {
        let t = i as f32 / ACROSS as f32;
        let ground = a.lerp(b, t);
        let top = lerp(lip[0], lip[1], t);
        let bottom = lerp(foot[0], foot[1], t);
        let down = (top - bottom) * j as f32 / rows as f32;
        let lip_out = shift(t);
        let lump = rareicon_world::noise::field(Vec2::new(along(ground) * 1.3, down * 1.6 + seed));
        // The face in stacked masses: bands of rock down it, each set out or
        // back from the next, and broken along it, so the steps between them
        // are ledges that catch the light and overhangs that do not.
        let tall =
            0.55 + 0.3 * rareicon_world::noise::field(Vec2::new(along(ground) * 0.4, seed + 50.0));
        let mass = IVec2::new(
            (down / tall).floor() as i32,
            (along(ground) * 0.6).floor() as i32 + face as i32 * 7,
        );
        let set = -rareicon_world::unit(rareicon_world::hash(mass)) * 0.38;
        let rock = lip_out.min(BULGE) + ((lump - 0.45) * 0.45 + set).clamp(-HOLLOW, BULGE);
        let mut pushed = lerp(
            lip_out,
            rock.clamp(-HOLLOW, BULGE.max(lip_out)),
            rareicon_world::noise::smoothstep(0.0, LIP_HELD, down),
        );
        let up = top - bottom - down;
        pushed = pushed.max(BULGE * (1.0 - up / APRON));
        if j == rows {
            // Back under the foot would open a hole the ground below has no
            // tile to fill.
            pushed = pushed.max(0.0);
        }
        if (i == 0 && held[0]) || (i == ACROSS && held[1]) {
            pushed = 0.0;
        }
        let at = scene(ground + out * pushed, top - down);
        (at, [along(ground), down], top - bottom, pushed)
    };
    for j in 0..rows {
        for i in 0..ACROSS {
            let corners = [
                point(i, j + 1),
                point(i + 1, j + 1),
                point(i + 1, j),
                point(i, j),
            ];
            let [p0, p1, _, p3] = corners.map(|(at, ..)| at);
            let mut facing = (p1 - p0).cross(p3 - p0).normalize_or(normal);
            if facing.dot(normal) < 0.0 {
                facing = -facing;
            }
            // Red is how far the rock stands out from the lip's line, about a
            // half, so the shader can darken what is set back; green the
            // face's pixels to a tile along it, over 32.
            let set = corners.map(|(.., pushed)| [pushed + 0.5, density / 32.0, 1.0, 1.0]);
            walls.quad(corners.map(|(at, ..)| at), facing, set);
            walls.uv.extend(corners.map(|(_, uv, ..)| uv));
            walls
                .uv_b
                .extend(corners.map(|(_, _, drop, _)| [drop, part(face as f32, ground)]));
        }
    }
}

/// The wall on `tile`'s `dir` side, if one stands.
fn wall(walls: &mut Built, tile: IVec2, dir: IVec2, ends: [(i32, i32); 2], face: usize) {
    let Some((lip, foot)) = stands(tile, dir, ends) else {
        return;
    };
    let [a, b] = ends.map(|(x, y)| (tile + IVec2::new(x, y)).as_vec2());
    let step = (b - a).as_ivec2();
    let face = Face {
        a,
        b,
        lip,
        foot,
        out: dir.as_vec2(),
        face,
        ground: rareicon_world::ground::index_at(tile),
        held: [
            stands(tile - step, dir, ends).is_none(),
            stands(tile + step, dir, ends).is_none(),
        ],
    };
    rock_face(walls, face, |t| lip_shift(tile, dir, ends, t));
}

/// A tile cut on its diagonal: its high half's lawn to the wandering lip, its
/// low half's at the level beside it, and the rock between, which lines up
/// with the next step's into one wall down a 45 degree edge.
fn chamfered(
    lawn: &mut Built,
    walls: &mut Built,
    tile: IVec2,
    cut: rareicon_world::chamfer::Cut,
    uv: impl Fn(Vec2) -> [f32; 2],
) {
    let rise = rareicon_world::height::LEVEL_RISE as f32;
    let (high, low) = (corner(tile, 0, 0), cut.to as f32 * rise);
    let at = |c: IVec2| tile.as_vec2() + c.as_vec2();
    let ends = [
        IVec2::new(cut.low.x, 1 - cut.low.y),
        IVec2::new(1 - cut.low.x, cut.low.y),
    ];
    let [a, b] = ends.map(at);
    let out = (at(cut.low) - (a + b) * 0.5).normalize();
    let seed = 300.0 + cut.low.x as f32 * 13.0 + cut.low.y as f32 * 29.0;
    let run = (b - a).normalize();
    // Held at both ends: each is a corner of the two lawns beside the cut as
    // well, and moving it opened a sliver between them.
    let shift = |t: f32| wander(a.lerp(b, t).dot(run), seed) * (std::f32::consts::PI * t).sin();
    let mut triangle = |corners: [Vec2; 3], h: f32| {
        let at = corners.map(|c| scene(c, h));
        lawn.quad([at[0], at[1], at[2], at[2]], Vec3::Y, [[1.0; 4]; 4]);
        let [u0, u1, u2] = corners.map(&uv);
        lawn.uv.extend([u0, u1, u2, u2]);
    };
    triangle([at(cut.low), a, b], low);
    let apex = at(IVec2::ONE - cut.low);
    for i in 0..ACROSS {
        let edge = |i: usize| {
            let t = i as f32 / ACROSS as f32;
            a.lerp(b, t) + out * shift(t)
        };
        triangle([apex, edge(i), edge(i + 1)], high);
    }
    let face = Face {
        a,
        b,
        lip: [high; 2],
        foot: [low; 2],
        out,
        face: 5,
        ground: rareicon_world::ground::index_at(tile),
        held: [-1, 1].map(|k| {
            super::cut_at(tile + (ends[1] - ends[0]) * k).is_none_or(|other| other.low != cut.low)
        }),
    };
    rock_face(walls, face, shift);
}

/// What `uv_b.y` says of a boulder to the wall's shader, past any face's.
const BOULDER: f32 = 8.0;

/// Steps of `uv_b.y` a ground takes: what a part is below it, which ground
/// it stands in above. Twin of the wall shader's `GROUND_STEP`.
const GROUND_STEP: f32 = 16.0;

/// What a part is, and the ground it stands in, as `uv_b.y` carries them.
fn part(kind: f32, ground: usize) -> f32 {
    kind + ground as f32 * GROUND_STEP
}

/// One stone of `rocks.png`, as `tools/kit/pack_rocks.py` packed it: where it
/// is in the atlas, where its foot falls in that, and its footprint and
/// height in tiles as Blender grew it.
#[derive(serde::Deserialize)]
pub(crate) struct StoneArt {
    rect: [u32; 4],
    foot: [i32; 2],
    pub(crate) radius: f32,
    pub(crate) tall: f32,
    /// A slab, a stone stood tall, a block, or a cluster of them: what a
    /// ground's recipe picks by.
    shape: String,
}

#[derive(serde::Deserialize)]
pub(crate) struct Rocks {
    density: f32,
    pub(crate) stones: std::collections::BTreeMap<String, StoneArt>,
}

pub(crate) fn rocks() -> &'static Rocks {
    static ROCKS: std::sync::LazyLock<Rocks> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("rocks.json"))
            .expect("rocks.json is baked into the build")
    });
    &ROCKS
}

/// The shape a stone of `ground`'s takes, by its recipe's shares and the
/// stone's seed: a ground of slabs sheds slabs.
fn shape_for(stone: &rareicon_world::boulders::Boulder) -> &'static str {
    let ground = rareicon_world::ground::at(stone.at.floor().as_ivec2());
    let roll = rareicon_world::unit(rareicon_world::hash(IVec2::new(stone.seed as i32, 31)));
    match ground.stones.as_ref() {
        Some(recipe) if roll < recipe.slab_share => "slab",
        Some(recipe) if roll < recipe.slab_share + recipe.tall_share => "tall",
        _ => "block",
    }
}

/// Of every stone of the shape its ground's recipe asks for whose footprint
/// is within a quarter of this one's, the one its seed picks; a cluster
/// stands for a block. Failing that any of its size, and failing that the
/// nearest: the nearest few alone put the same picture side by side.
fn art_for(stone: &rareicon_world::boulders::Boulder) -> &'static StoneArt {
    let all: Vec<&StoneArt> = rocks().stones.values().collect();
    let within = (stone.radius * 0.25).max(0.03);
    let sized = |art: &&StoneArt| (art.radius - stone.radius).abs() <= within;
    let shape = shape_for(stone);
    let fits = |art: &&StoneArt| art.shape == shape || (shape == "block" && art.shape == "cluster");
    let shaped: Vec<&StoneArt> = all.iter().copied().filter(sized).filter(fits).collect();
    if !shaped.is_empty() {
        return shaped[stone.seed as usize % shaped.len()];
    }
    let near: Vec<&StoneArt> = all.iter().copied().filter(sized).collect();
    if !near.is_empty() {
        return near[stone.seed as usize % near.len()];
    }
    all.into_iter()
        .min_by(|a, b| {
            (a.radius - stone.radius)
                .abs()
                .total_cmp(&(b.radius - stone.radius).abs())
        })
        .expect("rocks.json holds stones")
}

/// A boulder as Blender drew it: one upright card facing the camera, its
/// foot row on the ground at the stone's front, where the lowest pixel of
/// the stone truly is, so the picture lands on the stone's own place and
/// nothing of it sinks under the lawn. Painted in its region's rock.
fn boulder(walls: &mut Built, stone: rareicon_world::boulders::Boulder, floor: f32) {
    let ground = rareicon_world::ground::index_at(stone.at.floor().as_ivec2());
    stone_card(walls, &stone, art_for(&stone), floor, ground);
}

/// [`boulder`] with its picture and its ground already chosen.
pub(crate) fn stone_card(
    walls: &mut Built,
    stone: &rareicon_world::boulders::Boulder,
    art: &StoneArt,
    floor: f32,
    ground: usize,
) {
    let rocks = rocks();
    let view = super::view();
    let right = {
        let r = view * Vec3::X;
        Vec3::new(r.x, 0.0, r.z).normalize()
    };
    let toward_eye = {
        let f = view * Vec3::Z;
        Vec3::new(f.x, 0.0, f.z).normalize()
    };
    let pixel = rocks.density * super::K;
    let rise = pixel * (view * Vec3::Y).dot(Vec3::Y).max(1e-3);
    let [x, y, w, h] = art.rect.map(|v| v as f32);
    let [fx, fy] = art.foot.map(|v| v as f32);
    // Screen pixels down to a tile of ground toward the camera.
    let ground_down = pixel * (view.inverse() * toward_eye).y.abs();
    // Each its own: a few rows sunk under the lawn, a step lighter or darker,
    // more or less moss; so a picture used twice is not the same stone twice.
    let roll =
        |salt: i32| rareicon_world::unit(rareicon_world::hash(IVec2::new(stone.seed as i32, salt)));
    let sunk = sunk_rows(stone, h);
    let shift = (roll(22) * 3.0).floor() - 1.0;
    let moss = roll(23);
    let front =
        scene(stone.at, floor) + toward_eye * ((h - fy) / ground_down) - Vec3::Y * (sunk / rise);
    let at = |px: f32, py: f32| front + right * ((px - fx) / pixel) + Vec3::Y * ((h - py) / rise);
    walls.quad(
        [at(0.0, h), at(w, h), at(w, 0.0), at(0.0, 0.0)],
        toward_eye,
        [[0.5 + shift * 0.25, moss, 1.0, 1.0]; 4],
    );
    walls
        .uv
        .extend([[x, y + h], [x + w, y + h], [x + w, y], [x, y]]);
    let kind = part(BOULDER, ground);
    walls.uv_b.extend([
        [-sunk, kind],
        [-sunk, kind],
        [h - sunk, kind],
        [h - sunk, kind],
    ]);
}

/// Rows of a stone's picture sunk under the lawn: its own, from its seed.
fn sunk_rows(stone: &rareicon_world::boulders::Boulder, h: f32) -> f32 {
    let roll = rareicon_world::unit(rareicon_world::hash(IVec2::new(stone.seed as i32, 21)));
    (roll * 0.18 * h).floor()
}

/// The footprint and height a stone is drawn at, in tiles, less what of it
/// is sunk: what its shade is thrown from, so a tall stone throws a long
/// shadow and a flat slab hardly any.
fn drawn_size(stone: &rareicon_world::boulders::Boulder) -> (f32, f32) {
    let art = art_for(stone);
    let rise = rocks().density * super::K * (super::view() * Vec3::Y).y.max(1e-3);
    let sunk = sunk_rows(stone, art.rect[3] as f32) / rise;
    (art.radius, (art.tall - sunk).max(0.05))
}

/// Where a stone comes to rest: on the ground, or on the shoulder of a bigger
/// one laid before it on the same tile that it lands on.
fn resting(
    stone: &rareicon_world::boulders::Boulder,
    under: &[rareicon_world::boulders::Boulder],
) -> f32 {
    let ground = super::realm_ground_at(stone.at);
    under
        .iter()
        .filter(|big| big.radius > stone.radius)
        .filter_map(|big| {
            let d = big.at.distance(stone.at) / big.radius;
            (d < 0.7).then(|| ground + big.tall * (1.0 - d * d).sqrt() * 0.8)
        })
        .fold(ground, f32::max)
}

/// Tiles out from a flight its ground is worn.
const TRODDEN_REACH: f32 = 0.7;

/// The lawn round a flight of stairs worn to earth where feet come off it and
/// the hillside has slumped against it, so the stone does not stand on the
/// grass like a thing set down there.
fn trodden(pixels: &mut [u8; TILE_BYTES], tile: IVec2) {
    use crate::world::terrain::{DIRT_PEBBLE_SHADOW, DIRT_SHADOW};
    let flights: Vec<IVec2> = (-1..=1)
        .flat_map(|dy| (-1..=1).map(move |dx| tile + IVec2::new(dx, dy)))
        .filter(|at| *at != tile && rareicon_world::flight_at(*at).is_some())
        .collect();
    if flights.is_empty() {
        return;
    }
    let size = TILE_SIZE as i32;
    for row in 0..size {
        for column in 0..size {
            let inside =
                Vec2::new(column as f32 + 0.5, size as f32 - row as f32 - 0.5) / size as f32;
            let at = tile.as_vec2() + inside;
            let near = flights
                .iter()
                .map(|f| (at - at.clamp(f.as_vec2(), f.as_vec2() + Vec2::ONE)).length())
                .fold(f32::MAX, f32::min);
            let wear = (1.0 - near / TRODDEN_REACH).clamp(0.0, 1.0);
            let texel = tile * size + IVec2::new(column, size - 1 - row);
            let roll = rareicon_world::unit(rareicon_world::hash(texel + IVec2::new(-77, 1201)));
            if roll >= wear * 0.85 {
                continue;
            }
            let into = ((row * size + column) * 4) as usize;
            let px = &mut pixels[into..into + 3];
            if roll < wear * 0.06 {
                px.copy_from_slice(&DIRT_PEBBLE_SHADOW);
            } else {
                for (c, earth) in px.iter_mut().zip(DIRT_SHADOW) {
                    *c = (*c as f32 + (earth as f32 - *c as f32) * wear * 0.7) as u8;
                }
            }
        }
    }
}

/// Tiles out from a stone's edge its scree reaches into the lawn.
const SCREE_REACH: f32 = 0.9;

/// Worn earth and gravel round a pile, thinning into the lawn, with loose
/// pebbles on it: what says the stones came down here rather than were set
/// on the grass. Painted, so nothing on it is walked round.
fn scree(pixels: &mut [u8; TILE_BYTES], tile: IVec2, near: &[rareicon_world::boulders::Boulder]) {
    use crate::world::terrain::{DIRT_PEBBLE, DIRT_PEBBLE_SHADOW, DIRT_SHADOW};
    if near.is_empty() {
        return;
    }
    let size = TILE_SIZE as i32;
    for row in 0..size {
        for column in 0..size {
            let inside =
                Vec2::new(column as f32 + 0.5, size as f32 - row as f32 - 0.5) / size as f32;
            let at = tile.as_vec2() + inside;
            let ground = super::realm_ground_at(at);
            // Stones fall; none of their gravel climbs back onto the lip.
            let edge = near
                .iter()
                .filter(|stone| ground <= super::realm_ground_at(stone.at) + 0.25)
                .map(|stone| stone.at.distance(at) - stone.radius)
                .fold(f32::MAX, f32::min);
            let reach = (1.0 - edge / SCREE_REACH).clamp(0.0, 1.0);
            if reach <= 0.0 {
                continue;
            }
            let texel = tile * size + IVec2::new(column, size - 1 - row);
            let roll = rareicon_world::unit(rareicon_world::hash(texel + IVec2::new(4099, 77)));
            let worn = rareicon_world::unit(rareicon_world::hash(texel + IVec2::new(-31, 9001)));
            let into = ((row * size + column) * 4) as usize;
            let px = &mut pixels[into..into + 3];
            let gravel = reach * reach;
            if roll < gravel * 0.08 {
                px.copy_from_slice(&DIRT_PEBBLE);
            } else if roll < gravel * 0.16 {
                px.copy_from_slice(&DIRT_PEBBLE_SHADOW);
            } else if worn < reach * 0.9 {
                for (c, earth) in px.iter_mut().zip(DIRT_SHADOW) {
                    *c = (*c as f32 + (earth as f32 - *c as f32) * reach * 0.8) as u8;
                }
            }
        }
    }
}

/// Screen pixels to a tile along `run`, a direction on the ground: what the
/// wall's shader lays one of its pixels on each of.
fn density(run: Vec2) -> f32 {
    let across = scene(run, 0.0);
    let view = super::view();
    Vec2::new(across.dot(view * Vec3::X), across.dot(view * Vec3::Y)).length() * super::K
}

/// Steps a tile of a flight is cut into: a quarter of a tile up and along.
const STEPS: usize = 4;

/// What `uv_b.y` says of a flight to the wall's shader.
const FLIGHT: f32 = 6.0;

/// Slabs a step is laid in across a tile, and the share of them broken and
/// sunk, by how much of a step: never so far off the slope the walk rule
/// climbs that a body is drawn floating over one.
const SLABS: usize = 3;

/// Steps a flight's open side comes down by at most, and how far out each
/// one stands, in tiles.
const WINGS: usize = 3;
const WING: f32 = 0.2;
const BROKEN_SHARE: f32 = 0.12;
const SUNK_STEP: f32 = 0.45;

/// What vertex red says of a part of a flight; twins of the wall shader's.
const WHOLE_PART: f32 = 0.5;
const BROKEN_PART: f32 = 0.25;
const FOOT_PART: f32 = 0.75;
const HEAD_PART: f32 = 0.9;

/// One tile of a flight of stairs as the steps it is: a tread and the riser
/// in front of it each, banks of earth down its open sides. Laid on the slope
/// the walk rule climbs, a tread never more than half a step off it.
fn flight(walls: &mut Built, tile: IVec2, stair: rareicon_world::Stair) {
    let flight_part = part(FLIGHT, rareicon_world::ground::index_at(tile));
    let down = stair.descent.down();
    let d = down.as_vec2();
    let side = d.perp().abs();
    let centre = tile.as_vec2() + Vec2::splat(0.5);
    let high = super::realm_ground_at(centre - d * (0.5 + stair.down as f32));
    let low = super::realm_ground_at(centre + d * (1.5 - stair.down as f32));
    let flight_long = 2.0;
    let height = |u: f32| lerp(high, low, (u / flight_long).clamp(0.0, 1.0));
    let row = stair.down as f32;
    let across = density(side) / 32.0;
    let at = |u: f32, x: f32, h: f32| scene(centre - d * 0.5 + d * (u - row) + side * (x - 0.5), h);
    // Blue is where across the whole flight a vertex stands, nought to one,
    // so its edges can be grown over; alpha nought for a side's bank.
    let wide = rareicon_world::STAIR_WIDE as f32;
    let spot = |x: f32| (stair.across as f32 + x) / wide;
    let lengthways = density(d) / 32.0;
    // Red says what a part is to the shader: a whole slab, a broken one, the
    // riser at the flight's foot, or the one at its head.
    let mut panel = |corners: [Vec3; 4],
                     normal: Vec3,
                     uv: [[f32; 2]; 4],
                     xs: [f32; 4],
                     part: f32,
                     bank: bool| {
        let pixels = if bank { lengthways } else { across };
        let colour = xs.map(|x| [part, pixels, spot(x), if bank { 0.0 } else { 1.0 }]);
        walls.quad(corners, normal, colour);
        walls.uv.extend(uv);
        walls.uv_b.extend([[high - low, flight_part]; 4]);
    };
    let along = |x: f32| (tile.as_vec2() + side * x).dot(side);
    let step = 1.0 / STEPS as f32;
    let open = |toward: Vec2| {
        rareicon_world::flight_at((centre + toward).floor().as_ivec2())
            .is_none_or(|next| next.descent != stair.descent)
    };
    let scene_down = Vec3::new(d.x, 0.0, -d.y);
    let scene_side = Vec3::new(side.x, 0.0, -side.y);
    // The flight's own corner, so every tile of it agrees on which slab broke.
    let anchor = tile - down * stair.down as i32 - side.as_ivec2() * stair.across as i32;
    let last = 2 * STEPS as i32 - 1;
    let broken = |g: i32, c: i32| {
        g > 0
            && g < last
            && rareicon_world::unit(rareicon_world::hash(
                anchor * 31 + IVec2::new(g * 7 + c, c * 13 + g),
            )) < BROKEN_SHARE
    };
    let sunk = |g: i32, c: i32| if broken(g, c) { step * SUNK_STEP } else { 0.0 };
    for k in 0..STEPS {
        let g = stair.down as i32 * STEPS as i32 + k as i32;
        let u0 = row + k as f32 * step;
        let u1 = u0 + step;
        let nominal = height(u0 + step * 0.5);
        for j in 0..SLABS {
            let (x0, x1) = (j as f32 / SLABS as f32, (j + 1) as f32 / SLABS as f32);
            let c = stair.across as i32 * SLABS as i32 + j as i32;
            let tread = nominal - sunk(g, c);
            let above = if g == 0 {
                high
            } else {
                height(u0 - step * 0.5) - sunk(g - 1, c)
            };
            let part = if broken(g, c) {
                BROKEN_PART
            } else {
                WHOLE_PART
            };
            panel(
                [
                    at(u0, x0, tread),
                    at(u0, x1, tread),
                    at(u1, x1, tread),
                    at(u1, x0, tread),
                ],
                Vec3::Y,
                [
                    [along(x0), u0],
                    [along(x1), u0],
                    [along(x1), u1],
                    [along(x0), u1],
                ],
                [x0, x1, x1, x0],
                part,
                false,
            );
            let (riser, uv) = match g {
                0 => (
                    HEAD_PART,
                    [
                        [along(x0), high - tread],
                        [along(x1), high - tread],
                        [along(x1), 0.0],
                        [along(x0), 0.0],
                    ],
                ),
                _ if broken(g, c) || broken(g - 1, c) => (
                    BROKEN_PART,
                    [
                        [along(x0), u0],
                        [along(x1), u0],
                        [along(x1), u0],
                        [along(x0), u0],
                    ],
                ),
                _ => (
                    WHOLE_PART,
                    [
                        [along(x0), u0],
                        [along(x1), u0],
                        [along(x1), u0],
                        [along(x0), u0],
                    ],
                ),
            };
            panel(
                [
                    at(u0, x0, tread),
                    at(u0, x1, tread),
                    at(u0, x1, above),
                    at(u0, x0, above),
                ],
                scene_down,
                uv,
                [x0, x1, x1, x0],
                riser,
                false,
            );
            if g == last {
                panel(
                    [
                        at(u1, x0, low),
                        at(u1, x1, low),
                        at(u1, x1, tread),
                        at(u1, x0, tread),
                    ],
                    scene_down,
                    [
                        [along(x0), 0.0],
                        [along(x1), 0.0],
                        [along(x1), tread - low],
                        [along(x0), tread - low],
                    ],
                    [x0, x1, x1, x0],
                    FOOT_PART,
                    false,
                );
            }
            // Where the next slab across stands at another height, the side
            // of the higher one, or the break would be a hole.
            if j + 1 < SLABS || !open(side) {
                let next = nominal - sunk(g, c + 1);
                if (next - tread).abs() > 1e-4 {
                    let (top, bottom) = (tread.max(next), tread.min(next));
                    let facing = if next < tread {
                        scene_side
                    } else {
                        -scene_side
                    };
                    panel(
                        [
                            at(u0, x1, bottom),
                            at(u1, x1, bottom),
                            at(u1, x1, top),
                            at(u0, x1, top),
                        ],
                        facing,
                        [
                            [along(x1), u0],
                            [along(x1), u1],
                            [along(x1), u1],
                            [along(x1), u0],
                        ],
                        [x1; 4],
                        BROKEN_PART,
                        false,
                    );
                }
            }
        }
        let tread = nominal;
        for (x, toward) in [(0.0, -side), (1.0, side)] {
            if !open(toward) {
                continue;
            }
            // Where the ground beside stands lower than the tread, the step
            // turns the corner and comes down to it that way too, as the walk
            // rule lets a body step on from the side.
            let beside = super::realm_ground_at(
                centre - d * 0.5 + d * (u0 + step * 0.5 - row) + toward * 0.6,
            );
            let rise = (high - low) / (2.0 * STEPS as f32);
            let drop = tread - beside;
            if drop > rise * 0.6 {
                let wings = ((drop / rise).ceil() as usize).min(WINGS);
                let out = Vec3::new(toward.x, 0.0, -toward.y);
                for i in 1..wings {
                    let h = tread - drop * i as f32 / wings as f32;
                    let (inner, outer) = (
                        x + toward.dot(side) * WING * (i - 1) as f32,
                        x + toward.dot(side) * WING * i as f32,
                    );
                    let at_x = |u: f32, xx: f32, hh: f32| at(u, xx, hh);
                    panel(
                        [
                            at_x(u0, inner, h),
                            at_x(u0, outer, h),
                            at_x(u1, outer, h),
                            at_x(u1, inner, h),
                        ],
                        Vec3::Y,
                        [
                            [along(inner), u0],
                            [along(outer), u0],
                            [along(outer), u1],
                            [along(inner), u1],
                        ],
                        [0.5; 4],
                        WHOLE_PART,
                        false,
                    );
                    panel(
                        [
                            at_x(u0, outer, beside),
                            at_x(u1, outer, beside),
                            at_x(u1, outer, h),
                            at_x(u0, outer, h),
                        ],
                        out,
                        [
                            [along(outer), u0],
                            [along(outer), u1],
                            [along(outer), u1],
                            [along(outer), u0],
                        ],
                        [0.5; 4],
                        WHOLE_PART,
                        false,
                    );
                    panel(
                        [
                            at_x(u1, inner, beside),
                            at_x(u1, outer, beside),
                            at_x(u1, outer, h),
                            at_x(u1, inner, h),
                        ],
                        scene_down,
                        [
                            [along(inner), u1],
                            [along(outer), u1],
                            [along(outer), u1],
                            [along(inner), u1],
                        ],
                        [0.5; 4],
                        WHOLE_PART,
                        false,
                    );
                }
            }
            // Down to the flight's own foot or the ground beside, whichever
            // is lower: short of either, what lay past it showed through.
            let foot = low.min(tread - step).min(beside) - 0.05;
            panel(
                [
                    at(u0, x, foot),
                    at(u1, x, foot),
                    at(u1, x, tread),
                    at(u0, x, tread),
                ],
                Vec3::new(toward.x, 0.0, -toward.y),
                // Along the flight and down from its tread, for its earth.
                [[u0, tread - foot], [u1, tread - foot], [u1, 0.0], [u0, 0.0]],
                [x; 4],
                WHOLE_PART,
                true,
            );
        }
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn build(coord: ChunkCoord, stack: &[Layer]) -> Blocks {
    lay(coord.origin_tile(), CHUNK_TILES as i32, stack)
}

/// The `side` tiles square from `origin`, built as a chunk is.
pub(crate) fn lay(origin: IVec2, side: i32, stack: &[Layer]) -> Blocks {
    let texels = side as usize * TILE_SIZE as usize;
    let mut grass = vec![0u8; texels * texels * 4];
    let mut lawn = Built::default();
    let mut walls = Built::default();
    let mut stones = Vec::new();
    // The stones of the chunk and a tile round it, so the scree at a chunk's
    // edge knows of the pile just over it.
    let piles: HashMap<IVec2, Vec<rareicon_world::boulders::Boulder>> = (-1..=side)
        .flat_map(|y| (-1..=side).map(move |x| origin + IVec2::new(x, y)))
        .map(|tile| (tile, rareicon_world::boulders::on(tile).collect::<Vec<_>>()))
        .filter(|(_, on)| !on.is_empty())
        .collect();

    for y in 0..side {
        for x in 0..side {
            let tile = origin + IVec2::new(x, y);
            let at = |cx: i32, cy: i32| {
                scene((tile + IVec2::new(cx, cy)).as_vec2(), corner(tile, cx, cy))
            };
            // Counter-clockwise from above: south-west, south-east, north-east, north-west.
            let top = [at(0, 0), at(1, 0), at(1, 1), at(0, 1)];
            if let Some(stair) = rareicon_world::flight_at(tile) {
                flight(&mut walls, tile, stair);
            } else {
                let uv = |at: Vec2| {
                    let local = at - origin.as_vec2();
                    [local.x / side as f32, 1.0 - local.y / side as f32]
                };
                if let Some(cut) = super::cut_at(tile) {
                    chamfered(&mut lawn, &mut walls, tile, cut, uv);
                } else if !lawn_edged(&mut lawn, tile, uv) {
                    lawn.quad(top, Vec3::Y, [[1.0; 4]; 4]);
                    for (cx, cy) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                        lawn.uv.push([
                            (x + cx) as f32 / side as f32,
                            1.0 - (y + cy) as f32 / side as f32,
                        ]);
                    }
                }
                let mut pixels = laid_up(tile, stack);
                let near: Vec<_> = (-1..=1)
                    .flat_map(|dy| (-1..=1).map(move |dx| tile + IVec2::new(dx, dy)))
                    .filter_map(|at| piles.get(&at))
                    .flatten()
                    .copied()
                    .collect();
                scree(&mut pixels, tile, &near);
                trodden(&mut pixels, tile);
                let size = TILE_SIZE as usize;
                // The chunk's texture runs north first, as an image does.
                let (ox, oy) = (x as usize * size, (side - 1 - y) as usize * size);
                for row in 0..size {
                    let from = row * size * 4;
                    let into = ((oy + row) * texels + ox) * 4;
                    grass[into..into + size * 4].copy_from_slice(&pixels[from..from + size * 4]);
                }
            }

            // A flight's long sides onto the hillside are its own: the steps
            // come round its corners and its banks are earth, not a cliff's
            // face. Its head and foot, and where it meets another flight,
            // keep the wall the ground would stand there.
            let flight = rareicon_world::flight_at(tile);
            for (face, (dir, ends, _)) in SIDES.into_iter().enumerate() {
                let onto_hillside = flight.is_some_and(|stair| {
                    stair.descent.down().dot(dir) == 0
                        && rareicon_world::flight_at(tile + dir).is_none()
                });
                if !onto_hillside {
                    wall(&mut walls, tile, dir, ends, face);
                }
            }
            let first = stones.len();
            for stone in piles.get(&tile).into_iter().flatten().copied() {
                boulder(&mut walls, stone, resting(&stone, &stones[first..]));
                stones.push(stone);
            }
        }
    }
    let drawn: Vec<(Vec2, f32, f32)> = stones
        .iter()
        .map(|stone| {
            let (radius, tall) = drawn_size(stone);
            (stone.at, radius, tall)
        })
        .collect();
    let per = shade::PER_TILE as i32;
    let wide = side * per;
    let mut relief = Vec::with_capacity((wide * wide * 3) as usize);
    let habitats: Vec<u8> = (0..side * side)
        .map(|at| {
            rareicon_world::habitat::index_at(origin + IVec2::new(at % side, at / side)) as u8
        })
        .collect();
    for y in 0..wide {
        for x in 0..wide {
            let tile = origin + IVec2::new(x, y) / per;
            let habitat = habitats[((y / per) * side + x / per) as usize];
            let f = (Vec2::new((x % per) as f32, (y % per) as f32) + 0.5) / per as f32;
            let at = tile.as_vec2() + f;
            let ground = super::realm_ground_at(at);
            let top = drawn
                .iter()
                .filter_map(|(at_stone, radius, tall)| {
                    let d = at_stone.distance(at) / radius;
                    (d < 0.9).then(|| ground + tall * (1.0 - d * d).sqrt())
                })
                .fold(ground, f32::max);
            relief.extend([shade::level(top), shade::level(ground), habitat]);
        }
    }
    Blocks {
        lawn,
        walls,
        grass,
        relief,
    }
}

const AT_ONCE: usize = 2;

fn stream(
    mut commands: Commands,
    loaded: Res<crate::world::LoadedChunks>,
    mut laid: ResMut<Laid>,
    mut relief: ResMut<Relief>,
    mut building: ResMut<Pending<Blocks>>,
    stack: Option<Res<Stack>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
    mut faces: ResMut<Assets<WallMaterial>>,
    mut face: Local<Option<Handle<WallMaterial>>>,
    shade: Option<Res<Shade>>,
    player: Query<&Transform, With<crate::actor::player::Player>>,
    pan: Res<crate::actor::camera::Pan>,
) {
    if !loaded.is_changed() && building.in_flight() == 0 && laid.0.len() == loaded.0.len() {
        return;
    }
    laid.0.retain(|coord, entities| {
        let keep = loaded.0.contains(coord);
        if !keep {
            relief.0.remove(coord);
            for entity in entities.drain(..) {
                commands.entity(entity).despawn();
            }
        }
        keep
    });
    let Some(stack) = stack else { return };
    // A few at a time, nearest first: every one at once takes every core, and
    // the frame waits on them as a chunk is crossed.
    let here = player.single().map_or(ChunkCoord(IVec2::ZERO), |at| {
        ChunkCoord::from_world(at.translation.truncate() + pan.0)
    });
    let mut wanted: Vec<ChunkCoord> = loaded
        .0
        .iter()
        .filter(|coord| !laid.0.contains_key(*coord) && !building.building(**coord))
        .copied()
        .collect();
    wanted.sort_by_key(|coord| here.ring_distance(*coord));
    for coord in wanted
        .into_iter()
        .take(AT_ONCE.saturating_sub(building.in_flight()))
    {
        let stack = stack.0.clone();
        building.start(coord, move || build(coord, &stack));
    }
    for (coord, blocks) in building.collect(crate::world::forge::COLLECT_BUDGET) {
        if !loaded.0.contains(&coord) {
            continue;
        }
        let texels = CHUNK_TILES * TILE_SIZE;
        let grass = images.add(Image::new(
            Extent3d {
                width: texels,
                height: texels,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            blocks.grass,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        ));
        // None is spawned empty: the renderer skips allocating a mesh with
        // no vertices and then copies it anyway, an error a chunk.
        let mut spawned = Vec::with_capacity(2);
        if !blocks.lawn.is_empty() {
            spawned.push(
                commands
                    .spawn((
                        Mesh3d(meshes.add(blocks.lawn.mesh())),
                        MeshMaterial3d(grounds.add(GroundMaterial::new(
                            grass,
                            0.0,
                            shade.as_deref(),
                        ))),
                    ))
                    .id(),
            );
        }
        if !blocks.walls.is_empty() {
            let face = face
                .get_or_insert_with(|| {
                    faces.add(WallMaterial::baked(&mut images, shade.as_deref()))
                })
                .clone();
            spawned.push(
                commands
                    .spawn((
                        Mesh3d(meshes.add(blocks.walls.mesh())),
                        MeshMaterial3d(face),
                    ))
                    .id(),
            );
        }
        laid.0.insert(coord, spawned);
        relief.0.insert(coord, blocks.relief.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lawn_turns_through_one_season_at_a_time() {
        for step in 0..48 {
            let turned = seasons(step as f32 / 48.0);
            assert!(
                turned.x + turned.y + turned.z <= 1.0 + 1e-5,
                "{turned} at {step}"
            );
            assert!(turned.min_element() >= 0.0);
        }
        assert_eq!(seasons(0.125), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(seasons(0.375), Vec3::ZERO);
        assert_eq!(seasons(0.625), Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(seasons(0.875), Vec3::new(0.0, 0.0, 1.0));
    }

    #[test]
    fn the_grassland_lawn_is_painted_as_it_was_baked() {
        let lawns = Lawns::baked();
        let grassland = rareicon_world::habitat::index_of(rareicon_world::ground::Biome::Grassland);
        let row = &lawns.habitats[grassland * HABITAT_COLOURS..];
        for (baked, grown) in lawns.baked.iter().zip(row) {
            assert_eq!(baked.truncate(), grown.truncate().round());
        }
    }
}
