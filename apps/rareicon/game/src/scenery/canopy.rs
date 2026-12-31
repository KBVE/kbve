//! The atlas carries [`leaf::Baked`] data rather than colour, and the shader
//! reads the season off a uniform, so the year turns without rebaking pixels.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{Image, ImageSampler};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, Origin3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect, TextureDimension, TextureFormat,
};
use bevy::render::renderer::RenderQueue;
use bevy::render::texture::GpuImage;
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems};
use bevy::shader::ShaderRef;

use rareicon_world::props::shape_of;

use crate::scenery::leaf::{self, MASSES_MOST, Season};
use crate::scenery::tree::{self, CANVAS_HEIGHT, CANVAS_WIDTH, lerp};
use crate::world::calendar::Calendar;
use crate::world::daylight::{TimeOfDay, sun_strength};
use crate::world::forge::{Key, Pending};
use crate::world::terrain::hash;

/// Put together at startup: the view's constants go in front of the source.
const SHADER: Handle<Shader> = uuid_handle!("5f0c3a8e-2b1d-4c6e-9a47-1e8d2f6b9c30");

/// How far round the player's body, in scene units, a tree in front of it is
/// seen through: a crown's breadth, so one standing in a cut house's doorway
/// or over the lane does not hide them.
const ROUND: f32 = 3.0;

/// How much of that round's edge eases back to solid, as a fraction of it.
const RIM: f32 = 0.35;

/// How much of a tree is taken away where it is seen through: blended, as a
/// crown already is, not dithered.
const THROUGH: f32 = 0.6;

/// How far above its feet the middle of a body is, in scene units.
const BODY_MIDDLE: f32 = 0.8;

/// What a tree is drawn on: its drawing cut into a mesh, in its own pixels
/// with the foot at the origin. Kept on the tree, which stays in world pixels
/// with the rest of the game; `iso::canopy` stands it up at its foot.
#[derive(Component, Debug, Clone)]
#[require(Transform, Visibility)]
pub struct Form(pub Handle<Mesh>);

/// What it is drawn with: the forest's material, or one of its own while it
/// is [`Apart`].
#[derive(Component, Debug, Clone)]
pub struct Paint(pub Handle<CanopyMaterial>);

/// One material for every tree so they batch: nothing in here may be per tree.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct CanopyMaterial {
    /// growth, waxing (0/1), turn, mark strength.
    #[uniform(0)]
    pub season: Vec4,
    /// Sway in world units, wave speed, wavelength, gust strength; sway and
    /// gust at full strength, scaled in the shader by `weather.wesl`.
    #[uniform(0)]
    pub wind: Vec4,
    /// Drawings across, bands down, how far a felled tree has faded out (only
    /// ever set on its own copy), sun strength.
    #[uniform(0)]
    pub grid: Vec4,
    /// Fall angle in radians, how fast it is turning, shake throw in pixels,
    /// shake beat. Zero on the forest's shared material; a struck or falling
    /// tree is given a copy of its own to write into.
    #[uniform(0)]
    pub fell: Vec4,
    /// Ground offset per pixel of height, from `actor::shadow::throw`.
    #[uniform(0)]
    pub thrown: Vec4,
    /// [`crate::iso::globals::GLOBALS`], for where the player is: written
    /// into the forest's shared material, it re-extracted every tree every
    /// frame the player moved.
    #[texture(9, sample_type = "float", filterable = false)]
    pub globals: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub atlas: Handle<Image>,
    /// Ordinary colour, not data; in the same material so a tree is one mesh.
    #[texture(5)]
    #[sampler(6)]
    pub wood: Handle<Image>,
}

impl Material for CanopyMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        // The pool and the shade are ink over the ground.
        AlphaMode::Blend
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

/// A tree that is neither struck nor falling.
pub const STANDING: Vec4 = Vec4::ZERO;

pub fn season_uniform(season: Season, marks: f32) -> Vec4 {
    Vec4::new(
        season.growth,
        if season.waxing { 1.0 } else { 0.0 },
        season.turn,
        marks,
    )
}

/// Off by default: the marks are the one shader feature with no CPU twin, so
/// the CPU and GPU trees match until this is raised.
pub const MARKS: f32 = 0.0;

/// Sway lands on whole texels, so much less than four pixels at the head rounds
/// to nothing on the lower bands. The wavelength is negative so the wave travels
/// with [`crate::scenery::wind::Wind::heading`], the same way the fallen leaf does.
pub const WIND: Vec4 = Vec4::new(5.0, 1.05, -0.011, 0.45);

pub fn year(through: f32) -> Season {
    let through = through.rem_euclid(1.0);
    if through >= BUDDING {
        // Buds set in late winter so spring does not open from bare wood.
        Season {
            growth: BUD_SET * (through - BUDDING) / (1.0 - BUDDING),
            waxing: true,
            turn: 0.0,
        }
    } else if through < SPRING {
        Season {
            growth: lerp(BUD_SET, 1.0, through / SPRING),
            waxing: true,
            turn: 0.0,
        }
    } else if through < SUMMER {
        Season::HIGH_SUMMER
    } else if through < TURNING {
        Season {
            growth: 1.0,
            waxing: false,
            turn: (through - SUMMER) / (TURNING - SUMMER),
        }
    } else if through < FALLING {
        Season {
            growth: 1.0 - (through - TURNING) / (FALLING - TURNING),
            waxing: false,
            turn: 1.0,
        }
    } else {
        Season::WINTER
    }
}

/// Fraction of the year the buds set at, and the growth they reach by spring.
const BUDDING: f32 = 0.93;
const BUD_SET: f32 = 0.06;

const SPRING: f32 = 0.16;
const SUMMER: f32 = 0.52;
const TURNING: f32 = 0.70;
const FALLING: f32 = 0.86;

/// Every tree's art, held in slots of shared atlases so the forest is one
/// material and batches.
#[derive(Resource)]
pub struct Canopies {
    pub material: Handle<CanopyMaterial>,
    pub cuts: Handle<Image>,
    pub cut_layout: Handle<TextureAtlasLayout>,
    atlas: Handle<Image>,
    wood: Handle<Image>,
    held: HashMap<u32, Held>,
    painting: Pending<Painted, Sheet>,
    /// Painted, but every slot is on a tree someone can see.
    waiting: HashMap<u32, Painted>,
    free: Vec<u32>,
    blits: Vec<Blit>,
}

