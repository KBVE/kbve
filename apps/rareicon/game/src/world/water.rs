//! The moving surface over ponds: one shaded quad per wet chunk, laid flat at
//! the level every other is measured from, over the bed sunk under it. Depth
//! comes in as a per-tile texture so the terrain noise isn't duplicated in
//! WGSL.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::ImageSampler;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;

use crate::GameSet;
use crate::actor::player::Player;
use crate::world::chunk::{CHUNK_SPAN, CHUNK_TILES, ChunkCoord, TILE_SIZE, world_to_tile};
use crate::world::forge::{COLLECT_BUDGET, Pending};
use crate::world::terrain::{is_water, water_at};
use crate::world::tileset::overlay_covers_smoothly;

/// In chunks; tighter than the ground since each chunk is its own texture
/// and draw call. As wide as the ground looking at the diamond, which sees
/// twice as far along it down the screen: one left a pond's far side a bare
/// bed with a chunk's straight edge across it.
const WATER_RADIUS: i32 = 2;

/// One world pixel in the mask's texture coordinates, so the shader can turn a
/// world position into a place in the mask and offset its sampling by pixels.
pub(crate) const SCALE: f32 = 1.0 / (MASK_TILES * TILE_SIZE) as f32;

/// One tile around each chunk's mask: linear sampling at a chunk edge would
/// otherwise clamp to the edge texel and draw a seam across lakes.
pub(crate) const MARGIN: u32 = 1;

pub(crate) const MASK_TILES: u32 = CHUNK_TILES + MARGIN * 2;

/// Texels per tile. The waterline is drawn inside a tile, not on its border, so
/// a mask at one texel per tile can only put the foam on the tile lattice --
/// which is what drew square teeth along the shore. Two world pixels a texel
/// resolves the drawn edge to about a pixel without a mask per pixel.
const SUB: u32 = 8;

const MASK_SPAN: u32 = MASK_TILES * SUB;

/// Pixels of a tile per mask texel, which must divide the tile evenly or the
/// texels sample the same pixel twice.
const SUB_PIXELS: u32 = TILE_SIZE / SUB;

const _: () = assert!(TILE_SIZE.is_multiple_of(SUB));

/// How far in from the waterline the mask's measured distance counts, in tiles.
/// Everything beyond reads as fully inland water. Short, because a byte spread
/// over it is all the precision the foam has: two tiles puts a step at half a
/// pixel.
const EDGE_REACH: f32 = 2.0;

/// How far the water goes on darkening, in tiles. Measured per tile rather than
/// per texel: a colour that changes over ten tiles has nothing to gain from
/// pixel resolution, and the chamfer that would need is the expensive one.
const DEEP_REACH: f32 = 10.0;

/// Tiles of dry ground read past the mask for [`DEEP_REACH`], on the same terms
/// as [`PAD`].
const DEEP_PAD: i32 = DEEP_REACH as i32 + 2;

const _: () = assert!(DEEP_PAD as f32 > DEEP_REACH);

/// Texels of dry ground read past the mask so the distance is measured against
/// the real bank rather than the chunk's own border. Must exceed [`EDGE_REACH`],
/// or two chunks disagree about a texel they share and the seam shows.
const PAD: i32 = (EDGE_REACH as i32 + 2) * SUB as i32;

const _: () = assert!(PAD as f32 / SUB as f32 > EDGE_REACH);

/// Chamfer weights: an orthogonal step against a diagonal one, three to four,
/// which tracks a straight-line distance to within a few percent. A plain
/// flood fill gives Chebyshev distance instead, and foam measured that way is
/// half again as wide on a diagonal shore as on a straight one.
const STEP: u16 = 3;
const DIAGONAL: u16 = 4;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct WaterMaterial {
    /// The mask's corner in world `xy` and one world pixel in its coordinates
    /// in `z`. Read by world position, so a lake spanning chunks has no seams.
    #[uniform(0)]
    pub pond: Vec4,
    #[texture(1)]
    #[sampler(2)]
    pub mask: Handle<Image>,
    /// What is clouding every pond; see [`Dye`].
    #[texture(3, sample_type = "float", filterable = false)]
    pub plumes: Handle<Image>,
    /// A river's bed, as `tools/kit` bakes it: what each pixel is and its
    /// tone, painted by the shader.
    #[texture(4, sample_type = "float", filterable = false)]
    pub bed: Handle<Image>,
    /// [`coast::sea_edge`](rareicon_world::coast::sea_edge) over the mask's
    /// ground, one texel a tile; see [`sea_for`].
    #[texture(5)]
    #[sampler(6)]
    pub sea: Handle<Image>,
    /// A port's walls, piers and piles round the chunk; see [`harbour_for`].
    /// Only read where `pond.w` says the chunk has one.
    #[texture(7)]
    #[sampler(8)]
    pub harbour: Handle<Image>,
}

/// The most plumes in the water at once.
pub const PLUMES: usize = 32;

/// Seconds a plume is in the water, as `water.wesl` thins it out.
pub const PLUME_GONE: f32 = 45.0;

/// Blood spreading in the water from where it fell. Only where and when go to
/// the pond, as a row of texels every pond reads, written when one starts or
/// is gone: the spreading, the billowing and the drift are the shader's, off
/// its own clock, as the clouds are.
#[derive(Clone, Copy, Debug)]
pub struct Plume {
    /// World pixels.
    pub at: Vec2,
    /// On the shader's clock, which turns over every hour.
    pub born: f32,
    pub strength: f32,
    pub colour: Vec3,
    /// World pixels across at the start.
    pub radius: f32,
}

/// The plumes every pond reads: the count in the first texel, then each in a
/// column of two.
#[derive(Resource)]
pub struct Dye(pub Handle<Image>);

