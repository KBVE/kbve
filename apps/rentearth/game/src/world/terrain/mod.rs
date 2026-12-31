//! The first planet's ground: one height field the figures stand on and the
//! mesh is built from, streamed in tiles about the eye (`stream`), painted
//! by biome from Poly Haven textures stacked into three arrays (colour,
//! normal, AO/rough/metal), so a tile is one draw whatever biomes it crosses.

use crate::world::planet::Globe;
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::ImageSamplerDescriptor;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler};
use bevy::math::{DVec2, DVec3};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, TextureDimension, TextureViewDescriptor, TextureViewDimension,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

pub mod land;
pub mod scatter;
pub mod shore;
pub mod stream;

use shore::Shore;

/// Metres between the samples a normal is read from.
const STEP: f32 = 1.0;
/// Half the home island's side: it runs from -EDGE to EDGE on x and z, and
/// the planet's land about it.
pub const EDGE: f32 = 256.0;
/// Metres from home, east, west, north or south, the planet's land is drawn
/// and walked.
pub const REACH: f32 = 60_000.0;
/// The sea's surface.
pub const SEA: f32 = 0.0;
/// The sea's surface on the world underfoot: under everything, on a dry one.
pub fn waterline() -> f32 {
    crate::world::planet::now().land.waterline()
}
/// The deepest a figure walks into water.
pub const WADE: f32 = SEA - 0.4;
/// [`WADE`] on the world underfoot.
pub fn wading() -> f32 {
    waterline() + (WADE - SEA)
}

/// Layers in the order `bake/biomes.json` lists them and the shader reads.
const LAYERS: [&str; 8] = [
    "beach", "meadow", "forest", "rock", "snow", "desert", "tundra", "marsh",
];
const BIOMES: &str = include_str!("../../../../bake/biomes.json");

pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.carry_resource::<stream::Stream>()
            .carry_patterns::<Terrain>()
            .init_resource::<Load>();
        app.add_plugins((
            MaterialPlugin::<Ground>::default(),
            scatter::ScatterPlugin,
            shore::ShorePlugin,
        ))
        .add_systems(Startup, (compile, spawn, hold))
        .add_systems(
            Update,
            (
                stack.run_if(resource_exists::<Stacking>),
                rise.run_if(resource_exists::<Rising>),
                stream::stream,
                stream::bend,
            ),
        );
    }
}

/// What the ground draws and has on its way, for the costs log.
#[derive(Resource, Default, Clone, Copy, serde::Serialize)]
pub struct Load {
    pub tiles: usize,
    pub triangles: usize,
    pub building: usize,
    pub waiting: usize,
    /// Tiles built since the game began.
    pub built: u64,
    pub cells: usize,
    /// The scatter cells' far cards; things stood up close are not counted.
    pub card_triangles: usize,
    pub cells_building: usize,
    pub cells_waiting: usize,
}

pub type Ground = ExtendedMaterial<StandardMaterial, Terrain>;

#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct Terrain {
    /// Metres one tile of each layer covers on the ground.
    #[uniform(100)]
    tiles: [Vec4; 2],
    /// Each layer's colour multiplied by this: Poly Haven's grasses are
    /// photographed dry, and another planet's meadow is another colour.
    #[uniform(105)]
    tints: [Vec4; 8],
    /// Those as home has them.
    homely: [Vec4; 8],
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    colour: Handle<Image>,
    #[texture(103, dimension = "2d_array")]
    normal: Handle<Image>,
    #[texture(104, dimension = "2d_array")]
    arm: Handle<Image>,
    /// The shore field, where the swash runs up the beach in time with the
    /// sea's waves: placed as the sea's is.
    #[uniform(106)]
    field: Vec4,
    #[texture(107)]
    #[sampler(108)]
    seabed: Handle<Image>,
    /// Where the eye stands over the ground (x, z), the planet's radius, and
    /// how high the eye is over the ground under it: the ground is bent over
    /// the planet about it, and each tile morphed toward its parent with
    /// distance from it.
    #[storage(109, read_only)]
    round: Handle<ShaderBuffer>,
    /// The world's origin on the patterns, as the sea has it.
    #[uniform(110)]
    origin: Vec4,
}

/// A dry world's ground by home's, toward what its far tiles are.
const RUST: Vec3 = Vec3::new(1.12, 0.8, 0.58);

/// The ground's patterns read from the world's origin, the island's shore
/// only where it is in this world.
impl crate::world::anchor::Patterned for Terrain {
    fn anchored(&mut self, globe: &Globe) {
        let (tiled, home) = (globe.tiled_origin(), globe.home_origin());
        self.origin = Vec4::new(tiled.x, tiled.y, home.x, home.y);
        let dust = match globe.land.sea {
            true => Vec4::ONE,
            false => RUST.extend(1.0),
        };
        self.tints = self.homely.map(|tint| tint * dust);
    }
}

impl MaterialExtension for Terrain {
    fn vertex_shader() -> ShaderRef {
        ROUNDED.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        ROUNDED.into()
    }