/// A slot's art, written into the GPU's copy of an atlas where it stands. A
/// changed `Image` is sent whole, and three atlases whole is 38 MiB a slot.
struct Blit {
    image: AssetId<Image>,
    left: u32,
    top: u32,
    wide: u32,
    pixels: Vec<[u8; 4]>,
}

/// A drawing being painted; never dropped for distance, a tree that asked is
/// still waiting on it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sheet(u32);

impl Key for Sheet {
    fn within(self, _: Self, _: i32) -> bool {
        true
    }
}

/// Every placed drawing re-sends the atlases, so the ones that land together
/// go up together, a few a frame.
const PLACED_PER_FRAME: usize = 8;

/// A drawing in a slot.
pub struct Held {
    pub slot: u32,
    pub plain: Handle<Mesh>,
    pub ringed: Handle<Mesh>,
    /// What is left where it was felled: the roots and the foot of the trunk.
    pub stump: Handle<Mesh>,
    pub cell: tree::Cell,
}

impl Canopies {
    pub fn get(&self, drawing: u32) -> Option<&Held> {
        self.held.get(&drawing)
    }

    /// Paints a drawing in the background, once, if it is not held already.
    pub fn want(&mut self, drawing: u32) {
        if !self.held.contains_key(&drawing) && !self.waiting.contains_key(&drawing) {
            self.painting.start(Sheet(drawing), move || paint(drawing));
        }
    }

    /// A free slot, or the slot of a drawing no tree is showing. Only taken when
    /// there is no free one, so a drawing walked away from is still there to
    /// walk back to.
    fn slot_for(&mut self, in_use: &HashSet<u32>) -> Option<u32> {
        if let Some(slot) = self.free.pop() {
            return Some(slot);
        }
        let idle = *self
            .held
            .keys()
            .find(|drawing| !in_use.contains(*drawing))?;
        self.held.remove(&idle).map(|held| held.slot)
    }
}

/// Puts what has finished painting into slots.
pub fn hang(
    mut canopies: ResMut<Canopies>,
    mut meshes: ResMut<Assets<Mesh>>,
    standing: Query<&tree::Rooted>,
    stumps: Query<&tree::Stump>,
    shown: Query<(), Or<(Changed<tree::Rooted>, Changed<tree::Stump>)>>,
    mut felled: RemovedComponents<tree::Rooted>,
    mut grubbed: RemovedComponents<tree::Stump>,
    mut starved: Local<bool>,
) {
    let landed = canopies.painting.collect(PLACED_PER_FRAME);
    let mut arrived = false;
    for (Sheet(drawing), painted) in landed {
        canopies.waiting.insert(drawing, painted);
        arrived = true;
    }
    let let_go = felled.read().count() + grubbed.read().count() > 0;
    if canopies.waiting.is_empty()
        || (*starved && !arrived && !let_go && canopies.free.is_empty() && shown.is_empty())
    {
        return;
    }
    let ready: Vec<u32> = canopies
        .waiting
        .keys()
        .copied()
        .take(PLACED_PER_FRAME)
        .collect();
    let in_use: HashSet<u32> = match canopies.free.len() >= ready.len() {
        true => HashSet::new(),
        false => standing
            .iter()
            .map(|tree| tree.drawing)
            .chain(stumps.iter().map(|stump| stump.drawing))
            .collect(),
    };
    *starved = false;
    for drawing in ready {
        let Some(slot) = canopies.slot_for(&in_use) else {
            *starved = true;
            break;
        };
        let Some(painted) = canopies.waiting.remove(&drawing) else {
            continue;
        };
        place(&mut canopies, drawing, slot, &painted, &mut meshes);
    }
}

pub struct CanopyPlugin;

impl Plugin for CanopyPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<CanopyMaterial>::default())
            .add_systems(Startup, (build, compile))
            .add_systems(Update, hang.run_if(resource_exists::<Canopies>))
            .add_systems(
                Update,
                (
                    follow_the_sun,
                    lamplight,
                    // The museum's grove writes its own year to the same uniform.
                    walk_the_year.run_if(not(crate::museum::open)),
                    see_through.after(crate::iso::Placing),
                )
                    .in_set(crate::GameSet::Present),
            );
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .init_resource::<PendingBlits>()
                .add_systems(ExtractSchedule, take_blits)
                .add_systems(Render, send_blits.in_set(RenderSystems::PrepareResources));
        }
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(
            format!(
                "{}const ISO_STUMP: f32 = {STUMP:?};\nconst CANOPY_ROUND: f32 = {ROUND:?};\nconst CANOPY_RIM: f32 = {RIM:?};\nconst CANOPY_THROUGH: f32 = {THROUGH:?};\n{}",
                crate::iso::shader_constants(),
                include_str!("canopy.wesl")
            ),
            "rareicon/scenery/canopy.wesl",
        ),
    );
}

pub fn build(
    mut commands: Commands,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<CanopyMaterial>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
) {
    let atlas = images.add(blank(
        CANVAS_WIDTH * ACROSS,
        CANVAS_HEIGHT * BANDS as u32 * DOWN,
        TextureFormat::Rgba8Unorm,
    ));
    let wood = images.add(blank(
        CANVAS_WIDTH * ACROSS,
        CANVAS_HEIGHT * DOWN,
        TextureFormat::Rgba8UnormSrgb,
    ));
    let throw = crate::actor::shadow::throw_at(sun_strength(0.5));
    let material = materials.add(CanopyMaterial {
        season: season_uniform(Season::HIGH_SUMMER, MARKS),
        wind: WIND,
        fell: STANDING,
        thrown: Vec4::new(throw.x, throw.y, 0.0, 0.0),
        globals: crate::iso::globals::GLOBALS,
        grid: Vec4::new(ACROSS as f32, (DOWN as usize * BANDS) as f32, 0.0, 0.0),
        atlas: atlas.clone(),
        wood: wood.clone(),
    });

    let canopies = Canopies {
        material,
        cuts: images.add(blank(
            tree::CUT_WIDE * SLOTS,
            tree::CUT_HIGH * tree::CHOP_STEPS * 2,
            TextureFormat::Rgba8UnormSrgb,
        )),
        cut_layout: layouts.add(tree::cut_layout()),
        atlas,
        wood,
        held: HashMap::default(),
        painting: Pending::default(),
        waiting: HashMap::default(),
        free: (0..SLOTS).rev().collect(),
        blits: Vec::new(),
    };
    let bare = Crown {
        masses: Vec::new(),
        top: 0.0,
        bottom: 0.0,
    };
    crate::rehearse::stage(
        &mut commands,
        rehearsing.as_deref(),
        meshes.add(tree_mesh(0, 0, &bare, Part::Standing)),
        canopies.material.clone(),
    );
    commands.insert_resource(canopies);
}