impl FromWorld for Dye {
    fn from_world(world: &mut World) -> Self {
        let image = Image::new(
            Extent3d {
                width: PLUMES as u32 + 1,
                height: 2,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            dyed(&[]),
            TextureFormat::Rgba32Float,
            RenderAssetUsages::RENDER_WORLD,
        );
        Dye(world.resource_mut::<Assets<Image>>().add(image))
    }
}

/// The texels of [`Dye`] for `plumes`, the first [`PLUMES`] of them.
pub fn dyed(plumes: &[Plume]) -> Vec<u8> {
    let width = PLUMES + 1;
    let mut texels = vec![[0.0f32; 4]; width * 2];
    let shown = &plumes[..plumes.len().min(PLUMES)];
    texels[0][0] = shown.len() as f32;
    for (nth, plume) in shown.iter().enumerate() {
        texels[nth + 1] = [plume.at.x, plume.at.y, plume.born, plume.strength];
        texels[width + nth + 1] = [plume.colour.x, plume.colour.y, plume.colour.z, plume.radius];
    }
    texels
        .iter()
        .flatten()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

/// Sorted as though far behind everything else see-through, so what lies on
/// the water -- a reflection, a ripple -- is drawn after it wherever the middle
/// of its chunk happens to be.
const WATER_FIRST: f32 = -1000.0;

/// A hair over the floor, which the bed under a pond is sunk below.
pub(crate) const SURFACE: f32 = 0.015;

impl Material for WaterMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        // The shallows are thin enough to see the bed through, which is what
        // puts the sand under the water at a shore rather than beside it.
        // Deep water returns alpha 1 and hides it.
        AlphaMode::Blend
    }

    fn depth_bias(&self) -> f32 {
        WATER_FIRST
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

/// Put together at startup: the view's constants go in front of the source.
const SHADER: Handle<Shader> = uuid_handle!("8a3e51c2-7d04-4b9f-a6e2-3c1f90d4b7a5");

/// The quad, the river bed, the one mask and sea every chunk of open sea
/// shares, and the harbour every chunk with no port near it binds unread.
#[derive(Resource)]
pub(crate) struct Surface(
    pub(crate) Handle<Mesh>,
    pub(crate) Handle<Image>,
    pub(crate) Handle<Image>,
    pub(crate) Handle<Image>,
    pub(crate) Handle<Image>,
);

/// A surfaced chunk: the quad drawn for it, and the mask that says where its
/// water is. The mask is kept so anything else that has to stop at a waterline
/// can read the one the surface was cut from rather than measure its own.
struct Pond {
    surface: Entity,
    mask: Handle<Image>,
}

/// Dry chunks are kept as `None`: asking a chunk whether it holds water reads
/// every tile's noise, too dear to repeat each frame.
#[derive(Resource, Default)]
pub struct Wet(HashMap<ChunkCoord, Option<Pond>>);

impl Wet {
    /// Every chunk under `at` holding a pond.
    #[cfg(test)]
    pub(crate) fn flooded(at: impl IntoIterator<Item = Vec2>) -> Self {
        let pond = |at| {
            let pond = Pond {
                surface: Entity::PLACEHOLDER,
                mask: Handle::default(),
            };
            (ChunkCoord::from_world(at), Some(pond))
        };
        Self(at.into_iter().map(pond).collect())
    }

    /// The mask covering a world position, with the offset and scale that
    /// turn a world position into a texture coordinate in it. `None` where no
    /// chunk is surfaced.
    pub fn mask_at(&self, at: Vec2) -> Option<(Handle<Image>, Vec2, f32)> {
        let coord = ChunkCoord::from_world(at);
        let pond = self.0.get(&coord)?.as_ref()?;
        // The mask covers the chunk and a margin of tiles either side of it.
        let span = (MASK_TILES * TILE_SIZE) as f32;
        Some((
            pond.mask.clone(),
            coord.center() - Vec2::splat(span / 2.0),
            SCALE,
        ))
    }

    /// The mask of every chunk surfaced.
    pub fn masks(&self) -> impl Iterator<Item = AssetId<Image>> {
        self.0.values().flatten().map(|pond| pond.mask.id())
    }

    /// Whether every chunk in the ring round the player has been surveyed.
    pub fn ringed(&self) -> bool {
        let side = (WATER_RADIUS * 2 + 1) as usize;
        self.0.len() >= side * side
    }
}

pub struct WaterPlugin;

impl Plugin for WaterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Wet>()
            .init_resource::<Dye>()
            .init_resource::<Pending<Survey>>()
            .init_resource::<crate::actor::camera::Pan>()
            .add_plugins(MaterialPlugin::<WaterMaterial>::default())
            .add_systems(Startup, (build, compile))
            .add_systems(Update, stream_water.in_set(GameSet::Streaming));
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(
            format!(
                "{}const HARBOUR_SUNK: f32 = {:?};\nconst HARBOUR_OFFSET: f32 = {:?};\n\
                 const HARBOUR_TILES: f32 = {:?};\nconst WALL_REACH: f32 = {:?};\n\
                 const DECK_REACH: f32 = {:?};\n{}",
                crate::iso::shader_constants(),
                rareicon_world::settlement::RIVER,
                (HARBOUR_MARGIN - MARGIN as i32) as f32,
                HARBOUR_TILES as f32,
                WALL_REACH,
                DECK_REACH,
                include_str!("water.wesl")
            ),
            "rareicon/world/water.wesl",
        ),
    );
}

fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<WaterMaterial>>,
    dye: Res<Dye>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
) {
    let surface = Surface(
        meshes.add(quad()),
        images.add(baked_bed()),
        images.add(open_sea_image()),
        images.add(sea_image(open_sea_sea())),
        images.add(harbour_image(vec![0; 4], 1)),
    );
    // Compiled on the first pond in sight, it held that frame past the cover:
    // the spawn has none near, so nothing under the menu ever asked.
    crate::rehearse::stage(
        &mut commands,
        rehearsing.as_deref(),
        surface.0.clone(),
        materials.add(WaterMaterial {
            pond: Vec4::ZERO,
            mask: surface.2.clone(),
            plumes: dye.0.clone(),
            bed: surface.1.clone(),
            sea: surface.3.clone(),
            harbour: surface.4.clone(),
        }),
    );
    commands.insert_resource(surface);
}

fn baked_bed() -> Image {
    Image::from_buffer(
        include_bytes!("river_bed.png"),
        bevy::image::ImageType::Extension("png"),
        bevy::image::CompressedImageFormats::NONE,
        false,
        ImageSampler::nearest(),
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("river_bed.png is baked into the build")
}

/// A chunk laid flat, in tiles: the shader reads everything by world position.
fn quad() -> Mesh {
    let half = CHUNK_SPAN / TILE_SIZE as f32 / 2.0;
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [-half, 0.0, half],
            [half, 0.0, half],
            [half, 0.0, -half],
            [-half, 0.0, -half],
        ],
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 4]);
    mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    mesh
}