    fn deferred_vertex_shader() -> ShaderRef {
        ROUNDED.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

const SHADER: Handle<Shader> = uuid_handle!("6d0e4b7a-2c91-4f3e-8a55-b1c7e90d2f46");
const ROUNDED: Handle<Shader> = uuid_handle!("3f8a2c61-9d4e-4b17-a6e0-7c52d18b94fe");

/// Where the ground is bent about (`base::held`): [`bent`] of the eye.
pub const ROUND: Handle<ShaderBuffer> = uuid_handle!("c5a93f17-2e64-4d8b-b0f1-6a8e27d93c45");

/// Bent over the planet about `eye`, `over` metres over the ground.
pub fn bent(eye: Vec3, over: f32) -> Vec4 {
    let radius = crate::world::planet::now().planet.radius;
    Vec4::new(eye.x, eye.z, radius as f32, over)
}

fn hold(mut buffers: ResMut<Assets<ShaderBuffer>>) {
    crate::base::held::put(&mut buffers, &ROUND, bent(Vec3::ZERO, 0.0));
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &ROUNDED,
        Shader::from_wesl(
            include_str!("rounded.wesl"),
            "rentearth/terrain/rounded.wesl".to_owned(),
        ),
    );
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("terrain.wesl"),
            "rentearth/terrain/terrain.wesl".to_owned(),
        ),
    );
}

#[derive(serde::Deserialize)]
struct Biomes {
    resolution: String,
    layers: Vec<Layer>,
}

#[derive(serde::Deserialize)]
struct Layer {
    biome: String,
    polyhaven: String,
    metres: f32,
    #[serde(default = "untinted")]
    tint: [f32; 3],
}

fn untinted() -> [f32; 3] {
    [1.0; 3]
}

fn biomes() -> Biomes {
    let biomes: Biomes = serde_json::from_str(BIOMES).expect("bake/biomes.json");
    assert!(
        biomes.layers.iter().map(|l| l.biome.as_str()).eq(LAYERS),
        "bake/biomes.json lists its layers as {LAYERS:?}, in that order"
    );
    biomes
}

/// The layers' maps on their way in, and the arrays they become: stacked
/// off the frame thread, as evening a layer and making its mips is millions
/// of texels.
#[derive(Resource)]
struct Stacking {
    maps: [Vec<Handle<Image>>; 3],
    arrays: [Handle<Image>; 3],
    tints: [Vec3; 8],
    task: crate::base::Offload<([Option<Image>; 3], [Vec3; 8])>,
}

/// The shore measured off the frame thread: a few hundred thousand samples
/// of the height field, too many to hold a frame.
#[derive(Resource)]
struct Rising {
    task: crate::base::Offload<Shore>,
    material: Handle<Ground>,
}

fn spawn(
    mut commands: Commands,
    server: Res<AssetServer>,
    images: Res<Assets<Image>>,
    mut grounds: ResMut<Assets<Ground>>,
) {
    let biomes = biomes();
    let mut tiles = [Vec4::ONE; 2];
    let mut tints = [Vec4::ONE; 8];
    for (i, layer) in biomes.layers.iter().enumerate() {
        // Whole tiles to the patterns' repeat (`planet::TILE`).
        let across = (crate::world::planet::TILE as f32 / layer.metres).round();
        tiles[i / 4][i % 4] = crate::world::planet::TILE as f32 / across;
        tints[i] = Vec3::from(layer.tint).extend(1.0);
    }
    let linear = |path: String| {
        server
            .load_builder()
            .with_settings(|s: &mut ImageLoaderSettings| s.is_srgb = false)
            .load(path)
    };
    let mut maps: [Vec<Handle<Image>>; 3] = Default::default();
    for layer in &biomes.layers {
        let at = format!("textures/{}/{}", layer.polyhaven, biomes.resolution);
        maps[0].push(server.load(format!("{at}/color.jpg")));
        maps[1].push(linear(format!("{at}/normal.jpg")));
        maps[2].push(linear(format!("{at}/arm.jpg")));
    }
    // Reserved now and filled once every layer is in, so the ground's
    // material exists from the first frame and draws when its arrays do.
    let arrays = [(); 3].map(|_| images.reserve_handle());
    let material = grounds.add(Ground {
        base: StandardMaterial {
            perceptual_roughness: 0.9,
            ..default()
        },
        extension: Terrain {
            tiles,
            tints,
            homely: tints,
            colour: arrays[0].clone(),
            normal: arrays[1].clone(),
            arm: arrays[2].clone(),
            field: shore::field(Vec2::ZERO),
            seabed: shore::SEABED,
            round: ROUND,
            origin: Vec4::ZERO,
        },
    });
    commands.insert_resource(Stacking {
        maps,
        arrays,
        tints: tints.map(|t| t.truncate()),
        task: default(),
    });
    let task = crate::base::Offload::started(Shore::measure);
    commands.insert_resource(Rising { task, material });
}

fn rise(mut commands: Commands, mut rising: ResMut<Rising>, mut images: ResMut<Assets<Image>>) {
    let Some(shore) = rising.task.done() else {
        return;
    };
    let _ = images.insert(&shore::SEABED, shore.image());
    commands.insert_resource(stream::Stream::new(rising.material.clone(), shore.clone()));
    commands.insert_resource(shore);
    commands.remove_resource::<Rising>();
}