/// The forest shares one material, so nothing may be written into it for one
/// tree. A tree that needs its own light or its own fall is handed a copy; it
/// goes back to the shared one once it does not, and away with it when it is
/// taken.
#[derive(Component)]
pub struct Apart(pub Handle<CanopyMaterial>);

pub fn apart_material(
    entity: Entity,
    apart: Option<&Apart>,
    commands: &mut Commands,
    canopies: &Canopies,
    materials: &mut Assets<CanopyMaterial>,
) -> Handle<CanopyMaterial> {
    if let Some(apart) = apart {
        return apart.0.clone();
    }
    let Some(shared) = materials.get(&canopies.material).cloned() else {
        return canopies.material.clone();
    };
    let own = materials.add(shared);
    commands
        .entity(entity)
        .insert((Apart(own.clone()), Paint(own.clone())));
    own
}

/// A tree beside a lamp is lit by it, the same way a figure is: it takes a copy
/// of the material so the throw and the strength can be its own. Trees that are
/// already apart for a blow or a fall are left to `scenery::chop`.
#[allow(clippy::type_complexity)]
fn lamplight(
    mut commands: Commands,
    clock: Res<TimeOfDay>,
    canopies: Option<Res<Canopies>>,
    mut materials: ResMut<Assets<CanopyMaterial>>,
    lamps: Query<(&GlobalTransform, &crate::actor::shadow::Lamp)>,
    cells: Res<crate::scenery::cells::Cells>,
    mut lit: Local<bevy::platform::collections::HashSet<Entity>>,
    trees: Query<
        (Entity, &GlobalTransform, Option<&Apart>),
        (
            With<tree::Rooted>,
            Without<crate::scenery::chop::Shaken>,
            Without<crate::scenery::chop::Falling>,
        ),
    >,
    still_apart: Query<
        Entity,
        (
            With<tree::Rooted>,
            With<Apart>,
            Without<crate::scenery::chop::Shaken>,
            Without<crate::scenery::chop::Falling>,
        ),
    >,
) {
    let Some(canopies) = canopies else { return };
    let sun = sun_strength(clock.clock);
    let lamps: Vec<(Vec2, &crate::actor::shadow::Lamp)> = lamps
        .iter()
        .map(|(at, lamp)| (at.translation().truncate(), lamp))
        .collect();

    if lamps.is_empty() {
        for entity in &still_apart {
            commands
                .entity(entity)
                .remove::<Apart>()
                .insert(Paint(canopies.material.clone()));
        }
        return;
    }

    // Only a tree within some lamp's reach can be lit by one; the rest are
    // the shared material, which is all `still_apart` puts back.
    lit.clear();
    for (at, lamp) in &lamps {
        lit.extend(cells.near(*at, lamp.radius));
    }
    for entity in &still_apart {
        if !lit.contains(&entity) {
            commands
                .entity(entity)
                .remove::<Apart>()
                .insert(Paint(canopies.material.clone()));
        }
    }
    for (entity, at, apart) in lit.iter().filter_map(|tree| trees.get(*tree).ok()) {
        let (throw, strength) =
            crate::actor::shadow::lit_by(at.translation().truncate(), sun, &lamps);
        // The sky is what the shared material already carries.
        let lamplit = strength > crate::actor::shadow::shade(sun);

        if !lamplit {
            if apart.is_some() {
                commands
                    .entity(entity)
                    .remove::<Apart>()
                    .insert(Paint(canopies.material.clone()));
            }
            continue;
        }

        let own = apart_material(entity, apart, &mut commands, &canopies, &mut materials);
        let thrown = Vec4::new(throw.x, throw.y, 0.0, 0.0);
        let strength = stepped(strength, SUN_STEPS);
        if let Some(mut own) = materials.get_mut(&own)
            && (own.thrown != thrown || own.grid.w != strength)
        {
            own.thrown = thrown;
            own.grid.w = strength;
        }
    }
}

/// Where the player is, for every canopy to see through.
fn see_through(
    player: Query<
        (&Transform, Option<&rareicon_world::structures::Storey>),
        With<crate::actor::player::Player>,
    >,
    mut globals: ResMut<crate::iso::globals::Globals>,
) {
    let see = player.single().map_or(Vec4::ZERO, |(at, storey)| {
        let world = at.translation.truncate();
        let storey = storey
            .copied()
            .unwrap_or_else(|| rareicon_world::structures::storey_at(world));
        let middle =
            crate::iso::standing_on(world, storey) + crate::iso::view() * Vec3::Y * BODY_MIDDLE;
        middle.extend(1.0)
    });
    crate::iso::globals::Globals::set(&mut globals, crate::iso::globals::Slot::See, see);
    let mouth = player
        .single()
        .ok()
        .and_then(|(at, storey)| mouth_near(at.translation.truncate(), storey.copied()))
        .map_or(Vec4::ZERO, |car| {
            // On the ground rather than standing: a shaft stands at its car's
            // height, wherever the car is.
            let tiles = car / rareicon_world::TILE_SIZE as f32;
            let ground = crate::iso::scene(tiles, crate::iso::ground_at(tiles));
            (ground + crate::iso::view() * Vec3::Y * BODY_MIDDLE).extend(1.0)
        });
    crate::iso::globals::Globals::set(&mut globals, crate::iso::globals::Slot::Mouth, mouth);
}

/// The middle of the lift car whose mouth a player on the ground at `at` is
/// near, on the ground under it.
fn mouth_near(at: Vec2, storey: Option<rareicon_world::structures::Storey>) -> Option<Vec2> {
    if storey.is_some_and(|storey| storey != rareicon_world::structures::Storey::GROUND) {
        return None;
    }
    super::lift::nearest_mouth(at, false).map(|(tower, which)| tower.car_of(which))
}