/// Whether the pond is drawn over a world position, to the pixel:
/// [`is_water`] answers for a corner, and the waterline is inside a tile.
pub fn wet_at(at: Vec2) -> bool {
    let tile = world_to_tile(at);
    let Some(overlay) = surface_at(tile) else {
        return false;
    };
    if overlay == ALL_CORNERS {
        return true;
    }

    let corners = [0, 1, 2, 3].map(|bit| f32::from(overlay & (1 << bit) != 0));
    let within = at - (tile * TILE_SIZE as i32).as_vec2();
    let across = (within.x as u32).min(TILE_SIZE - 1);
    let up = (within.y as u32).min(TILE_SIZE - 1);

    // Tileset rows run top-down, the world's run up.
    overlay_covers_smoothly(corners, u32::from(overlay), across, TILE_SIZE - 1 - up)
}

/// [`water_at`], but a port's sea, which runs square to its quays' faces,
/// and on up a river's mouth under the river's water giving way to it.
fn surface_at(tile: IVec2) -> Option<u16> {
    match rareicon_world::coast::harbour(tile) {
        Some(sea) => (sea || in_the_mouth(tile)).then_some(ALL_CORNERS),
        None => water_at(tile),
    }
}

/// [`is_water`] by the same rule as [`surface_at`].
pub(crate) fn wet_tile(tile: IVec2) -> bool {
    rareicon_world::coast::harbour(tile)
        .map_or_else(|| is_water(tile), |sea| sea || in_the_mouth(tile))
}

/// Whether a row's water there gives way to a port's sea, which ran up to it
/// on a straight seam with foam along it.
fn in_the_mouth(tile: IVec2) -> bool {
    rareicon_world::settlement::up_from_the_sea(tile).is_some()
}

/// Water covers under 2% of the world, so dry chunks skip the surface.
fn holds_water(coord: ChunkCoord) -> bool {
    let origin = coord.origin_tile();
    (0..CHUNK_TILES as i32)
        .any(|row| (0..CHUNK_TILES as i32).any(|column| wet_tile(origin + IVec2::new(column, row))))
}

/// Distance from each tile of the padded mask region to the nearest dry tile,
/// in [`STEP`] units, by two chamfer passes. The pond field's own slope jumps
/// wherever it flattens, and puts foam in open water.
fn edge_distance(corners: &Corners) -> Vec<i32> {
    let span = MASK_SPAN as i32 + PAD * 2;
    let far = u16::MAX - DIAGONAL;

    let wet: Vec<bool> = (0..span * span)
        .map(|at| corners.covered(at % span - PAD, at / span - PAD))
        .collect();

    // Measured from both banks and subtracted: the water needs to know how far
    // in it is, and the sand how lately it was under water, and one distance
    // that runs out at the waterline can only answer the first.
    let mut inside: Vec<u16> = wet.iter().map(|w| if *w { far } else { 0 }).collect();
    let mut outside: Vec<u16> = wet.iter().map(|w| if *w { 0 } else { far }).collect();
    chamfer(&mut inside, span);
    chamfer(&mut outside, span);

    (0..(span * span) as usize)
        .map(|at| {
            if wet[at] {
                i32::from(inside[at])
            } else {
                -i32::from(outside[at])
            }
        })
        .collect()
}

/// The same chamfer at one cell per tile, for how far from land a stretch of
/// water is. Cheap enough to reach ten tiles out, where the per-texel pass
/// would be counting a hundred times the cells to say the same thing.
fn tile_distance(coord: ChunkCoord) -> Vec<u16> {
    let origin = coord.origin_tile();
    let span = MASK_TILES as i32 + DEEP_PAD * 2;
    let far = u16::MAX - DIAGONAL;

    let mut distance: Vec<u16> = (0..span * span)
        .map(|at| {
            let tile = origin
                + IVec2::new(
                    at % span - DEEP_PAD - MARGIN as i32,
                    at / span - DEEP_PAD - MARGIN as i32,
                );
            if wet_tile(tile) { far } else { 0 }
        })
        .collect();

    chamfer(&mut distance, span);
    distance
}

/// Two passes over a grid of seeds, forward then back, each cell taking the
/// best of the neighbours the pass has already settled.
fn chamfer(distance: &mut [u16], span: i32) {
    let at = |row: i32, column: i32| (row * span + column) as usize;

    for row in 0..span {
        for column in 0..span {
            let mut best = distance[at(row, column)];
            for (dr, dc, weight) in [
                (-1, -1, DIAGONAL),
                (-1, 0, STEP),
                (-1, 1, DIAGONAL),
                (0, -1, STEP),
            ] {
                let (r, c) = (row + dr, column + dc);
                if r < 0 || c < 0 || c >= span {
                    continue;
                }
                best = best.min(distance[at(r, c)].saturating_add(weight));
            }
            distance[at(row, column)] = best;
        }
    }

    for row in (0..span).rev() {
        for column in (0..span).rev() {
            let mut best = distance[at(row, column)];
            for (dr, dc, weight) in [
                (1, 1, DIAGONAL),
                (1, 0, STEP),
                (1, -1, DIAGONAL),
                (0, 1, STEP),
            ] {
                let (r, c) = (row + dr, column + dc);
                if r >= span || c >= span || c < 0 {
                    continue;
                }
                best = best.min(distance[at(r, c)].saturating_add(weight));
            }
            distance[at(row, column)] = best;
        }
    }
}

/// The tile distance read between tile middles, so the colour it carries climbs
/// across a tile instead of stepping at its border. Written per texel rather
/// than left to the sampler: every texel of a tile would otherwise hold the
/// same number, and there is nothing between equal neighbours to interpolate.
fn between_tiles(distance: &[u16], span: i32, across: f32, up: f32) -> f32 {
    // Tile numbers sit at tile middles, half a tile in from where they are read.
    let (x, y) = (across - 0.5, up - 0.5);
    let (left, bottom) = (x.floor(), y.floor());
    let (fx, fy) = (x - left, y - bottom);

    let at = |column: f32, row: f32| {
        let column = (column as i32 + DEEP_PAD).clamp(0, span - 1);
        let row = (row as i32 + DEEP_PAD).clamp(0, span - 1);
        distance[(row * span + column) as usize] as f32
    };

    let low = at(left, bottom) * (1.0 - fx) + at(left + 1.0, bottom) * fx;
    let high = at(left, bottom + 1.0) * (1.0 - fx) + at(left + 1.0, bottom + 1.0) * fx;
    low * (1.0 - fy) + high * fy
}