fn stack(
    mut commands: Commands,
    mut stacking: ResMut<Stacking>,
    mut images: ResMut<Assets<Image>>,
) {
    if !stacking.task.busy() {
        if stacking
            .maps
            .iter()
            .flatten()
            .any(|h| images.get(h).is_none())
        {
            return;
        }
        let [colour, normal, arm] = stacking.maps.each_ref().map(|maps| {
            maps.iter()
                .filter_map(|h| images.get(h).cloned())
                .collect::<Vec<Image>>()
        });
        let tints = stacking.tints;
        stacking.task.start(move || {
            // The colour whole, and of the third map its occlusion alone.
            let evenly = |mut layers: Vec<Image>, channels: &[usize]| {
                layers.iter_mut().for_each(|layer| evened(layer, channels));
                layers
            };
            let colour = evenly(colour, &[0, 1, 2]);
            let mut broad = [Vec3::ONE; 8];
            for ((broad, layer), tint) in broad.iter_mut().zip(&colour).zip(tints) {
                *broad = broadly(layer) * tint;
            }
            (
                [arrayed(colour), arrayed(normal), arrayed(evenly(arm, &[0]))],
                broad,
            )
        });
        return;
    };
    let Some((stacked, broad)) = stacking.task.done() else {
        return;
    };
    commands.insert_resource(Broad(broad));
    for (image, array) in stacked.into_iter().zip(&stacking.arrays) {
        match image {
            Some(image) => {
                let _ = images.insert(array, image);
            }
            None => warn!("terrain: layers not stacked; they must be RGBA8 and one size"),
        }
    }
    commands.remove_resource::<Stacking>();
}

/// A layer's colour as a whole, linear: its first level's texels averaged.
fn broadly(layer: &Image) -> Vec3 {
    let Some(data) = layer.data.as_ref() else {
        return Vec3::splat(0.3);
    };
    let texels = (layer.width() * layer.height()) as usize;
    let every = (texels / 4096).max(1);
    let mut sum = Vec3::ZERO;
    let mut count = 0.0_f32;
    for t in (0..texels).step_by(every) {
        let Some(rgb) = data.get(t * 4..t * 4 + 3) else {
            break;
        };
        sum += Vec3::from_array(
            [rgb[0], rgb[1], rgb[2]].map(|c| Color::srgb_u8(c, 0, 0).to_linear().red),
        );
        count += 1.0;
    }
    sum / count.max(1.0)
}

/// Cells a side a layer's broad light and shade is measured in.
const BROAD: usize = 32;

/// A layer's own broad light and shade taken out of `channels` of it, so it
/// can be laid tile beside tile: photographed ground is brighter one side
/// than the other, and its occlusion darker round its edge, and repeated,
/// that is a grid ruled across the land. Each texel is scaled by the whole
/// tile's mean over the mean round it, which is the tile's [`BROAD`] cells
/// a side read through a cubic B-spline, wrapped as the tile is.
fn evened(image: &mut Image, channels: &[usize]) {
    use bevy::render::render_resource::TextureFormat;
    let srgb = match image.texture_descriptor.format {
        TextureFormat::Rgba8UnormSrgb => true,
        TextureFormat::Rgba8Unorm => false,
        _ => return,
    };
    let (w, h) = (image.width() as usize, image.height() as usize);
    let Some(data) = image.data.as_mut() else {
        return;
    };
    if w < BROAD || h < BROAD || data.len() != w * h * 4 {
        return;
    }
    let lit: [f32; 256] = std::array::from_fn(|v| {
        let v = v as f32 / 255.0;
        if srgb { v.powf(2.2) } else { v }
    });
    let stored = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        ((if srgb { v.powf(1.0 / 2.2) } else { v }) * 255.0 + 0.5) as u8
    };
    // Where a texel lies among the cells, as the four it is read from and
    // their B-spline weights.
    let taps = |n: usize| -> Vec<([usize; 4], [f32; 4])> {
        (0..n)
            .map(|i| {
                let at = (i as f32 + 0.5) / n as f32 * BROAD as f32 - 0.5;
                let cell = at.floor();
                let f = at - cell;
                let cells = std::array::from_fn(|k| {
                    (cell as i32 + k as i32 - 1).rem_euclid(BROAD as i32) as usize
                });
                let weights = [
                    (1.0 - f).powi(3) / 6.0,
                    (3.0 * f.powi(3) - 6.0 * f * f + 4.0) / 6.0,
                    (-3.0 * f.powi(3) + 3.0 * f * f + 3.0 * f + 1.0) / 6.0,
                    f.powi(3) / 6.0,
                ];
                (cells, weights)
            })
            .collect()
    };
    let (across, down) = (taps(w), taps(h));
    for &c in channels {
        let mut cells = [[0.0_f32; BROAD]; BROAD];
        for y in 0..h {
            for x in 0..w {
                cells[y * BROAD / h][x * BROAD / w] += lit[data[(y * w + x) * 4 + c] as usize];
            }
        }
        let each = ((w / BROAD) * (h / BROAD)) as f32;
        let mean = cells.iter().flatten().sum::<f32>() / (w * h) as f32;
        for (y, (rows, row_weights)) in down.iter().enumerate() {
            let mut row = [0.0_f32; BROAD];
            for (r, weight) in rows.iter().zip(row_weights) {
                for (into, cell) in row.iter_mut().zip(&cells[*r]) {
                    *into += weight * cell / each;
                }
            }
            for (x, (columns, weights)) in across.iter().enumerate() {
                let broad: f32 = columns.iter().zip(weights).map(|(k, w)| row[*k] * w).sum();
                let texel = &mut data[(y * w + x) * 4 + c];
                *texel = stored(lit[*texel as usize] * (mean / broad.max(0.02)).clamp(0.5, 2.0));
            }
        }
    }
}