/// Compared through `get` first: `get_mut` alone marks the material changed
/// and re-uploads it.
fn follow_the_sun(
    clock: Res<TimeOfDay>,
    canopies: Option<Res<Canopies>>,
    mut materials: ResMut<Assets<CanopyMaterial>>,
) {
    let Some(canopies) = canopies else { return };
    let sun = crate::world::daylight::sun_stepped(clock.clock);
    // Off the same functions the figures are thrown along, so a tree and
    // whoever stands under it lean the same way by the same amount.
    let throw = crate::actor::shadow::throw_at(sun);
    let thrown = Vec4::new(throw.x, throw.y, 0.0, 0.0);
    let shade = crate::actor::shadow::shade(sun);
    if materials
        .get(&canopies.material)
        .is_none_or(|material| material.grid.w == shade && material.thrown == thrown)
    {
        return;
    }
    if let Some(mut material) = materials.get_mut(&canopies.material) {
        material.grid.w = shade;
        material.thrown = thrown;
    }
}

pub(crate) fn season_at(through: f32) -> Vec4 {
    let season = year(through);
    season_uniform(
        Season {
            growth: stepped(season.growth, SEASON_STEPS),
            waxing: season.waxing,
            turn: stepped(season.turn, SEASON_STEPS),
        },
        MARKS,
    )
}

fn walk_the_year(
    clock: Res<TimeOfDay>,
    calendar: Res<Calendar>,
    canopies: Option<Res<Canopies>>,
    mut materials: ResMut<Assets<CanopyMaterial>>,
) {
    let Some(canopies) = canopies else { return };
    let season = season_at(calendar.through(clock.clock));
    if materials
        .get(&canopies.material)
        .is_none_or(|material| material.season == season)
    {
        return;
    }
    if let Some(mut material) = materials.get_mut(&canopies.material) {
        material.season = season;
    }
}

/// Floored, so a leaf only shows once the unstepped growth has reached it.
fn stepped(value: f32, steps: f32) -> f32 {
    (value * steps).floor() / steps
}

/// Shade alpha peaks at 104/255, so a 1/256 step of sun moves it by under
/// half an 8-bit level.
const SUN_STEPS: f32 = 256.0;

/// Four to each of the atlas's 8-bit distances out of the wood, so growth
/// crosses every one of them on the frame it would have unstepped; a step
/// lands every few seconds of the year.
const SEASON_STEPS: f32 = 1020.0;

/// Leaf masses, then the ring band.
const BANDS: usize = 2;
const LEAF_BAND: usize = 0;
const RING_BAND: usize = 1;

/// Masses never share a pixel, so they share a band and the alpha says whose a
/// texel is. A band per mass was a canvas each, nearly all of it empty.
/// Twin of the shader's `MASS_STEP`; every value stays over the CPU mask's 128.
const MASS_STEP: u8 = 16;

/// How many drawings the atlases hold at once. More than the most trees ever
/// streamed in together (71, over a 24x24-chunk sweep), so every one on screen
/// has a slot; a whole number of rows of [`ACROSS`].
pub const SLOTS: u32 = 92;

/// The slots wrap: a phone's largest texture is 4096 across.
const ACROSS: u32 = if SLOTS < 4096 / CANVAS_WIDTH {
    SLOTS
} else {
    4096 / CANVAS_WIDTH
};
const DOWN: u32 = SLOTS.div_ceil(ACROSS);

/// Where a slot sits in the grid, column then row.
fn cell(slot: u32) -> (u32, u32) {
    (slot % ACROSS, slot / ACROSS)
}

fn mass_alpha(mass: usize) -> u8 {
    255 - mass as u8 * MASS_STEP
}

/// What a ring texel carries, in its blue channel. Which neighbour lit it has
/// to be known per season, so the band holds thresholds rather than an outline.
const RING_BY_WOOD: u8 = 1;
const RING_IS_LEAF: u8 = 2;
const RING_BY_LEAF: u8 = 4;

/// One texel per pixel that could ever be on the outline: R the nearest
/// neighbour's reach out of the wood, G its own, B the flags above, A the
/// mask. The shader rings whatever the season has grown.
fn ring_band(wood: &[[u8; 4]], crown: &[Option<leaf::Baked>]) -> Vec<[u8; 4]> {
    let reach = |x: i32, y: i32| {
        tree::on_canvas(x, y)
            .then(|| crown[(y * CANVAS_WIDTH as i32 + x) as usize].map(|baked| baked.out))
            .flatten()
    };
    let solid = |x: i32, y: i32| {
        tree::on_canvas(x, y) && wood[(y * CANVAS_WIDTH as i32 + x) as usize][3] == 255
    };
    // Nothing below the ground line: the roots splay out flat there, and an
    // outline round them reads as a ring drawn on the ground.
    let standing = |y: i32| (y as f32) < tree::GROUND;
    let byte = |out: f32| (out * 255.0).round().clamp(0.0, 255.0) as u8;

    let mut band = vec![[0u8; 4]; (CANVAS_WIDTH * CANVAS_HEIGHT) as usize];
    for y in 0..CANVAS_HEIGHT as i32 {
        for x in 0..CANVAS_WIDTH as i32 {
            if !standing(y) || solid(x, y) {
                continue;
            }
            let mut flags = 0u8;
            let mut nearest = f32::MAX;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    if solid(x + dx, y + dy) {
                        flags |= RING_BY_WOOD;
                    }
                    if let Some(out) = reach(x + dx, y + dy) {
                        flags |= RING_BY_LEAF;
                        nearest = nearest.min(out);
                    }
                }
            }
            if flags == 0 {
                continue;
            }
            let own = reach(x, y);
            if own.is_some() {
                flags |= RING_IS_LEAF;
            }
            band[(y * CANVAS_WIDTH as i32 + x) as usize] =
                [byte(nearest.min(1.0)), byte(own.unwrap_or(1.0)), flags, 255];
        }
    }
    band
}