/// Which corners of each tile around a chunk hold water, read once: read per
/// texel, they are the whole cost of surfacing a chunk.
struct Corners {
    /// Row-major over the padded tile range, `None` where a tile is dry.
    overlays: Vec<Option<u16>>,
    span: i32,
    /// Tiles from the mask's own corner to this grid's, in texels.
    pad: i32,
}

impl Corners {
    fn read(coord: ChunkCoord, pad: i32) -> Self {
        let tiles = pad.div_euclid(SUB as i32) + 1;
        let span = MASK_TILES as i32 + tiles * 2;
        let origin = coord.origin_tile();

        let overlays = (0..span * span)
            .map(|at| {
                let tile = origin
                    + IVec2::new(
                        at % span - tiles - MARGIN as i32,
                        at / span - tiles - MARGIN as i32,
                    );
                surface_at(tile)
            })
            .collect();

        Self {
            overlays,
            span,
            pad: tiles * SUB as i32,
        }
    }

    /// Whether the water overlay paints the pixel a mask texel stands on, in
    /// the mask's own texel coordinates. Cut without the tileset's fringes,
    /// which are blades.
    fn covered(&self, column: i32, row: i32) -> bool {
        let at = (row + self.pad).div_euclid(SUB as i32) * self.span
            + (column + self.pad).div_euclid(SUB as i32);
        let Some(Some(overlay)) = self.overlays.get(at as usize) else {
            return false;
        };

        // A tile whose corners agree has no waterline in it to find, which is
        // every tile but the ones the shore runs through.
        if *overlay == ALL_CORNERS {
            return true;
        }

        let corners = [0, 1, 2, 3].map(|bit| f32::from(overlay & (1 << bit) != 0));
        let across = column.rem_euclid(SUB as i32) as u32 * SUB_PIXELS + SUB_PIXELS / 2;
        let up = row.rem_euclid(SUB as i32) as u32 * SUB_PIXELS + SUB_PIXELS / 2;

        // Tileset rows run top-down, the mask's run up.
        overlay_covers_smoothly(corners, u32::from(*overlay), across, TILE_SIZE - 1 - up)
    }
}

/// Every corner of a tile wet, in [`water_at`]'s bits.
const ALL_CORNERS: u16 = 0b1111;