/// One texture array of the layers, each with its own mip chain: on the GPU
/// a layer's mips follow it, layer after layer.
fn arrayed(layers: Vec<Image>) -> Option<Image> {
    let first = layers.first()?;
    let (size, format) = (
        first.texture_descriptor.size,
        first.texture_descriptor.format,
    );
    let mut data = Vec::new();
    let (mut levels, mut count) = (1, 0);
    for mut layer in layers {
        if layer.texture_descriptor.size != size || layer.texture_descriptor.format != format {
            return None;
        }
        if !crate::actors::model::mipmapped(&mut layer) {
            return None;
        }
        levels = layer.texture_descriptor.mip_level_count;
        data.extend(layer.data?);
        count += 1;
    }
    let mut image = Image {
        data: Some(data),
        texture_view_descriptor: Some(TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..default()
        }),
        asset_usage: RenderAssetUsages::RENDER_WORLD,
        sampler: ImageSampler::Descriptor(ImageSamplerDescriptor {
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            mipmap_filter: ImageFilterMode::Linear,
            anisotropy_clamp: 16,
            address_mode_u: ImageAddressMode::Repeat,
            address_mode_v: ImageAddressMode::Repeat,
            ..default()
        }),
        ..default()
    };
    let descriptor = &mut image.texture_descriptor;
    descriptor.size = Extent3d {
        depth_or_array_layers: count,
        ..size
    };
    descriptor.dimension = TextureDimension::D2;
    descriptor.format = format;
    descriptor.mip_level_count = levels;
    Some(image)
}

/// [`normal`] at a place on the plane.
pub fn normal_at(globe: &Globe, on: DVec2) -> Vec3 {
    let e = (STEP * 0.5) as f64;
    let h = |x: f64, z: f64| height_at(globe, on + DVec2::new(x, z));
    Vec3::new(h(-e, 0.0) - h(e, 0.0), STEP, h(0.0, -e) - h(0.0, e)).normalize()
}

pub fn normal(x: f32, z: f32) -> Vec3 {
    let e = STEP * 0.5;
    Vec3::new(
        height(x - e, z) - height(x + e, z),
        2.0 * e,
        height(x, z - e) - height(x, z + e),
    )
    .normalize()
}

/// Ground height at `(x, z)` in the world as it is now.
pub fn height(x: f32, z: f32) -> f32 {
    height_on(&crate::world::planet::now(), x, z)
}

/// Ground height at `(x, z)` in the world `globe` lays out.
pub fn height_on(globe: &Globe, x: f32, z: f32) -> f32 {
    height_at(globe, globe.plane(Vec3::new(x, 0.0, z)))
}

/// Ground height at a place on the plane: the home island, and past its sea
/// the planet's own land, shelved and barred at its coasts as the island's are.
pub fn height_at(globe: &Globe, on: DVec2) -> f32 {
    let at = Spot::of(globe, on);
    let isled = globe.land.island;
    if isled && at.out <= EDGE {
        return island(at.home.x as f32, at.home.y as f32);
    }
    let land = match globe.land.sea {
        true => barred(shore::strand(globe.land.height(at.way), at.out), at.home),
        false => globe.land.height(at.way),
    };
    match !isled || at.out >= ISLAND_SEA {
        true => land,
        false => island(at.home.x as f32, at.home.y as f32)
            .lerp(land, smoothstep(EDGE, ISLAND_SEA, at.out)),
    }
}

/// A place as the ground is made from it: where it lies from the planet's
/// middle, and on home's plane, which the island and the noise are drawn on.
struct Spot {
    way: DVec3,
    home: DVec2,
    /// Metres from home, or past any island's reach where home's plane does
    /// not run.
    out: f32,
}

impl Spot {
    fn of(globe: &Globe, on: DVec2) -> Self {
        let way = globe.way_at(on);
        let home = globe.from_home(way);
        Self {
            way: DVec3::from_array(way) * globe.planet.radius,
            home: home.unwrap_or(on),
            out: home.map_or(f32::MAX, |home| home.length() as f32),
        }
    }
}

/// Metres from the middle by which the island's own sea has given way to the
/// planet's.
const ISLAND_SEA: f32 = 2.0 * EDGE;