/// No pixels on the CPU: [`send_blits`] writes each slot into the GPU's copy.
fn blank(width: u32, height: u32, format: TextureFormat) -> Image {
    let mut image = Image::new_uninit(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    // Filtering would blend ramp indices into steps that do not exist.
    image.sampler = ImageSampler::nearest();
    image
}

/// Everything a drawing puts into the atlases, worked out off the main thread's
/// back: no assets, no world.
pub struct Painted {
    /// `Rgba8Unorm` data, not colour: masses share it, the alpha says whose.
    leaf: Vec<[u8; 4]>,
    ring: Vec<[u8; 4]>,
    wood: Vec<[u8; 4]>,
    cuts: Vec<[u8; 4]>,
    crown: Crown,
    cell: tree::Cell,
}

pub fn paint(drawing: u32) -> Painted {
    let wood = tree::draw(drawing);
    let crown = leaf::baked(drawing);
    let mut leaf = vec![[0u8; 4]; (CANVAS_WIDTH * CANVAS_HEIGHT) as usize];
    let mut masses = vec![Mass::default(); MASSES_MOST];
    let (mut top, mut bottom) = (f32::MAX, f32::MIN);
    for (spot, baked) in crown.iter().enumerate() {
        let Some(baked) = *baked else { continue };
        let mass = baked.mass.min(MASSES_MOST - 1);
        let y = spot / CANVAS_WIDTH as usize;
        let mut texel = leaf::encoded(baked);
        texel[3] = mass_alpha(mass);
        leaf[spot] = texel;
        masses[mass].pixels += 1.0;
        masses[mass].middle += y as f32;
        top = top.min(y as f32);
        bottom = bottom.max(y as f32);
    }
    for mass in &mut masses {
        if mass.pixels > 0.0 {
            mass.middle /= mass.pixels;
        }
    }
    let in_leaf = leaf::over(&wood, &crown, drawing, Season::HIGH_SUMMER);
    Painted {
        ring: ring_band(&wood, &crown),
        cuts: tree::cut_frames(drawing, &wood),
        cell: tree::measured(&in_leaf),
        leaf,
        wood,
        crown: Crown {
            masses,
            top,
            bottom,
        },
    }
}

fn place(
    canopies: &mut Canopies,
    drawing: u32,
    slot: u32,
    painted: &Painted,
    meshes: &mut Assets<Mesh>,
) {
    let (column, row) = cell(slot);
    let left = column * CANVAS_WIDTH;
    let first = row * BANDS as u32;
    let blits = [
        (
            canopies.atlas.id(),
            left,
            (first + LEAF_BAND as u32) * CANVAS_HEIGHT,
            CANVAS_WIDTH,
            &painted.leaf,
        ),
        (
            canopies.atlas.id(),
            left,
            (first + RING_BAND as u32) * CANVAS_HEIGHT,
            CANVAS_WIDTH,
            &painted.ring,
        ),
        (
            canopies.wood.id(),
            left,
            row * CANVAS_HEIGHT,
            CANVAS_WIDTH,
            &painted.wood,
        ),
        (
            canopies.cuts.id(),
            slot * tree::CUT_WIDE,
            0,
            tree::CUT_WIDE,
            &painted.cuts,
        ),
    ];
    for (image, left, top, wide, pixels) in blits {
        canopies.blits.push(Blit {
            image,
            left,
            top,
            wide,
            pixels: pixels.clone(),
        });
    }
    let held = Held {
        slot,
        plain: meshes.add(tree_mesh(drawing, slot, &painted.crown, Part::Standing)),
        ringed: meshes.add(tree_mesh(drawing, slot, &painted.crown, Part::Ringed)),
        stump: meshes.add(tree_mesh(drawing, slot, &painted.crown, Part::Stump)),
        cell: painted.cell,
    };
    canopies.held.insert(drawing, held);
}

#[derive(Resource, Default)]
struct PendingBlits(Vec<Blit>);

fn take_blits(mut main: ResMut<MainWorld>, mut pending: ResMut<PendingBlits>) {
    if let Some(mut canopies) = main.get_resource_mut::<Canopies>()
        && !canopies.blits.is_empty()
    {
        pending.0.append(&mut canopies.blits);
    }
}

/// Held over while an atlas has no GPU copy yet, in order, so a reused slot
/// still ends up with the drawing that took it last.
fn send_blits(
    mut pending: ResMut<PendingBlits>,
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
) {
    pending.0.retain(|blit| {
        let Some(target) = images.get(blit.image) else {
            return true;
        };
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &target.texture,
                mip_level: 0,
                origin: Origin3d {
                    x: blit.left,
                    y: blit.top,
                    z: 0,
                },
                aspect: TextureAspect::All,
            },
            blit.pixels.as_flattened(),
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(blit.wide * 4),
                rows_per_image: None,
            },
            Extent3d {
                width: blit.wide,
                height: blit.pixels.len() as u32 / blit.wide,
                depth_or_array_layers: 1,
            },
        );
        false
    });
}

struct Crown {
    masses: Vec<Mass>,
    /// Leaf extent down the canvas. Sway is weighted against the crown's
    /// height, not the canvas's, or every mass ends up nearly planted.
    top: f32,
    bottom: f32,
}

/// Sway is cut per leaf mass rather than per height band; banding by height
/// made every cluster at one height swing as one slab.
#[derive(Clone, Copy, Default)]
struct Mass {
    pixels: f32,
    /// Canvas y, rows running down.
    middle: f32,
}

fn weight_of(mass: &Mass, crown: &Crown) -> f32 {
    let tall = (crown.bottom - crown.top).max(1.0);
    let up = ((crown.bottom - mass.middle) / tall).clamp(0.0, 1.0);
    // Squared, not cubed like the grass: a cube spends nearly all the sway on
    // the topmost cluster and leaves the middle of the crown still.
    (up * up).max(LEAST_SWAY)
}

/// Floor on sway so the lowest cluster does not look nailed on.
const LEAST_SWAY: f32 = 0.12;

/// Each mass gets its own phase so the crown does not slide as one cut-out.
fn phase_of(drawing: u32, mass: usize) -> f32 {
    let apart = std::f32::consts::TAU / MASSES_MOST as f32;
    // Spread evenly round the circle rather than purely random: random phases
    // put two masses on the same beat often enough to see.
    let roll =
        hash(IVec2::new(shape_of(drawing) as i32, mass as i32 * 77 + 13)) as f32 / u32::MAX as f32;
    let tree = hash(IVec2::new(shape_of(drawing) as i32, 911)) as f32 / u32::MAX as f32;
    (mass as f32 + tree) * apart + roll * apart * WANDER
}

/// Fraction of each mass's share of the circle its phase may wander.
const WANDER: f32 = 0.35;