/// Per texel: R how far from land, out to [`DEEP_REACH`]. G which way a river
/// runs, as [`river_flow`] packs it, nought on a pond. B the signed distance
/// to the waterline: a half at the line, one [`EDGE_REACH`] into the water,
/// zero as far up the bank. A wet.
fn mask_for(coord: ChunkCoord) -> Image {
    let mut data = Vec::with_capacity((MASK_SPAN * MASK_SPAN * 4) as usize);
    let corners = Corners::read(coord, PAD);
    let distance = edge_distance(&corners);
    let padded = MASK_SPAN as i32 + PAD * 2;
    let depth = tile_distance(coord);
    let deep_padded = MASK_TILES as i32 + DEEP_PAD * 2;
    let origin = coord.origin_tile() - IVec2::splat(MARGIN as i32);
    let flows: Vec<u8> = (0..(MASK_TILES * MASK_TILES) as i32)
        .map(|at| {
            let tile = origin + IVec2::new(at % MASK_TILES as i32, at / MASK_TILES as i32);
            river_flow(tile.as_vec2() + Vec2::splat(0.5))
        })
        .collect();

    // Highest world y first; the other way round mirrors the mask and lights
    // the wrong bank.
    for row in (0..MASK_SPAN as i32).rev() {
        for column in 0..MASK_SPAN as i32 {
            // A texel centre sits half a texel from the waterline it is
            // measured against, on whichever side it lies.
            let steps = distance[((row + PAD) * padded + column + PAD) as usize] as f32;
            let tiles = (steps.abs() / STEP as f32 - 0.5).max(0.0) * steps.signum() / SUB as f32;
            let from_land = between_tiles(
                &depth,
                deep_padded,
                (column as f32 + 0.5) / SUB as f32,
                (row as f32 + 0.5) / SUB as f32,
            ) / STEP as f32
                - 0.5;

            data.extend_from_slice(&[
                ((from_land / DEEP_REACH).clamp(0.0, 1.0) * 255.0) as u8,
                flows[(row / SUB as i32 * MASK_TILES as i32 + column / SUB as i32) as usize],
                ((0.5 + tiles / (2.0 * EDGE_REACH)).clamp(0.0, 1.0) * 255.0) as u8,
                if corners.covered(column, row) { 255 } else { 0 },
            ]);
        }
    }

    let mut image = Image::new(
        Extent3d {
            width: MASK_SPAN,
            height: MASK_SPAN,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );

    // Linear, against the nearest-neighbour default: the shader snaps its own
    // patterns to texels, but depth fading must be smooth, not tile squares.
    image.sampler = ImageSampler::linear();
    image
}

/// A river's way as a turn, one to 255 round the circle, so nought is still
/// water. Read unfiltered: a turn averaged across the wrap points nowhere.
fn river_flow(at: Vec2) -> u8 {
    rareicon_world::river::flow(at).map_or(0, |way| {
        let turn = way.y.atan2(way.x).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
        1 + (turn * 254.0).round() as u8
    })
}

/// Tiles of [`coast::sea_edge`](rareicon_world::coast::sea_edge) below the
/// shore and above it the sea texture's byte spans, as `water.wesl` reads it.
/// Short above, so the open sea's chunks all read it full and share one; the
/// depth bands are done by then.
const SEA_BELOW: f32 = 8.0;
const SEA_ABOVE: f32 = 24.0;

/// Per tile of the mask's ground, the sea's shore as a byte: what tells the
/// sea from a lake, and how far out it is past the mask's own ten tiles.
fn sea_for(coord: ChunkCoord) -> Vec<u8> {
    let origin = coord.origin_tile() - IVec2::splat(MARGIN as i32);
    let mut data = Vec::with_capacity((MASK_TILES * MASK_TILES) as usize);
    // Highest world y first, as the mask runs.
    for row in (0..MASK_TILES as i32).rev() {
        for column in 0..MASK_TILES as i32 {
            let tile = origin + IVec2::new(column, row);
            // A port's berths are dredged to its quays, and a row's mouth is
            // its sea, whatever the coast round them says.
            let edge = match rareicon_world::coast::harbour(tile) {
                Some(sea) if sea || in_the_mouth(tile) => SEA_ABOVE,
                _ => rareicon_world::coast::sea_edge(tile.as_vec2() + Vec2::splat(0.5)),
            };
            data.push(sea_byte(edge));
        }
    }
    data
}

fn sea_byte(edge: f32) -> u8 {
    (((edge + SEA_BELOW) / (SEA_BELOW + SEA_ABOVE)).clamp(0.0, 1.0) * 255.0).round() as u8
}

fn open_sea_sea() -> Vec<u8> {
    vec![255; (MASK_TILES * MASK_TILES) as usize]
}

fn sea_image(data: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: MASK_TILES,
            height: MASK_TILES,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}

/// Tiles a chunk's harbour reaches past it: a port's water lies
/// [`RIVER`](rareicon_world::settlement::RIVER) below its quays, so what
/// stands in it is read further off than the mask's margin.
const HARBOUR_MARGIN: i32 = 4;

const HARBOUR_TILES: u32 = CHUNK_TILES + HARBOUR_MARGIN as u32 * 2;

/// Tiles out from a quay's face, and either side of a deck's edge, the
/// harbour measures.
const WALL_REACH: f32 = 3.0;
const DECK_REACH: f32 = 2.0;

/// Tiles in behind a port's seaward edges its sea takes to be as calm as its
/// basin gets.
const SHELTER_REACH: f32 = 14.0;

/// Per tile round the chunk where a port is near: R signed tiles out from the
/// nearest quay face, a half at the face; G the same from the edge of a
/// pier's deck, positive under it; B how far in behind the port's seaward
/// edges; A a pile at the tile's south-west corner. From tile middles, so the
/// filter puts a straight face where it stands.
fn harbour_for(coord: ChunkCoord) -> Option<Vec<u8>> {
    let middle = coord.center() / TILE_SIZE as f32;
    let port = rareicon_world::coast::ports()
        .iter()
        .find(|port| port.outside(middle) < HARBOUR_TILES as f32)?;

    let pad = WALL_REACH.ceil() as i32 + 1;
    let low = coord.origin_tile() - IVec2::splat(HARBOUR_MARGIN + pad);
    let span = HARBOUR_TILES as i32 + pad * 2;
    let at = |tile: IVec2| {
        let rel = tile - low;
        (rel.cmpge(IVec2::ZERO).all() && rel.cmplt(IVec2::splat(span)).all())
            .then(|| (rel.y * span + rel.x) as usize)
    };
    let tiles = || (0..span * span).map(|k| low + IVec2::new(k % span, k / span));
    let kinds: Vec<Option<bool>> = tiles().map(rareicon_world::coast::harbour).collect();
    let decks: Vec<bool> = tiles()
        .zip(&kinds)
        .map(|(tile, kind)| *kind == Some(true) && rareicon_world::settlement::footway(tile))
        .collect();
    let kind = |tile: IVec2| at(tile).and_then(|k| kinds[k]);
    let deck = |tile: IVec2| at(tile).is_some_and(|k| decks[k]);

    let mut faces = Vec::new();
    let mut rims = Vec::new();
    for tile in tiles() {
        for step in [IVec2::X, IVec2::Y] {
            let next = tile + step;
            let edge = (next.as_vec2(), (next + step.perp().abs()).as_vec2());
            if let (Some(a), Some(b)) = (kind(tile), kind(next))
                && a != b
            {
                faces.push(edge);
            }
            if deck(tile) != deck(next) {
                rims.push(edge);
            }
        }
    }

    let nearest = |edges: &[(Vec2, Vec2)], at: Vec2| {
        edges
            .iter()
            .map(|(a, b)| at.distance(at.clamp(a.min(*b), a.max(*b))))
            .fold(f32::INFINITY, f32::min)
    };
    let byte = |signed: f32, reach: f32| {
        ((0.5 + signed / (2.0 * reach)).clamp(0.0, 1.0) * 255.0).round() as u8
    };

    let origin = coord.origin_tile() - IVec2::splat(HARBOUR_MARGIN);
    let mut sheltered = false;
    let mut data = Vec::with_capacity((HARBOUR_TILES * HARBOUR_TILES * 4) as usize);
    // Highest world y first, as the mask runs.
    for row in (0..HARBOUR_TILES as i32).rev() {
        for column in 0..HARBOUR_TILES as i32 {
            let tile = origin + IVec2::new(column, row);
            let centre = tile.as_vec2() + Vec2::splat(0.5);
            let wall = nearest(&faces, centre) * if kind(tile) == Some(false) { -1.0 } else { 1.0 };
            let rim = nearest(&rims, centre) * if deck(tile) { 1.0 } else { -1.0 };
            let shelter = match port.outside(centre) <= 0.0 {
                true => (-port.past_quays(centre) / SHELTER_REACH).clamp(0.0, 1.0),
                false => 0.0,
            };
            sheltered |= shelter > 0.0;
            let pile = rareicon_world::coast::pile(tile);
            data.extend_from_slice(&[
                byte(wall, WALL_REACH),
                byte(rim, DECK_REACH),
                (shelter * 255.0).round() as u8,
                u8::from(pile) * 255,
            ]);
        }
    }
    (sheltered || !faces.is_empty() || !rims.is_empty()).then_some(data)
}

fn harbour_image(data: Vec<u8>, side: u32) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}

/// What a chunk's surface is drawn from.
pub(crate) enum Survey {
    Dry,
    /// Far enough out to sea that every texel of its mask would say the same.
    Open,
    Mask(Box<(Image, Image, Option<Image>)>),
}

pub(crate) fn survey(coord: ChunkCoord) -> Survey {
    if open_sea(coord) {
        return Survey::Open;
    }
    match holds_water(coord) {
        true => Survey::Mask(Box::new((
            mask_for(coord),
            sea_image(sea_for(coord)),
            harbour_for(coord).map(|data| harbour_image(data, HARBOUR_TILES)),
        ))),
        false => Survey::Dry,
    }
}

/// Tiles from a chunk's middle the land has to be past for its mask to be the
/// open sea's: the mask, the dry ground read round it for the depth, and the
/// depth's own reach, corner to corner.
const OPEN_SEA: f32 =
    (MASK_TILES as f32 / 2.0 + DEEP_PAD as f32) * std::f32::consts::SQRT_2 + DEEP_REACH;

pub(crate) fn open_sea(coord: ChunkCoord) -> bool {
    rareicon_world::coast::sea_edge(coord.center() / TILE_SIZE as f32) > OPEN_SEA
}