/// How many times higher than the island's the tree line, snow line and bare
/// rock lie `out` from home: the island's own, and past its sea the planet's.
fn bands(land: &land::Land, out: f32) -> f32 {
    match land.island {
        true => 1.0 + (land.bands - 1.0) * smoothstep(EDGE, ISLAND_SEA, out),
        false => land.bands,
    }
}

/// The home island. Rolling land round the middle, a beach to the east,
/// mountains rising to the west, and the sea all round well inside its edge.
/// The middle is kept gentle for the cast standing there.
fn island(x: f32, z: f32) -> f32 {
    let hills = (fbm(x * 0.008, z * 0.008, 4) - 0.5) * 14.0;
    let detail = noise(x * 0.09, z * 0.09) * 0.8 + noise(x * 0.21 + 9.0, z * 0.21 - 4.0) * 0.3;
    let land = 8.0 + hills + detail;
    let shore = x + (noise(z * 0.01 + 3.0, 1.7) - 0.5) * 90.0;
    // The other coasts lie round the middle, in and out by a bay's width.
    let out = x.hypot(z) + (fbm(x * 0.006 + 11.0, z * 0.006 - 7.0, 3) - 0.5) * 80.0;
    let offshore = smoothstep(90.0, 170.0, shore).max(smoothstep(COAST - 60.0, COAST, out));
    let west = smoothstep(-40.0, -150.0, x + (noise(z * 0.012, 5.3) - 0.5) * 70.0);
    let ridged = 1.0 - (fbm(x * 0.011 + 40.0, z * 0.011, 4) * 2.0 - 1.0).abs();
    // They come down to the coast as a slope, not into it as a wall.
    let mountains = west
        * (20.0 + 60.0 * ridged * ridged)
        * (1.0 - smoothstep(COAST - 110.0, COAST - 20.0, out));
    let h = (land + mountains) * (1.0 - offshore) - 12.0 * offshore;
    let middle = smoothstep(12.0, 34.0, x.hypot(z));
    barred(
        shelved((8.0 + detail * 0.4) * (1.0 - middle) + h * middle),
        DVec2::new(x as f64, z as f64),
    )
}

/// How far from the middle the island's coast lies, give or take its bays:
/// the sea is deep again short of the ground's edge.
const COAST: f32 = 200.0;

/// The shelf is not a plane: it lies in bars with channels between, tens of
/// metres across, a third shallower here and deeper there. Over a bar a wave
/// slows and breaks sooner and its crest bends round to face it; over a
/// channel it runs on. On an even shelf every crest kept the shoreline's
/// shape and broke on one line.
fn barred(h: f32, home: DVec2) -> f32 {
    if h >= SEA {
        return h;
    }
    let depth = SEA - h;
    let on_shelf = smoothstep(0.15, 0.8, depth) * (1.0 - smoothstep(3.0, 7.0, depth));
    let bar = (noise64(home.x * 0.031 + 11.0, home.y * 0.043) - 0.5) * 2.0;
    SEA - depth * (1.0 + 0.35 * bar * on_shelf)
}

/// Under the sea, a sandy beach's shelf: depth comes on slowly for the first
/// tens of metres out, about one in fifty, then steepens to the open sea's.
/// The land fell straight on under the water as steeply as it came down, so
/// waves reached breaking depth a metre off the sand and broke along their
/// whole crest at once: foam appeared at the shore from nowhere rather than
/// rolling in as a bore across a surf zone.
fn shelved(h: f32) -> f32 {
    if h >= SEA {
        // And above it, a foreshore: the beach's first couple of metres of
        // height come on at a third of the land's own slope, about one in
        // ten. The land rose from the water at one in three, where a swash
        // has a metre to run and the waterline scarcely moved.
        let up = h - SEA;
        return SEA + up * (0.3 + 0.7 * smoothstep(0.0, 2.5, up));
    }
    let depth = SEA - h;
    SEA - depth * (0.12 + 0.88 * smoothstep(2.0, 14.0, depth))
}

/// How much of each biome but the meadow lies at a point: beach, forest,
/// snow, rock, desert, tundra, marsh; the meadow is what they leave.
pub fn biome(x: f32, z: f32, y: f32, up: f32, ashore: f32) -> [f32; 7] {
    let globe = crate::world::planet::now();
    biome_at(&globe, globe.plane(Vec3::new(x, 0.0, z)), y, up, ashore)
}

/// [`biome`] at a place on the plane.
pub fn biome_at(globe: &Globe, on: DVec2, y: f32, up: f32, ashore: f32) -> [f32; 7] {
    let at = Spot::of(globe, on);
    let (x, z) = (at.home.x, at.home.y);
    let ground = Underfoot {
        high: y / bands(&globe.land, at.out),
        y,
        up,
        inland: -ashore,
        wobble: noise64(x * 0.07 + 2.0, z * 0.07 - 6.0) - 0.5,
        woods: smoothstep(0.52, 0.62, fbm64(x * 0.02 + 11.0, z * 0.02 - 3.0, 3)),
        wet: smoothstep(0.45, 0.6, fbm64(x * 0.0005 - 7.0, z * 0.0005 + 5.0, 3)),
    };
    cover(&globe.land.climate(at.way), &ground)
}