/// How a quad reaches the ground. A trunk is a post: its shadow is the shear a
/// figure's is, and a texel's throw is its own height. A leaf mass is a lump
/// with depth the canvas cannot show, and shearing it spreads a round thing
/// into a diagonal streak -- so it is laid down whole, squashed onto the ground
/// around where its middle lands.
#[derive(Clone, Copy)]
enum Shade {
    None,
    Standing,
    /// Canvas y of the mass's middle, rows running down.
    Laid(f32),
}

/// What a leaf quad reads, below the wood's codes so every `> 0.5` test on
/// them still passes it by. Twin of the shader's `own_mass`.
fn leaf_of(mass: usize) -> f32 {
    -(mass as f32 + 1.0)
}

/// Which of a drawing's meshes to cut.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Standing,
    /// Outlined, for the tree in focus.
    Ringed,
    /// The roots and [`STUMP`] of trunk, with no shade: the sun has nothing
    /// tall to throw.
    Stump,
}

fn tree_mesh(drawing: u32, slot: u32, crown: &Crown, part: Part) -> Mesh {
    let tree = part != Part::Stump;
    let (w, h) = (CANVAS_WIDTH as f32, CANVAS_HEIGHT as f32);
    // Origin at the tree's foot so it places and sorts by where it stands; the
    // ground line sits above the canvas bottom to leave room for roots.
    let foot = tree::base();
    let band = Vec2::new(1.0 / ACROSS as f32, 1.0 / (DOWN as usize * BANDS) as f32);
    let wood_cell = Vec2::new(1.0 / ACROSS as f32, 1.0 / DOWN as f32);
    let (column, row) = cell(slot);
    let first = row as usize * BANDS;

    let mut positions = Vec::with_capacity((MASSES_MOST + 1) * 8);
    let mut uvs = Vec::with_capacity((MASSES_MOST + 1) * 8);
    let mut sway = Vec::with_capacity((MASSES_MOST + 1) * 8);
    let mut indices = Vec::with_capacity((MASSES_MOST + 1) * 12);

    // Vertex colour: sway weight, what to read (below 0 a leaf mass, 1 wood, 2 ring),
    // shadow height (0 = not a shadow), phase. See the fragment shader.
    // A trunk's throw grows with height and is interpolated across the quad,
    // so a shadow's quad has to begin at the ground line rather than at the
    // bottom of the canvas: hung below it with the roots, the interpolation
    // never reaches zero at the foot and the whole shade slides off the tree by
    // the depth of the root room.
    let (whole, roots, standing) = ((foot.y - h, foot.y), (foot.y - h, 0.0), (0.0, foot.y));
    let (stump, trunk) = ((0.0, STUMP), (STUMP, foot.y));
    let mut quad = |corner: Vec2,
                    cell: Vec2,
                    weight: f32,
                    wood: f32,
                    shade: Shade,
                    phase: f32,
                    z: f32,
                    (low, high): (f32, f32)| {
        let first = positions.len() as u32;
        for (dx, dy) in [(0.0, 1.0), (1.0, 1.0), (0.0, 0.0), (1.0, 0.0)] {
            let at = Vec2::new(-foot.x + dx * w, low + dy * (high - low));
            // Thrown in the vertex stage rather than here, so a falling
            // tree lays its shade down as it goes. Offset by one so a
            // corner on the ground is not mistaken for "not a shadow".
            let high = match shade {
                Shade::None => 0.0,
                Shade::Standing => at.y.max(0.0) + 1.0,
                Shade::Laid(middle) => (foot.y - middle).max(0.0) + 1.0,
            };
            positions.push([at.x, at.y, z]);
            uvs.push([
                corner.x + dx * cell.x,
                corner.y + (foot.y - at.y) / h * cell.y,
            ]);
            sway.push([weight, wood, high, phase]);
        }
        indices.extend_from_slice(&[first, first + 2, first + 3, first, first + 3, first + 1]);
    };

    // Shadows first so they sit under the tree. The trunk's shadow ties the
    // crown's shadow to the foot; without it the shade floats loose.
    let wood_at = Vec2::new(column as f32 * wood_cell.x, row as f32 * wood_cell.y);
    if tree {
        quad(
            wood_at,
            wood_cell,
            0.0,
            1.0,
            Shade::Standing,
            0.0,
            SHADE_Z,
            standing,
        );
    }
    // The crown's shadow sways with the leaf; a still one reads as a stain.
    for (mass, held) in crown.masses.iter().enumerate() {
        if held.pixels <= 0.0 || !tree {
            continue;
        }
        let at = Vec2::new(column as f32 * band.x, (first + LEAF_BAND) as f32 * band.y);
        quad(
            at,
            band,
            weight_of(held, crown),
            leaf_of(mass),
            Shade::Laid(held.middle),
            phase_of(drawing, mass),
            SHADE_Z,
            standing,
        );
    }
    // The pool at the foot is ink on the ground, not part of the tree, so it
    // is its own quad and stays flat while the tree goes over.
    if tree {
        quad(
            wood_at,
            wood_cell,
            0.0,
            3.0,
            Shade::None,
            0.0,
            POOL_Z,
            whole,
        );
    }
    // Cut at the ground line, which the flat view cannot tell: looking at the
    // diamond the trunk stands up and its roots lie on the ground.
    quad(wood_at, wood_cell, 0.0, 1.0, Shade::None, 0.0, 0.0, roots);
    quad(wood_at, wood_cell, 0.0, 1.0, Shade::None, 0.0, 0.0, stump);
    if tree {
        quad(wood_at, wood_cell, 0.0, 1.0, Shade::None, 0.0, 0.0, trunk);
    }
    for (mass, held) in crown.masses.iter().enumerate() {
        if held.pixels <= 0.0 || !tree {
            continue;
        }
        let at = Vec2::new(column as f32 * band.x, (first + LEAF_BAND) as f32 * band.y);
        quad(
            at,
            band,
            weight_of(held, crown),
            leaf_of(mass),
            Shade::None,
            phase_of(drawing, mass),
            // Masses never overlap in pixels, but distinct depths keep them
            // deterministic and in front of the wood.
            (mass + 1) as f32 * BAND_APART,
            whole,
        );
    }

    // Last and unswayed: the ring is traced round wood and leaf where they
    // stand, so a swaying crown would leave it behind.
    if part == Part::Ringed {
        let at = Vec2::new(column as f32 * band.x, (first + RING_BAND) as f32 * band.y);
        quad(at, band, 0.0, 2.0, Shade::None, 0.0, RING_Z, roots);
        quad(at, band, 0.0, 2.0, Shade::None, 0.0, RING_Z, stump);
        quad(at, band, 0.0, 2.0, Shade::None, 0.0, RING_Z, trunk);
    }

    sorted_with_the_trees(
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, sway)
        .with_inserted_indices(Indices::U32(indices)),
    )
}