/// [`mask_for`] of a chunk with no shore and no river anywhere near it.
fn open_sea_mask() -> Vec<u8> {
    [255, 0, 255, 255].repeat((MASK_SPAN * MASK_SPAN) as usize)
}

fn open_sea_image() -> Image {
    let mut image = Image::new(
        Extent3d {
            width: MASK_SPAN,
            height: MASK_SPAN,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        open_sea_mask(),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}

/// Chunks worked out at a time, nearest first: a whole ring of masks at once
/// took every core, and a boundary crossing's worth on the frame was 20 ms.
const AT_ONCE: usize = 2;

fn stream_water(
    mut commands: Commands,
    surface: Res<Surface>,
    dye: Res<Dye>,
    mut wet: ResMut<Wet>,
    mut surveying: ResMut<Pending<Survey>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<WaterMaterial>>,
    player: Query<&Transform, With<Player>>,
    pan: Res<crate::actor::camera::Pan>,
    mut was: Local<Option<ChunkCoord>>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let center = ChunkCoord::from_world(player.translation.truncate() + pan.0);
    let side = (WATER_RADIUS * 2 + 1) as usize;
    if *was == Some(center) && surveying.in_flight() == 0 && wet.0.len() == side * side {
        return;
    }
    *was = Some(center);

    wet.0.retain(|coord, pond| {
        if center.ring_distance(*coord) <= WATER_RADIUS {
            return true;
        }
        if let Some(pond) = pond {
            commands.entity(pond.surface).despawn();
        }
        false
    });
    surveying.forget_beyond(center, WATER_RADIUS);

    let mut wanted: Vec<ChunkCoord> = (-WATER_RADIUS..=WATER_RADIUS)
        .flat_map(|y| (-WATER_RADIUS..=WATER_RADIUS).map(move |x| IVec2::new(x, y)))
        .map(|step| ChunkCoord(center.0 + step))
        .filter(|coord| !wet.0.contains_key(coord) && !surveying.building(*coord))
        .collect();
    wanted.sort_by_key(|coord| center.ring_distance(*coord));
    // The first ring is started whole: the cover waits for it, so nothing on
    // screen stutters and no pond is seen arriving.
    let at_once = match wet.0.is_empty() {
        true => usize::MAX,
        false => AT_ONCE.saturating_sub(surveying.in_flight()),
    };
    for coord in wanted.into_iter().take(at_once) {
        surveying.start(coord, move || survey(coord));
    }

    for (coord, mask) in surveying.collect(COLLECT_BUDGET) {
        let (mask, sea, harbour) = match mask {
            Survey::Dry => {
                wet.0.insert(coord, None);
                continue;
            }
            Survey::Open => (surface.2.clone(), surface.3.clone(), None),
            Survey::Mask(images_of) => {
                let (mask, sea, harbour) = *images_of;
                (
                    images.add(mask),
                    images.add(sea),
                    harbour.map(|harbour| images.add(harbour)),
                )
            }
        };
        let corner = coord.center() - Vec2::splat((MASK_TILES * TILE_SIZE) as f32 / 2.0);
        let material = materials.add(WaterMaterial {
            pond: Vec4::new(corner.x, corner.y, SCALE, f32::from(harbour.is_some())),
            mask: mask.clone(),
            plumes: dye.0.clone(),
            bed: surface.1.clone(),
            sea,
            harbour: harbour.unwrap_or_else(|| surface.4.clone()),
        });
        let entity = commands
            .spawn((
                Mesh3d(surface.0.clone()),
                MeshMaterial3d(material),
                Transform::from_translation(crate::iso::scene(
                    coord.center() / TILE_SIZE as f32,
                    SURFACE,
                )),
                NoFrustumCulling,
            ))
            .id();
        wet.0.insert(
            coord,
            Some(Pond {
                surface: entity,
                mask,
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::terrain::TILE_CORNERS;

    /// Searched for: water is so rare a hand-picked chunk is likely dry.
    /// A chunk with a good deal of water in it, not a corner of a bank.
    fn a_wet_chunk() -> ChunkCoord {
        (-8..8)
            .flat_map(|y| (-8..8).map(move |x| ChunkCoord(IVec2::new(x, y))))
            .filter(|coord| holds_water(*coord))
            .find(|coord| {
                let origin = coord.origin_tile();
                (0..CHUNK_TILES as i32)
                    .flat_map(|y| (0..CHUNK_TILES as i32).map(move |x| IVec2::new(x, y)))
                    .filter(|step| is_water(origin + *step))
                    .count()
                    >= 64
            })
            .expect("no water in any chunk near the origin")
    }

    #[test]
    fn a_mask_is_exactly_full_and_carries_its_margin() {
        // A wrong-length mask still draws, just sheared.
        let image = mask_for(ChunkCoord(IVec2::new(0, 0)));
        assert_eq!(image.width(), MASK_SPAN);
        assert_eq!(image.height(), MASK_SPAN);
        assert_eq!(
            image.data.as_ref().map(|d| d.len()),
            Some((MASK_SPAN * MASK_SPAN * 4) as usize)
        );
    }

    /// The open sea's shared mask is the one its chunks would have worked out,
    /// and a chunk with a shore near it is never taken for open sea.
    #[test]
    fn the_open_sea_is_drawn_as_its_own_mask_would_be() {
        let out = (0..64)
            .map(|k| ChunkCoord(IVec2::new(30 + k % 16, -4 + k / 16 * 4)))
            .filter(|coord| open_sea(*coord))
            .take(3)
            .collect::<Vec<_>>();
        assert!(!out.is_empty(), "no open sea out past the coast");
        for coord in out {
            assert!(
                mask_for(coord).data.unwrap() == open_sea_mask(),
                "the open sea at {coord:?} has a shore in its mask"
            );
            assert!(
                sea_for(coord) == open_sea_sea(),
                "the open sea at {coord:?} is shallow enough to band"
            );
        }
        assert!(!open_sea(ChunkCoord(IVec2::ZERO)), "open sea at the spawn");
    }

    /// A chunk over a pier of Rare Port's carries its deck and piles, a quay's
    /// face measured to the tile edge it stands on, and the basin's shelter;
    /// the open sea carries no harbour at all.
    #[test]
    fn a_ports_harbour_carries_its_walls_piers_and_piles() {
        let port = &rareicon_world::coast::ports()[0];
        let (low, high) = (port.low.as_ivec2(), port.high.as_ivec2());
        let deck = (low.y..high.y)
            .flat_map(|y| (low.x..high.x).map(move |x| IVec2::new(x, y)))
            .find(|tile| rareicon_world::settlement::footway(*tile) && wet_tile(*tile))
            .expect("no pier of Rare Port's stands over its sea");
        let coord = ChunkCoord::from_tile(deck);
        let data = harbour_for(coord).expect("no harbour round a pier");
        let texels: Vec<&[u8]> = data.chunks(4).collect();
        assert_eq!(texels.len(), (HARBOUR_TILES * HARBOUR_TILES) as usize);
        assert!(texels.iter().any(|texel| texel[1] > 128), "no deck");
        assert!(texels.iter().any(|texel| texel[3] == 255), "no pile");

        let origin = coord.origin_tile() - IVec2::splat(HARBOUR_MARGIN);
        let texel = |tile: IVec2| {
            let rel = tile - origin;
            texels[((HARBOUR_TILES as i32 - 1 - rel.y) * HARBOUR_TILES as i32 + rel.x) as usize]
        };
        let mut faces = 0;
        for tile in (0..CHUNK_TILES as i32 * CHUNK_TILES as i32).map(|k| {
            coord.origin_tile() + IVec2::new(k % CHUNK_TILES as i32, k / CHUNK_TILES as i32)
        }) {
            let east = tile + IVec2::X;
            if rareicon_world::coast::harbour(tile) == Some(false)
                && rareicon_world::coast::harbour(east) == Some(true)
            {
                // Half a tile either side, so the filter meets nought on it.
                let (land, sea) = (texel(tile)[0] as i32, texel(east)[0] as i32);
                assert!(
                    (land + sea - 255).abs() <= 2,
                    "a face off its edge at {tile}"
                );
                faces += 1;
            }
        }
        assert!(
            faces > 0 || texels.iter().any(|texel| texel[2] > 0),
            "no face and no shelter"
        );

        let out = (0..64)
            .map(|k| ChunkCoord(IVec2::new(30 + k % 16, -4 + k / 16 * 4)))
            .find(|coord| open_sea(*coord))
            .expect("no open sea out past the coast");
        assert!(harbour_for(out).is_none(), "a harbour out at sea");
    }

    #[test]
    fn a_chunks_mask_agrees_with_its_neighbours_along_the_seam() {
        let left = a_wet_chunk();
        let right = ChunkCoord(left.0 + IVec2::X);
        let (a, b) = (mask_for(left), mask_for(right));
        let (a, b) = (a.data.unwrap(), b.data.unwrap());

        let texel = |data: &[u8], column: u32, row: u32| {
            let at = ((row * MASK_SPAN + column) * 4) as usize;
            [data[at], data[at + 1], data[at + 2], data[at + 3]]
        };

        for row in 0..MASK_SPAN {
            // The same world texel, counted from either chunk's origin: the
            // left mask's last column is two margins in from the right's.
            assert_eq!(
                texel(&a, MASK_SPAN - 1, row),
                texel(&b, MARGIN * SUB * 2 - 1, row),
                "the seam disagrees at row {row}"
            );
        }
    }

    #[test]
    fn the_masks_distance_is_the_distance_to_the_nearest_dry_tile() {
        // The pond field's own estimate is out by tiles where the field
        // flattens, which is what put the foam in open water.
        let coord = a_wet_chunk();
        let origin = coord.origin_tile();
        let data = mask_for(coord).data.unwrap();
        let mut checked = 0;

        for row in 0..CHUNK_TILES as i32 {
            for column in 0..CHUNK_TILES as i32 {
                let tile = origin + IVec2::new(column, row);
                if !is_water(tile) {
                    continue;
                }
                // The texel at the middle of the tile.
                let across = (column + MARGIN as i32) * SUB as i32 + SUB as i32 / 2;
                let up = (row + MARGIN as i32) * SUB as i32 + SUB as i32 / 2;
                let down = MASK_SPAN as i32 - 1 - up;
                let at = ((down * MASK_SPAN as i32 + across) * 4) as usize;
                let said = (f32::from(data[at + 2]) / 255.0 - 0.5) * 2.0 * EDGE_REACH;

                let reach = EDGE_REACH.ceil() as i32 + 1;
                let mut nearest = f32::MAX;
                for dy in -reach..=reach {
                    for dx in -reach..=reach {
                        let near = tile + IVec2::new(dx, dy);
                        if is_water(near) {
                            continue;
                        }
                        nearest = nearest.min(((dx * dx + dy * dy) as f32).sqrt());
                    }
                }
                if nearest == f32::MAX {
                    // Further from land than the mask counts.
                    assert_eq!(data[at + 2], 255, "a deep tile is not full at {tile}");
                    continue;
                }

                // A tile's width of slack: the mask measures where the
                // waterline is drawn, which runs inside a tile whose corners
                // disagree rather than through its middle, and the reading can
                // come out on the bank side of it.
                assert!(
                    (said - (nearest - 0.5).max(0.0)).abs() < 1.25 || said >= EDGE_REACH,
                    "the mask says {said:.2} tiles in, the nearest dry tile is {nearest:.2} at {tile}"
                );
                checked += 1;
            }
        }
        assert!(checked > 20, "only {checked} wet tiles to measure");
    }

    fn until_ringed(app: &mut App) {
        for _ in 0..200 {
            app.update();
            if app.world().resource::<Wet>().ringed() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the first ring never arrived");
    }

    #[test]
    fn the_first_ring_is_surveyed_off_the_frame() {
        let centre = a_wet_chunk();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<WaterMaterial>>()
            .init_resource::<Wet>()
            .init_resource::<Dye>()
            .init_resource::<Pending<Survey>>()
            .init_resource::<crate::actor::camera::Pan>()
            .add_systems(Startup, build)
            .add_systems(Update, stream_water);
        app.world_mut().spawn((
            Player,
            Transform::from_translation(centre.center().extend(0.0)),
        ));
        app.update();

        let landed = app.world().resource::<Wet>().0.len();
        let surveying = app.world().resource::<Pending<Survey>>().in_flight();
        assert!(
            landed <= COLLECT_BUDGET,
            "{landed} chunks landed on the first frame"
        );
        assert!(
            surveying > AT_ONCE,
            "only {surveying} of the first ring were started"
        );
    }

    #[test]
    fn a_surfaced_pond_hands_out_the_mask_it_was_cut_from() {
        let centre = a_wet_chunk();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<WaterMaterial>>()
            .init_resource::<Wet>()
            .init_resource::<Dye>()
            .init_resource::<Pending<Survey>>()
            .init_resource::<crate::actor::camera::Pan>()
            .add_systems(Startup, build)
            .add_systems(Update, stream_water);
        app.world_mut().spawn((
            Player,
            Transform::from_translation(centre.center().extend(0.0)),
        ));
        until_ringed(&mut app);

        let wet = app.world().resource::<Wet>();
        let (_, origin, scale) = wet
            .mask_at(centre.center())
            .expect("a surfaced chunk hands out no mask");

        // The chunk's own corners land a margin in from the mask's edges.
        let half = CHUNK_SPAN / 2.0;
        let low = (centre.center() - Vec2::splat(half) - origin) * scale;
        let high = (centre.center() + Vec2::splat(half) - origin) * scale;
        let margin = (MARGIN * TILE_SIZE) as f32 / (MASK_TILES * TILE_SIZE) as f32;
        assert!((low.x - margin).abs() < 1e-5, "the mask starts at {low}");
        assert!(
            (high.x - (1.0 - margin)).abs() < 1e-5,
            "the mask ends at {high}"
        );

        // Far outside the ring nobody has surfaced anything.
        assert!(
            wet.mask_at(centre.center() + Vec2::splat(CHUNK_SPAN * 8.0))
                .is_none(),
            "a chunk outside the ring handed out a mask"
        );
    }

    #[test]
    fn dry_chunks_are_not_drawn_at_all() {
        let mut wet = 0;
        for y in -6..6 {
            for x in -6..6 {
                if holds_water(ChunkCoord(IVec2::new(x, y))) {
                    wet += 1;
                }
            }
        }
        assert!(wet > 0, "no water in any chunk near the origin");
        assert!(wet < 144, "every chunk near the origin holds water");
    }

    #[test]
    fn a_ring_is_surfaced_once_and_dry_chunks_are_remembered() {
        let centre = a_wet_chunk();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<WaterMaterial>>()
            .init_resource::<Wet>()
            .init_resource::<Dye>()
            .init_resource::<Pending<Survey>>()
            .init_resource::<crate::actor::camera::Pan>()
            .add_systems(Startup, build)
            .add_systems(Update, stream_water);
        app.world_mut().spawn((
            Player,
            Transform::from_translation(centre.center().extend(0.0)),
        ));

        let wet_in_ring = (-WATER_RADIUS..=WATER_RADIUS)
            .flat_map(|y| (-WATER_RADIUS..=WATER_RADIUS).map(move |x| IVec2::new(x, y)))
            .filter(|step| holds_water(ChunkCoord(centre.0 + *step)))
            .count();
        let side = (WATER_RADIUS * 2 + 1) as usize;

        until_ringed(&mut app);
        for _ in 0..3 {
            app.update();
            let world = app.world_mut();
            let surfaces = world
                .query_filtered::<&MeshMaterial3d<WaterMaterial>, Without<crate::rehearse::Rehearsal>>()
                .iter(world)
                .count();
            assert_eq!(
                surfaces, wet_in_ring,
                "a wet chunk was surfaced twice or not at all"
            );
            let wet = world.resource::<Wet>();
            assert_eq!(wet.0.len(), side * side, "a chunk in the ring went unasked");
            assert_eq!(wet.0.values().flatten().count(), wet_in_ring);
        }
    }

    #[test]
    fn a_chunk_walked_into_is_surfaced_off_the_frame_that_crossed() {
        let centre = a_wet_chunk();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<WaterMaterial>>()
            .init_resource::<Wet>()
            .init_resource::<Dye>()
            .init_resource::<Pending<Survey>>()
            .init_resource::<crate::actor::camera::Pan>()
            .add_systems(Startup, build)
            .add_systems(Update, stream_water);
        let player = app
            .world_mut()
            .spawn((
                Player,
                Transform::from_translation(centre.center().extend(0.0)),
            ))
            .id();
        until_ringed(&mut app);

        let ahead = ChunkCoord(centre.0 + IVec2::X);
        app.world_mut()
            .entity_mut(player)
            .insert(Transform::from_translation(ahead.center().extend(0.0)));
        app.update();
        let side = (WATER_RADIUS * 2 + 1) as usize;
        assert!(
            app.world().resource::<Wet>().0.len() < side * side,
            "the new column was worked out on the frame that crossed into it"
        );

        for _ in 0..200 {
            if app.world().resource::<Wet>().0.len() == side * side {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            app.update();
        }
        let wet = app.world().resource::<Wet>();
        assert_eq!(wet.0.len(), side * side, "the new column never arrived");
        let ring = (-WATER_RADIUS..=WATER_RADIUS)
            .flat_map(|y| (-WATER_RADIUS..=WATER_RADIUS).map(move |x| IVec2::new(x, y)))
            .map(|step| ChunkCoord(ahead.0 + step));
        for coord in ring {
            assert_eq!(
                wet.0[&coord].is_some(),
                holds_water(coord),
                "{coord:?} was surfaced wrong"
            );
        }
    }

    #[test]
    fn the_mask_says_where_the_water_is() {
        // Per texel, not per tile: a tile with wet and dry corners has the
        // waterline running through it, and where that falls is the tileset's
        // to say. A tile whose corners agree is wet or dry throughout.
        let coord = a_wet_chunk();
        let origin = coord.origin_tile();
        let data = mask_for(coord).data.unwrap();

        let mut wet = 0;
        for row in 0..CHUNK_TILES as i32 {
            for column in 0..CHUNK_TILES as i32 {
                let tile = origin + IVec2::new(column, row);
                let corners = TILE_CORNERS.map(|(_, offset)| is_water(tile + offset));
                let all = corners.iter().all(|corner| *corner);
                let none = !corners.iter().any(|corner| *corner);
                if !all && !none {
                    continue;
                }

                for step_up in 0..SUB as i32 {
                    for step_across in 0..SUB as i32 {
                        let across = (column + MARGIN as i32) * SUB as i32 + step_across;
                        let up = (row + MARGIN as i32) * SUB as i32 + step_up;
                        let down = MASK_SPAN as i32 - 1 - up;
                        let at = ((down * MASK_SPAN as i32 + across) * 4) as usize;
                        assert_eq!(
                            data[at + 3] > 0,
                            all,
                            "the mask and the terrain disagree inside {tile}"
                        );
                    }
                }
                wet += usize::from(all);
            }
        }
        assert!(wet > 0, "a chunk holding water has none in its mask");
    }
}