/// Each of [`cover`]'s layers (beach, forest, snow, rock, desert, tundra,
/// marsh), then the meadow they leave, as it shows from high up: growth far
/// greener and darker over kilometres than its ground texture's mean.
pub const AFAR: [Vec3; 8] = [
    Vec3::new(0.42, 0.36, 0.24),
    Vec3::new(0.02, 0.05, 0.02),
    Vec3::new(0.78, 0.8, 0.84),
    Vec3::new(0.15, 0.135, 0.115),
    Vec3::new(0.52, 0.36, 0.17),
    Vec3::new(0.16, 0.15, 0.1),
    Vec3::new(0.05, 0.08, 0.045),
    Vec3::new(0.11, 0.15, 0.045),
];
/// Of ground seen from too far to show its woods' patches, how much is wood;
/// of its wet flats, how much is marsh.
pub const WOODED: f32 = 0.35;
pub const WET: f32 = 0.5;

/// [`cover`]'s `shares` painted in [`AFAR`].
pub fn afar(shares: &[f32; 7]) -> Vec3 {
    let meadow = (1.0 - shares.iter().sum::<f32>()).max(0.0);
    shares
        .iter()
        .chain([meadow].iter())
        .zip(AFAR)
        .map(|(w, t)| t * *w)
        .sum()
}

/// How far ground's colour from afar goes from its texture's mean to [`AFAR`].
const SEEN_AFAR: f32 = 0.75;

/// Each layer's colour as a whole, for ground too far off to show its
/// texture: set once the layers are stacked ([`stack`]).
#[derive(Resource, Clone, Copy)]
pub struct Broad(pub [Vec3; 8]);

/// Ground of these biome shares as it shows from afar (`world::relief`).
pub fn seen_afar(broad: &[Vec3; 8], w: &[f32; 7]) -> Vec3 {
    let meadow = (1.0 - w.iter().sum::<f32>()).max(0.0);
    // Layers as the shader lists them: beach, meadow, forest, rock,
    // snow, desert, tundra, marsh; the weights as `cover` gives them.
    let textured = broad[0] * w[0]
        + broad[1] * meadow
        + broad[2] * w[1]
        + broad[3] * w[3]
        + broad[4] * w[2]
        + broad[5] * w[4]
        + broad[6] * w[5]
        + broad[7] * w[6];
    textured.lerp(afar(w), SEEN_AFAR)
}

/// The sea's floor, the shore's sand; the shader lays the water over it.
pub fn seen_wet(broad: &[Vec3; 8]) -> Vec3 {
    broad[0].lerp(AFAR[0], SEEN_AFAR)
}

/// What [`cover`] reads of a place's ground.
pub struct Underfoot {
    /// Metres over the sea, in the island's bands.
    pub high: f32,
    pub y: f32,
    /// The ground's normal's up.
    pub up: f32,
    /// Metres from the shoreline, negative out to sea.
    pub inland: f32,
    /// A little noise either side of nought, so lines between biomes wander.
    pub wobble: f32,
    /// How thick the woods would stand here, and whether its hollows hold
    /// water, nought to one.
    pub woods: f32,
    pub wet: f32,
}