/// Where over its foot a plant's mesh is sorted from, in the mesh's own
/// pixels: the middle of a tree's canvas.
pub(crate) fn sorted_from() -> Vec3 {
    let foot = tree::base();
    Vec3::new(
        CANVAS_WIDTH as f32 / 2.0 - foot.x,
        foot.y - CANVAS_HEIGHT as f32 / 2.0,
        0.0,
    )
}

/// `mesh` with its box centred on [`sorted_from`]. A blended mesh is drawn
/// in the order of its box's middle, and a tree's and a flower's were each
/// their own art's: a flower behind a trunk was drawn over the crown.
pub(crate) fn sorted_with_the_trees(mut mesh: Mesh) -> Mesh {
    use bevy::camera::primitives::MeshAabb;
    if let Some(drawn) = mesh.get_aabb() {
        let middle = sorted_from();
        let reach = (Vec3::from(drawn.min()) - middle)
            .abs()
            .max((Vec3::from(drawn.max()) - middle).abs());
        mesh.final_aabb = Some(bevy::shape::Aabb3d::new(middle, reach));
    }
    mesh
}

const SHADE_Z: f32 = -0.002;

/// Pixels of trunk above the ground line a felled tree leaves standing, cut
/// apart in the mesh for the isometric view, which goes over from its top.
pub(crate) const STUMP: f32 = 4.0;

/// Over the thrown shade, under the wood it pools at the foot of.
const POOL_Z: f32 = -0.0015;

/// Under the crown: a ring texel never lands on a leaf the season has grown,
/// but the wood's own sits against bark that must stay in front of it.
const RING_Z: f32 = -0.001;