/// Steep ground is rock whatever its height, then snow over the heights,
/// then sand by the water: by how far the shoreline is, so a steep coast has
/// its strip of sand too, and by height, so a low one has a wide one. The
/// climate moves the snow and tree lines, thickens or thins the woods, and
/// takes what they leave for desert where it is dry, tundra where it is cold
/// and marsh on wet flats.
pub fn cover(climate: &land::Climate, g: &Underfoot) -> [f32; 7] {
    let away = climate.away;
    // The height on home's snow and tree lines.
    let cold = g.high + climate.chill * away;
    // Snow lies on all but the steepest faces over the snow line, and rock
    // shows where it cannot.
    let snow = smoothstep(38.0, 48.0, cold + g.wobble * 12.0) * smoothstep(0.55, 0.7, g.up);
    let rock = 1.0 - smoothstep(0.72, 0.86, g.up) + smoothstep(55.0, 70.0, g.high) * 0.5;
    // Right at the water the sea has ground even a cliff's foot to sand.
    let rock = rock.clamp(0.0, 1.0) * smoothstep(2.0, 5.0, g.inland) * (1.0 - snow);
    let sand = (1.0 - smoothstep(SEA + 1.4, SEA + 2.8, g.y + g.wobble * 1.6))
        .max(1.0 - smoothstep(6.0, 13.0, g.inland + g.wobble * 6.0));
    let beach = sand * (1.0 - rock) * (1.0 - snow);
    let left = (1.0 - beach - snow - rock).max(0.0);
    let tundra = smoothstep(26.0, 34.0, cold + g.wobble * 6.0) * away;
    // Steppe is grass thinning over sand; desert, bare sand.
    let desert = smoothstep(0.55, 0.92, climate.dry + g.wobble * 0.1).max(1.0 - climate.life)
        * (1.0 - tundra)
        * away;
    let marsh = smoothstep(0.75, 0.9, 1.0 - climate.dry)
        * smoothstep(0.985, 0.995, g.up)
        * (1.0 - smoothstep(12.0, 30.0, g.y))
        * g.wet
        * (1.0 - tundra)
        * (1.0 - desert)
        * away;
    let thick = (g.woods * (1.0 + (climate.woods / WOODED - 1.0) * away)).min(1.0);
    let growing = 1.0 - (1.0 - climate.life) * away;
    let forest = thick
        * (1.0 - smoothstep(24.0, 32.0, cold))
        * (1.0 - rock)
        * (1.0 - snow)
        * (1.0 - beach)
        * (1.0 - tundra)
        * (1.0 - desert)
        * (1.0 - marsh)
        * growing;
    [
        beach,
        forest,
        snow,
        rock,
        left * desert,
        left * tundra,
        left * marsh,
    ]
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash(x: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (z as u32).wrapping_mul(0xd816_3841);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// Value noise in nought to one.
pub fn noise(x: f32, z: f32) -> f32 {
    let (cx, cz) = (x.floor(), z.floor());
    let (fx, fz) = (x - cx, z - cz);
    let (sx, sz) = (fx * fx * (3.0 - 2.0 * fx), fz * fz * (3.0 - 2.0 * fz));
    let (ix, iz) = (cx as i32, cz as i32);
    let a = hash(ix, iz) + (hash(ix + 1, iz) - hash(ix, iz)) * sx;
    let b = hash(ix, iz + 1) + (hash(ix + 1, iz + 1) - hash(ix, iz + 1)) * sx;
    a + (b - a) * sz
}

/// [`noise`] at a place whose numbers are too large for an f32: its lattice
/// cell in whole numbers, and only the share across the cell narrowed.
pub fn noise64(x: f64, z: f64) -> f32 {
    let (cx, cz) = (x.floor(), z.floor());
    let (fx, fz) = ((x - cx) as f32, (z - cz) as f32);
    let (sx, sz) = (fx * fx * (3.0 - 2.0 * fx), fz * fz * (3.0 - 2.0 * fz));
    let (ix, iz) = (cx as i64 as i32, cz as i64 as i32);
    let a = hash(ix, iz) + (hash(ix.wrapping_add(1), iz) - hash(ix, iz)) * sx;
    let b = hash(ix, iz.wrapping_add(1))
        + (hash(ix.wrapping_add(1), iz.wrapping_add(1)) - hash(ix, iz.wrapping_add(1))) * sx;
    a + (b - a) * sz
}

fn fbm64(x: f64, z: f64, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut total) = (0.0, 0.5, 1.0, 0.0);
    for o in 0..octaves {
        sum += noise64(x * freq + o as f64 * 17.3, z * freq - o as f64 * 9.1) * amp;
        total += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / total
}

fn fbm(x: f32, z: f32, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut total) = (0.0, 0.5, 1.0, 0.0);
    for o in 0..octaves {
        sum += noise(x * freq + o as f32 * 17.3, z * freq - o as f32 * 9.1) * amp;
        total += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ground_is_the_same_ground_wherever_the_world_is_laid() {
        let home = Globe::starter();
        let by = Vec2::new(3_000.0, -2_000.0);
        let shifted = home.shifted(by);
        for (x, z) in [
            (0.0, 0.0),
            (120.0, -40.0),
            (900.0, 700.0),
            (5_000.0, -3_000.0),
        ] {
            let was = height_on(&home, x, z);
            let now = height_on(&shifted, x - by.x, z - by.y);
            assert!((was - now).abs() < 1e-3, "{x},{z}: {was} {now}");
        }
        let far = (0..40).fold(home, |g, _| g.shifted(Vec2::new(4_000.0, 0.0)));
        let relaid = far.laid_under(Vec3::new(100.0, 0.0, 50.0));
        let by = crate::world::anchor::Rebased {
            from: far,
            to: relaid,
        };
        for at in [
            Vec3::ZERO,
            Vec3::new(700.0, 0.0, -300.0),
            Vec3::new(-2_000.0, 0.0, 900.0),
        ] {
            let was = height_on(&far, at.x, at.z);
            let there = by.place(at);
            let now = height_on(&relaid, there.x, there.z);
            assert!((was - now).abs() < 0.05, "{at}: {was} {now}");
        }
    }

    #[test]
    fn a_layer_brighter_one_side_is_evened_and_keeps_its_grain() {
        const SIDE: usize = 64;
        let mut data = Vec::new();
        for y in 0..SIDE {
            for x in 0..SIDE {
                let broad = 110.0 + 40.0 * (x as f32 / SIDE as f32 * std::f32::consts::TAU).sin();
                let grain = if (x + y) % 2 == 0 { 20.0 } else { -20.0 };
                data.extend([(broad + grain) as u8, 200, 0, 255]);
            }
        }
        let mut image = Image::new(
            Extent3d {
                width: SIDE as u32,
                height: SIDE as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            bevy::render::render_resource::TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        let spread = |image: &Image| {
            let data = image.data.as_ref().unwrap();
            let column = |x: usize| {
                (0..SIDE)
                    .map(|y| data[(y * SIDE + x) * 4] as f32)
                    .sum::<f32>()
                    / SIDE as f32
            };
            let means: Vec<f32> = (0..SIDE / 2)
                .map(|i| (column(2 * i) + column(2 * i + 1)) / 2.0)
                .collect();
            means.iter().cloned().fold(f32::MIN, f32::max)
                - means.iter().cloned().fold(f32::MAX, f32::min)
        };
        let before = spread(&image);
        evened(&mut image, &[0]);
        let after = spread(&image);
        assert!(before > 70.0 && after < 20.0, "{before} to {after}");
        let data = image.data.as_ref().unwrap();
        let grain = (data[0] as f32 - data[4] as f32).abs();
        assert!(grain > 20.0, "the grain went with the shade: {grain}");
        assert!(
            data.chunks(4).all(|texel| texel[1] == 200),
            "a channel not asked for changed"
        );
    }

    #[test]
    fn biomes_json_lists_the_shaders_layers() {
        assert_eq!(biomes().layers.len(), LAYERS.len());
    }

    #[test]
    fn the_shelf_deepens_steadily_to_the_open_sea() {
        let mut last = SEA;
        for d in 1..=24 {
            let h = shelved(SEA - d as f32 * 0.5);
            assert!(h < last, "deeper going out");
            last = h;
        }
        assert!(
            SEA - shelved(SEA - 2.0) < 0.3,
            "the first metres are shallow"
        );
        assert!(
            SEA - shelved(SEA - 12.0) > 10.0,
            "the open sea is still deep"
        );
    }

    #[test]
    fn the_middle_is_dry_land_and_the_sea_lies_all_round() {
        assert!(height(0.0, 0.0) > SEA + 2.0);
        let rim = EDGE - 8.0;
        for along in (-248..=248).step_by(8).map(|n| n as f32) {
            for (x, z) in [(rim, along), (-rim, along), (along, rim), (along, -rim)] {
                assert!(height(x, z) < WADE, "ground at the edge, {x} {z}");
            }
        }
    }

    #[test]
    fn the_island_keeps_its_sea_and_the_planets_land_lies_west() {
        for bearing in 0..36 {
            let (s, c) = (bearing as f32 * 10f32.to_radians()).sin_cos();
            for out in [EDGE * 1.5, ISLAND_SEA, 1_200.0] {
                let h = height(s * out, c * out);
                assert!(h < WADE, "ground {h} at {out} m on bearing {bearing}");
            }
        }
        let ashore = (10..40).any(|k| height(-(k as f32) * 250.0, 0.0) > SEA + 5.0);
        assert!(ashore, "no land within ten kilometres west");
    }

    fn flat(high: f32) -> Underfoot {
        Underfoot {
            high,
            y: high * 18.0,
            up: 1.0,
            inland: 400.0,
            wobble: 0.0,
            woods: 1.0,
            wet: 1.0,
        }
    }

    #[test]
    fn the_climate_leaves_home_as_it_was_and_strips_a_bare_planet() {
        let mild = land::Climate {
            chill: 0.0,
            dry: 0.3,
            woods: WOODED,
            life: 1.0,
            away: 1.0,
        };
        let home = land::Climate {
            away: 0.0,
            dry: 1.0,
            chill: 30.0,
            woods: 0.0,
            life: 0.0,
        };
        let [.., desert, tundra, marsh] = cover(&home, &flat(10.0));
        assert_eq!((desert, tundra, marsh), (0.0, 0.0, 0.0));
        assert_eq!(
            cover(&home, &flat(10.0)),
            cover(&land::Climate { away: 0.0, ..mild }, &flat(10.0))
        );
        let [_, forest, ..] = cover(&mild, &flat(10.0));
        assert!(forest > 0.9, "woods stand in a mild wet lowland");
        let bare = land::Climate {
            dry: 1.0,
            life: 0.0,
            ..mild
        };
        let w = cover(&bare, &flat(10.0));
        assert!(w[1] == 0.0 && w[4] > 0.99, "{w:?}");
        let cool = land::Climate {
            chill: 32.0,
            ..mild
        };
        assert!(
            cover(&cool, &flat(5.0))[5] > 0.9,
            "tundra past the tree line"
        );
        let wet = land::Climate { dry: 0.0, ..mild };
        assert!(cover(&wet, &flat(0.5))[6] > 0.9, "marsh on wet flats");
    }

    #[test]
    fn weights_never_sum_past_one() {
        for (x, z) in [(0.0, 0.0), (120.0, 30.0), (-220.0, -90.0), (-40.0, 150.0)] {
            let y = height(x, z);
            let w = biome(x, z, y, normal(x, z).y, -40.0);
            assert_eq!(&w[4..], &[0.0; 3], "home's own ground");
            assert!(w.iter().all(|v| (0.0..=1.0).contains(v)));
            assert!(w.iter().sum::<f32>() <= 1.0 + 1e-4, "{w:?} at {x},{z}");
        }
    }
}