const BAND_APART: f32 = 0.001;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenery::leaf::{AUTUMN, SUMMER as SUMMER_RAMP, TONES};
    use crate::scenery::tree::DRAWINGS;

    const SHADER_SOURCE: &str = include_str!("canopy.wesl");

    fn ramp(named: &str) -> Vec<[u8; 3]> {
        let from = SHADER_SOURCE
            .find(&format!("const {named} = array"))
            .unwrap_or_else(|| panic!("the shader has no ramp called {named}"));
        let body = &SHADER_SOURCE[from..];
        let body = &body[..body.find(");").expect("the ramp never ends")];
        body.match_indices("vec3<f32>(")
            .map(|(at, _)| {
                let rest = &body[at + "vec3<f32>(".len()..];
                let rest = &rest[..rest.find(')').expect("a colour never ends")];
                let mut parts = rest.split(',').map(|part| {
                    part.trim()
                        .trim_end_matches('.')
                        .parse::<f32>()
                        .expect("a colour is numbers")
                        .round() as u8
                });
                [
                    parts.next().unwrap(),
                    parts.next().unwrap(),
                    parts.next().unwrap(),
                ]
            })
            .collect()
    }

    fn constant(named: &str) -> f32 {
        let from = SHADER_SOURCE
            .find(&format!("const {named}: f32 = "))
            .unwrap_or_else(|| panic!("the shader has no constant called {named}"));
        let rest = &SHADER_SOURCE[from + format!("const {named}: f32 = ").len()..];
        rest[..rest.find(';').expect("a constant never ends")]
            .trim()
            .parse()
            .expect("a constant is a number")
    }

    /// The palettes are duplicated in WGSL; this is what keeps them in sync.
    #[test]
    fn the_shader_paints_from_the_same_ramps() {
        assert_eq!(
            ramp("SUMMER"),
            SUMMER_RAMP.to_vec(),
            "the shader's summer has drifted from the canopy's",
        );
        assert_eq!(
            ramp("AUTUMN"),
            AUTUMN.to_vec(),
            "the shader's autumn has drifted from the canopy's",
        );
        assert_eq!(
            constant("TONES") as usize,
            TONES,
            "the ramps changed length"
        );
        assert!(
            (constant("TURN_RAGGED") - leaf::TURN_RAGGED).abs() < f32::EPSILON,
            "the shader turns at a different raggedness",
        );
    }

    #[test]
    fn the_year_comes_round() {
        assert_eq!(
            year(0.88),
            Season::WINTER,
            "the deep of the winter is not bare"
        );
        assert_eq!(year(0.0).growth, BUD_SET, "the year does not start in bud");
        assert!(
            year(0.96).growth > 0.0 && year(0.96).growth < BUD_SET,
            "the buds do not set through the last of the winter",
        );
        assert_eq!(year(0.3), Season::HIGH_SUMMER, "high summer is not full");
        assert!(year(0.6).turn > 0.0, "the crown never turns");
        assert_eq!(year(0.6).growth, 1.0, "the crown falls while it is turning");
        assert_eq!(year(0.9), Season::WINTER, "the crown is not bare in winter");
        assert_eq!(year(1.2), year(0.2), "the year does not come round");
    }

    fn holding(free: Vec<u32>, held: &[(u32, u32)]) -> Canopies {
        let mut canopies = Canopies {
            material: Handle::default(),
            cuts: Handle::default(),
            cut_layout: Handle::default(),
            atlas: Handle::default(),
            wood: Handle::default(),
            held: HashMap::default(),
            painting: Pending::default(),
            waiting: HashMap::default(),
            free,
            blits: Vec::new(),
        };
        for &(drawing, slot) in held {
            canopies.held.insert(
                drawing,
                Held {
                    slot,
                    plain: Handle::default(),
                    ringed: Handle::default(),
                    stump: Handle::default(),
                    cell: tree::Cell {
                        top: 0.0,
                        wide: 0.0,
                    },
                },
            );
        }
        canopies
    }

    #[test]
    fn a_free_slot_is_taken_before_any_drawing_is_let_go() {
        let mut canopies = holding(vec![5], &[(11, 1)]);
        assert_eq!(canopies.slot_for(&HashSet::default()), Some(5));
        assert!(
            canopies.get(11).is_some(),
            "a drawing went with a slot free"
        );
    }

    #[test]
    fn only_a_drawing_no_tree_shows_gives_up_its_slot() {
        let mut canopies = holding(Vec::new(), &[(10, 0), (11, 1)]);
        let shown = HashSet::from_iter([10]);
        assert_eq!(canopies.slot_for(&shown), Some(1));
        assert!(canopies.get(11).is_none(), "the idle drawing kept its slot");
        assert!(canopies.get(10).is_some(), "a shown drawing lost its slot");
        assert_eq!(
            canopies.slot_for(&shown),
            None,
            "a shown drawing was let go"
        );
    }

    /// Mirror of the shader's `mass_of`.
    fn mass_of(alpha: u8) -> usize {
        ((1.0 - alpha as f32 / 255.0) * 255.0 / MASS_STEP as f32).round() as usize
    }

    #[test]
    fn the_atlases_fit_a_phone() {
        let sizes = [
            (
                "leaf",
                CANVAS_WIDTH * ACROSS,
                CANVAS_HEIGHT * BANDS as u32 * DOWN,
            ),
            ("wood", CANVAS_WIDTH * ACROSS, CANVAS_HEIGHT * DOWN),
            (
                "cut",
                tree::CUT_WIDE * SLOTS,
                tree::CUT_HIGH * tree::CHOP_STEPS * 2,
            ),
        ];
        for (name, wide, high) in sizes {
            assert!(
                wide <= 4096 && high <= 4096,
                "the {name} atlas is {wide}x{high} across {SLOTS} slots"
            );
        }
    }

    #[test]
    fn every_mass_reads_back_its_own_texels() {
        for mass in 0..MASSES_MOST {
            let alpha = mass_alpha(mass);
            assert!(alpha >= 128, "mass {mass} reads as empty to the CPU mask");
            assert_eq!(mass_of(alpha), mass, "mass {mass} reads as another");
            assert_eq!(
                (-leaf_of(mass)).round() as usize - 1,
                mass,
                "mass {mass}'s quad reads another's texels"
            );
        }
    }

    #[test]
    fn the_shader_steps_masses_as_the_atlas_does() {
        let from = SHADER_SOURCE
            .find("const MASS_STEP: f32 = ")
            .expect("the shader has no mass step");
        let rest = &SHADER_SOURCE[from + "const MASS_STEP: f32 = ".len()..];
        let step: f32 = rest[..rest.find(';').expect("the step never ends")]
            .parse()
            .expect("a step is a number");
        assert_eq!(step, MASS_STEP as f32);
    }

    /// Mirror of the shader's ring branch.
    fn on_the_ring(texel: [u8; 4], growth: f32) -> bool {
        if texel[3] < 128 {
            return false;
        }
        let grown = |byte: u8| growth > 0.0 && byte as f32 / 255.0 <= growth;
        let flags = texel[2];
        if flags & RING_IS_LEAF != 0 && grown(texel[1]) {
            return false;
        }
        flags & RING_BY_WOOD != 0 || (flags & RING_BY_LEAF != 0 && grown(texel[0]))
    }

    fn ring_at(band: &[[u8; 4]], growth: f32) -> Vec<bool> {
        band.iter()
            .map(|texel| on_the_ring(*texel, growth))
            .collect()
    }

    #[test]
    fn the_shader_rings_in_the_same_colour() {
        let from = SHADER_SOURCE
            .find("const RING_TONE = vec3<f32>(")
            .expect("the shader has no ring colour");
        let rest = &SHADER_SOURCE[from + "const RING_TONE = vec3<f32>(".len()..];
        let tone: Vec<u8> = rest[..rest.find(')').expect("the colour never ends")]
            .split(',')
            .map(|part| {
                part.trim()
                    .trim_end_matches('.')
                    .parse::<f32>()
                    .expect("a colour is numbers")
                    .round() as u8
            })
            .collect();
        assert_eq!(
            tone,
            crate::scenery::stone::RING[..3].to_vec(),
            "the shader rings trees in a colour nothing else uses",
        );
    }

    /// Regression: the ring was baked at high summer, so a spring tree wore its
    /// grown-up silhouette.
    #[test]
    fn the_ring_follows_the_crown_the_season_has_grown() {
        for drawing in 0..DRAWINGS {
            let band = ring_band(&tree::draw(drawing), &leaf::baked(drawing));
            let spring = ring_at(&band, 0.3);
            let summer = ring_at(&band, 1.0);
            assert!(
                spring
                    .iter()
                    .zip(&summer)
                    .any(|(early, late)| *late && !*early),
                "drawing {drawing} rings summer's fringe in spring",
            );
            assert!(
                spring
                    .iter()
                    .zip(&summer)
                    .any(|(early, late)| *early && !*late),
                "drawing {drawing} never draws the ring in against the smaller crown",
            );
        }
    }

    #[test]
    fn nothing_the_season_has_grown_is_ringed_over() {
        for drawing in 0..DRAWINGS {
            let crown = leaf::baked(drawing);
            let band = ring_band(&tree::draw(drawing), &crown);
            for growth in [0.0, 0.3, 0.6, 1.0] {
                for (spot, texel) in band.iter().enumerate() {
                    let leaf = crown[spot].is_some_and(|baked| growth > 0.0 && baked.out <= growth);
                    assert!(
                        !(leaf && on_the_ring(*texel, growth)),
                        "drawing {drawing} rings over its own leaf at {growth} growth",
                    );
                }
            }
        }
    }

    /// An overflowing mass is clamped into the last row, silently welding two
    /// clusters into one swing.
    #[test]
    fn no_crown_has_more_masses_than_the_atlas_holds() {
        for drawing in 0..DRAWINGS {
            let most = leaf::baked(drawing)
                .into_iter()
                .flatten()
                .map(|baked| baked.mass)
                .max()
                .unwrap_or(0);
            assert!(
                most < MASSES_MOST,
                "drawing {drawing} carries mass {most}, past the {MASSES_MOST} the atlas holds",
            );
        }
    }

    #[test]
    fn the_masses_do_not_swing_in_step() {
        for drawing in 0..DRAWINGS {
            let beats: Vec<f32> = (0..MASSES_MOST)
                .map(|mass| phase_of(drawing, mass))
                .collect();
            for (one, first) in beats.iter().enumerate() {
                for (two, second) in beats.iter().enumerate().skip(one + 1) {
                    assert!(
                        (first - second).abs() > 0.15,
                        "drawing {drawing} swings masses {one} and {two} together",
                    );
                }
            }
        }
    }
}
