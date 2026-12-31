//! Every sprite the game draws, drawn again standing up: a card facing the
//! camera at the foot of whatever it belongs to. The game keeps painting,
//! animating and stacking its sprites as it always has; this only reads them.

use crate::iso::Sprite;
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::ecs::entity::{EntityHashMap, EntityHashSet};
use bevy::math::Affine2;
use bevy::mesh::{Indices, MeshTag, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use bevy::sprite::Anchor;

use super::{Headings, K, on_the_grid, on_the_grid_heading, standing, standing_of, view};
use crate::actor::blood::{Anchored, Bloodied};
use crate::actor::memao::{self, MemaoLayer, STACK};
use crate::actor::shadow::Pool;
use crate::scenery::built::Ghosted;
use crate::scenery::footprints::Footprint;
use crate::world::chunk::TILE_SIZE;

/// Toward the camera per layer of a figure.
pub(super) const LAYER: f32 = 0.002;

pub struct CardsPlugin;

impl Plugin for CardsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<GhostMaterial>::default())
            .add_plugins(MaterialPlugin::<IndexedMaterial>::default())
            .add_plugins(MaterialPlugin::<FaceMaterial>::default())
            .init_asset_loader::<IndexSheetLoader>()
            .init_resource::<Dealt>()
            .init_resource::<Faces>()
            .init_resource::<IndexedFaces>()
            .init_resource::<Ghosts>()
            .add_systems(
                Startup,
                (
                    (cut_the_card, (super::outline::rehearse, rehearse)).chain(),
                    compile_ghost,
                    compile_indexed,
                    compile_face,
                ),
            )
            .add_systems(
                PostUpdate,
                (
                    ride_shafts,
                    discard,
                    deal,
                    bloody,
                    haunt,
                    super::outline::outline,
                )
                    .chain()
                    .in_set(super::Placing),
            );
        #[cfg(feature = "dev")]
        app.add_systems(PostUpdate, resized.before(super::Placing));
    }
}

/// A sheet saved at a new size is a new texture, which a material already
/// bound to the old one does not follow, and its cards' cells are cut from
/// the old size. Dealt again the frame after the save, once the render world
/// has the new texture to bind.
#[cfg(feature = "dev")]
fn resized(
    mut events: MessageReader<AssetEvent<Image>>,
    mut last: Local<HashSet<AssetId<Image>>>,
    assets: Res<AssetServer>,
    mut faces: ResMut<Faces>,
    mut indexed_faces: ResMut<IndexedFaces>,
    mut cards: Query<&mut Card>,
) {
    let saved: HashSet<AssetId<Image>> = crate::dev::reload::saved(&mut events)
        .into_iter()
        .filter(|id| assets.get_path(*id).is_some())
        .collect();
    let saved = std::mem::replace(&mut *last, saved);
    if saved.is_empty() {
        return;
    }
    faces.0.retain(|(image, _), _| !saved.contains(image));
    indexed_faces
        .0
        .retain(|(sheet, ..), _| !saved.contains(sheet));
    for mut card in &mut cards {
        if card.drawn.is_some_and(|face| saved.contains(&face.image)) {
            card.drawn = None;
        }
    }
}

/// A sprite drawn lying on the ground where it stands rather than standing up:
/// a floor, which whatever stands on it is in front of. Its art is already
/// drawn foreshortened, as a pool's is, so it is laid and stretched back out
/// the same way, and stays as solid as it was drawn.
#[derive(Component, Debug, Default)]
pub struct Lies;

/// A pool laid over the grass's blades rather than under them: a cart's
/// shadow is wide enough that, under them, a lawn covered all of it.
#[derive(Component, Debug, Default)]
pub struct OverTheBlades;

/// A sprite carried up and down by the clock rather than by its transform:
/// a lift's car, and a body standing in its shaft. Its card is placed again
/// every frame; dealt only when its transform changed, a car stood where it
/// was until the camera crossed a cell, and then jumped to where it had got.
#[derive(Component, Debug, Default)]
pub struct Rides;

/// A standing sprite whose own turn about the screen is drawn, about its
/// feet, as a cart leans up a slope; every other card ignores its sprite's
/// turn.
#[derive(Component, Debug, Default)]
pub struct Turns;

/// A sprite whose art reaches below its feet, as a big body's near wing or
/// tail does: its card is drawn nearer the camera, by just as far as keeps its
/// lowest row out of the ground. Without it a card standing at the feet buries
/// whatever is drawn under them, and the terrain cuts it off flat. The camera
/// is orthographic, so nearer moves it in depth alone, not on screen.
#[derive(Component, Debug, Default)]
pub struct Overhangs;

/// A sprite carried this many art pixels up off its feet, as a flying body
/// is: its card is drawn as near the camera as something that high above the
/// feet would be, so it passes over what stands in front of its feet rather
/// than behind it, as a card at its feet would.
#[derive(Component, Debug, Default)]
pub struct Aloft(pub f32);

/// A sprite broad enough to cross a curtain wall on the screen, as a dragon's
/// wings do: its card is drawn wholly in front of a run it is over or before,
/// and wholly behind one it is beyond (see [`super::curtain`]).
#[derive(Component, Debug, Default)]
pub struct Broad;

/// A sprite drawn this much nearer the camera than where it stands, in
/// scene units: a ship's rail on the camera's side, in front of whoever is
/// aboard, who are themselves drawn just in front of the hull.
#[derive(Component, Debug, Default)]
pub struct Nearer(pub f32);

/// Whether an [`Indexed`] sprite over the player is seen through, as every one
/// is without this. A cart hides little of anyone, and is drawn nearer than it
/// stands to keep its wheels out of the ground: it read as over a player
/// behind it, and the one in their hands flickered away with every step.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct SeenThrough(pub bool);

/// A body sat on something, put on the body rather than its sprites: each of
/// its cards is drawn `up` art pixels higher than its feet stand and `nearer`
/// scene units nearer the camera. A figure is a card stood at its feet, so on
/// a seat it was drawn sunk into the seat and behind its near edge.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct Perched {
    pub up: f32,
    pub nearer: f32,
}

/// The [`Perched`] of whatever body `at` hangs off, if it is perched.
/// How high a parent of `at` is carried, if one is: every part of a ship
/// stands as near the camera as its hull does for its height.
fn aloft_of(mut at: Entity, parents: &Query<&ChildOf>, alofts: &Query<&Aloft>) -> Option<f32> {
    loop {
        at = parents.get(at).ok()?.parent();
        if let Ok(aloft) = alofts.get(at) {
            return Some(aloft.0);
        }
    }
}

fn perched_of(mut at: Entity, parents: &Query<&ChildOf>, perches: &Query<&Perched>) -> Perched {
    loop {
        if let Ok(perched) = perches.get(at) {
            return *perched;
        }
        match parents.get(at) {
            Ok(parent) => at = parent.parent(),
            Err(_) => return Perched::default(),
        }
    }
}

/// How far in front of its hull a body on a ship's deck is drawn, and how much
/// of how far apart two bodies aboard stand along the view is kept between
/// them: aboard, everyone is drawn as part of the ship, behind its near rail
/// and in front of the rest, rather than where each stands in the world, where
/// the whole hull card was in front of some and behind the others.
const ABOARD_NEAR: f32 = 0.3;
const ABOARD_ORDER: f32 = 0.01;

/// Sprite to card.
#[derive(Resource, Default)]
pub(super) struct Dealt(pub(super) HashMap<Entity, Entity>);

/// The silhouette a hidden figure's card is drawn with: its art's shape in
/// one tint, over whatever stands between it and the camera. Its cell is the
/// card's row of [`super::table`], so one material is a sheet.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct GhostMaterial {
    #[texture(3)]
    #[sampler(4)]
    sheet: Handle<Image>,
    #[texture(6, sample_type = "u_int")]
    table: Handle<Image>,
}

impl Material for GhostMaterial {
    fn fragment_shader() -> ShaderRef {
        GHOST.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    /// Past every depth, so a wall in front of the figure is drawn under it,
    /// and writing none, so it hides nothing drawn after.
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_compare = Some(CompareFunction::Always);
            depth.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

const GHOST: Handle<Shader> = uuid_handle!("8d4e2a71-6c3b-4f19-a0d5-7b92e14c6f38");

/// The card of every sprite that is not [`Indexed`]: unlit and cut out as
/// [`StandardMaterial`] drew it. Its cell, tint and cuts are its row of
/// [`super::table`], read by the card's [`MeshTag`], so one material is a
/// sheet and every card showing any of it shares it.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct FaceMaterial {
    #[texture(3)]
    #[sampler(4)]
    pub(super) sheet: Handle<Image>,
    /// One in x when blended.
    #[uniform(5)]
    blended: Vec4,
    #[texture(6, sample_type = "u_int")]
    table: Handle<Image>,
}

impl Material for FaceMaterial {
    fn fragment_shader() -> ShaderRef {
        FACE.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        match self.blended.x > 0.5 {
            true => AlphaMode::Blend,
            false => AlphaMode::Mask(0.5),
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

const FACE: Handle<Shader> = uuid_handle!("9c41d7e2-5a83-4b6f-8e09-2d7a6f13c5b8");

fn compile_face(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &FACE,
        crate::iso::wesl(
            format!(
                "const TABLE_WIDE: u32 = {}u;\n{}",
                super::table::WIDE,
                include_str!("face.wesl")
            ),
            "rareicon/iso/face.wesl",
        ),
    );
}

/// A sprite whose sheet holds palette indices, a byte a pixel, rather than
/// colours: its card looks each one up in `0`. A sheet the airship's size in
/// RGBA was four times the texture memory for the same forty colours.
#[derive(Component, Clone)]
pub struct Indexed(pub Handle<Image>);

/// The card of an [`Indexed`] sprite: what [`StandardMaterial`] does for the
/// rest, unlit and cut out, from an index and a palette. Its cell and tint are
/// its row of [`super::table`], as a [`FaceMaterial`]'s are.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct IndexedMaterial {
    /// One in x when blended, and in y when nothing of it is seen through.
    #[uniform(0)]
    mode: Vec4,
    #[texture(3)]
    sheet: Handle<Image>,
    #[texture(4)]
    palette: Handle<Image>,
    /// [`super::globals`], for what of it is over the player and seen through.
    #[texture(5, sample_type = "float", filterable = false)]
    globals: Handle<Image>,
    #[texture(6, sample_type = "u_int")]
    table: Handle<Image>,
}

impl Material for IndexedMaterial {
    fn fragment_shader() -> ShaderRef {
        INDEXED.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        match self.mode.x > 0.5 {
            true => AlphaMode::Blend,
            false => AlphaMode::Mask(0.5),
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

const INDEXED: Handle<Shader> = uuid_handle!("3f6a9c21-7d48-4e0b-9b15-c2e8a4d71f93");

/// How far round the middle of the player's body, in scene units, what is
/// over them is seen through: a ship's whole hull is far wider than a tree.
const OVER_ROUND: f32 = 2.5;

fn compile_indexed(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &INDEXED,
        crate::iso::wesl(
            format!(
                "{}const OVER_ROUND: f32 = {OVER_ROUND:?};\nconst TABLE_WIDE: u32 = {}u;\n{}",
                super::shader_constants(),
                super::table::WIDE,
                include_str!("indexed.wesl")
            ),
            "rareicon/iso/indexed.wesl",
        ),
    );
}

/// An [`Indexed`] sprite's sheet: a greyscale PNG named `.idx`, kept a byte a
/// pixel. Bevy's PNG loader widens grey to sRGB RGBA, which costs the four
/// bytes the indices were packed to save and turns every index into a colour.
#[derive(Default, TypePath)]
struct IndexSheetLoader;

#[derive(Debug, thiserror::Error)]
enum IndexSheetError {
    #[error("reading asset: {0}")]
    Io(#[from] std::io::Error),
    #[error("decoding the index sheet: {0}")]
    Decode(#[from] image::ImageError),
}

impl bevy::asset::AssetLoader for IndexSheetLoader {
    type Asset = Image;
    type Settings = ();
    type Error = IndexSheetError;

    async fn load(
        &self,
        reader: &mut dyn bevy::asset::io::Reader,
        _settings: &(),
        _context: &mut bevy::asset::LoadContext<'_>,
    ) -> Result<Image, IndexSheetError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let grey =
            image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)?.into_luma8();
        let (width, height) = grey.dimensions();
        let mut sheet = Image::new(
            bevy::render::render_resource::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            bevy::render::render_resource::TextureDimension::D2,
            grey.into_raw(),
            bevy::render::render_resource::TextureFormat::R8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        sheet.sampler = bevy::image::ImageSampler::nearest();
        Ok(sheet)
    }

    fn extensions(&self) -> &[&str] {
        &["idx"]
    }
}

/// [`Faces`] for [`Indexed`] cards: by sheet, palette, blended and solid.
#[derive(Resource, Default)]
struct IndexedFaces(HashMap<(AssetId<Image>, AssetId<Image>, bool, bool), Handle<IndexedMaterial>>);

/// A silhouette's tint: the night's blue, half there.
const GHOST_TINT: Vec4 = Vec4::new(0.32, 0.5, 0.82, 0.55);

fn compile_ghost(mut shaders: ResMut<Assets<Shader>>) {
    let [r, g, b, a] = GHOST_TINT.to_array();
    let _ = shaders.insert(
        &GHOST,
        crate::iso::wesl(
            format!(
                "const TABLE_WIDE: u32 = {}u;\nconst TINT = vec4<f32>({r:?}, {g:?}, {b:?}, {a:?});\n{}",
                super::table::WIDE,
                include_str!("ghost.wesl")
            ),
            "rareicon/iso/ghost.wesl",
        ),
    );
}

/// Card to the silhouette drawn over it, while its figure is hidden; and one
/// material for every card showing the same sheet, as [`Faces`] keeps.
#[derive(Resource, Default)]
struct Ghosts {
    drawn: HashMap<Entity, Entity>,
    sheets: HashMap<AssetId<Image>, Handle<GhostMaterial>>,
}

/// A body's [`Bloodied`] on its card, or on every layer of its rig's.
///
/// Asked of a body whose wounds changed, and of a card the frame it is dealt;
/// a footprint or a mote is dealt one nearly every frame, and every card was
/// asked again for it.
fn bloody(
    dealt: Res<Dealt>,
    changed: Query<Entity, Or<(Changed<Bloodied>, Changed<Anchored>)>>,
    mut cleaned: RemovedComponents<Bloodied>,
    layers: Query<(
        Option<&Bloodied>,
        Option<&Anchored>,
        Has<MemaoLayer>,
        Has<memao::Whole>,
    )>,
    (bodies, parents, children): (Query<&Bloodied>, Query<&ChildOf>, Query<&Children>),
    mut table: ResMut<super::table::Table>,
    fresh: Query<&Card, Added<Card>>,
    cards: Query<&Card>,
) {
    let of = |mut at: Entity| loop {
        match parents.get(at) {
            Ok(parent) => at = parent.parent(),
            Err(_) => return 0,
        }
        if let Ok(bloodied) = bodies.get(at) {
            return bloodied.0;
        }
    };
    let tag_of = |sprite: Entity| match layers.get(sprite) {
        Ok((Some(bloodied), anchored, ..)) => bloodied.tag(anchored),
        Ok((None, _, true, _) | (None, _, _, true)) => of(sprite),
        _ => 0,
    };
    for card in &fresh {
        if let Some(slot) = card.slot {
            table.wounds(slot, tag_of(card.of));
        }
    }
    let touched: Vec<Entity> = changed.iter().chain(cleaned.read()).collect();
    for sprite in touched
        .iter()
        .flat_map(|body| std::iter::once(*body).chain(children.iter_descendants(*body)))
    {
        let Some(card) = dealt.0.get(&sprite) else {
            continue;
        };
        if let Some(slot) = cards.get(*card).ok().and_then(|card| card.slot) {
            table.wounds(slot, tag_of(sprite));
        }
    }
}

/// Over every card of a [`Ghosted`] figure, its silhouette; off every other.
#[allow(clippy::too_many_arguments)]
fn haunt(
    mut commands: Commands,
    dealt: Res<Dealt>,
    blank: Res<Blank>,
    mut ghosts: ResMut<Ghosts>,
    parents: Query<&ChildOf>,
    ghosted: Query<(), With<Ghosted>>,
    cards: Query<(
        &Card,
        &MeshMaterial3d<FaceMaterial>,
        &Transform,
        &Visibility,
    )>,
    mut overlays: Query<(&mut Transform, &mut MeshMaterial3d<GhostMaterial>), Without<Card>>,
    faces: Res<Assets<FaceMaterial>>,
    mut materials: ResMut<Assets<GhostMaterial>>,
) {
    let hidden = |mut at: Entity| loop {
        if ghosted.contains(at) {
            return true;
        }
        match parents.get(at) {
            Ok(parent) => at = parent.parent(),
            Err(_) => return false,
        }
    };
    let mut wanted: HashMap<Entity, (Transform, u32, Handle<GhostMaterial>)> = HashMap::default();
    let anyone = !ghosted.is_empty();
    for (sprite, card) in dealt.0.iter().filter(|_| anyone) {
        if !hidden(*sprite) {
            continue;
        }
        let Ok((dealt_card, face, placed, visible)) = cards.get(*card) else {
            continue;
        };
        let (Some(face), Some(slot)) = (faces.get(&face.0), dealt_card.slot) else {
            continue;
        };
        if *visible == Visibility::Hidden {
            continue;
        }
        let material = ghosts
            .sheets
            .entry(face.sheet.id())
            .or_insert_with(|| {
                materials.add(GhostMaterial {
                    sheet: face.sheet.clone(),
                    table: super::table::TABLE,
                })
            })
            .clone();
        wanted.insert(*card, (*placed, slot, material));
    }
    // Only the sheets some ghost shows now: kept, every sheet a hidden figure
    // was ever drawn from held a material and its sheet.
    let showing: HashSet<AssetId<GhostMaterial>> = wanted
        .values()
        .map(|(.., material)| material.id())
        .collect();
    ghosts
        .sheets
        .retain(|_, material| showing.contains(&material.id()));
    ghosts.drawn.retain(|card, overlay| {
        let keep = wanted.contains_key(card);
        if !keep {
            commands.entity(*overlay).despawn();
        }
        keep
    });
    for (card, (placed, slot, material)) in wanted {
        match ghosts.drawn.get(&card) {
            Some(overlay) => {
                if let Ok((mut at, mut drawn_with)) = overlays.get_mut(*overlay) {
                    if *at != placed {
                        *at = placed;
                    }
                    if drawn_with.0 != material {
                        drawn_with.0 = material;
                    }
                }
            }
            None => {
                let overlay = commands
                    .spawn((
                        Mesh3d(blank.0.clone()),
                        MeshMaterial3d(material),
                        MeshTag::new(slot),
                        placed,
                    ))
                    .id();
                ghosts.drawn.insert(card, overlay);
            }
        }
    }
}

#[derive(Resource)]
pub(super) struct Blank(pub(super) Handle<Mesh>);

/// What a card shows: its image, the cell of it, the tint, and whether it is
/// blended over what is behind it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Face {
    image: AssetId<Image>,
    cell: [u32; 6],
    tint: [u8; 4],
    blend: bool,
    solid: bool,
}

/// One material for every card showing any of a sheet, blended or cut out,
/// so a chunk's worth of new sprites adds none and draws batched. When it
/// fills, only the sheets no card is showing are let go.
#[derive(Resource, Default)]
struct Faces(HashMap<(AssetId<Image>, bool), Handle<FaceMaterial>>);

const FACES_KEPT: usize = 2048;

/// How finely a fade is followed. A see-through card once kept a material of
/// its own and rewrote it on every step of its fade, and a walk's worth of
/// fading footprints was fifty new GPU buffers a frame; Safari's WebGPU gave
/// up making them. In steps this size a fade moves between a handful of
/// shared materials, and no step shows.
const FADE_STEP: u8 = 8;

pub(crate) fn faded(alpha: u8) -> u8 {
    alpha.saturating_add(FADE_STEP / 2) / FADE_STEP * FADE_STEP
}

#[derive(Component)]
pub(crate) struct Card {
    drawn: Option<Face>,
    /// The sprite it was dealt for.
    pub(crate) of: Entity,
    /// Its row of [`super::table`], if it is drawn from one and one was left.
    pub(super) slot: Option<u32>,
}

/// Centred on its origin, a unit a side: placed and sized by its transform.
fn cut_the_card(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [-0.5, -0.5, 0.0],
            [0.5, -0.5, 0.0],
            [0.5, 0.5, 0.0],
            [-0.5, 0.5, 0.0],
        ],
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4]);
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
    );
    mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    commands.insert_resource(Blank(meshes.add(mesh)));
}

/// A wing of the museum with no sprite near it at the lift compiled the
/// cards' pipelines on its first frame in play.
fn rehearse(
    mut commands: Commands,
    blank: Res<Blank>,
    mut materials: ResMut<Assets<FaceMaterial>>,
    mut ghosts: ResMut<Assets<GhostMaterial>>,
    mut indexed: ResMut<Assets<IndexedMaterial>>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
) {
    crate::rehearse::stage(
        &mut commands,
        rehearsing.as_deref(),
        blank.0.clone(),
        ghosts.add(GhostMaterial {
            sheet: Handle::default(),
            table: super::table::TABLE,
        }),
    );
    for blend in [false, true] {
        crate::rehearse::stage(
            &mut commands,
            rehearsing.as_deref(),
            blank.0.clone(),
            indexed.add(IndexedMaterial {
                mode: Vec4::new(f32::from(u8::from(blend)), 0.0, 0.0, 0.0),
                sheet: Handle::default(),
                palette: Handle::default(),
                globals: super::globals::GLOBALS,
                table: super::table::TABLE,
            }),
        );
        crate::rehearse::stage(
            &mut commands,
            rehearsing.as_deref(),
            blank.0.clone(),
            materials.add(FaceMaterial {
                sheet: Handle::default(),
                blended: Vec4::new(f32::from(u8::from(blend)), 0.0, 0.0, 0.0),
                table: super::table::TABLE,
            }),
        );
    }
}

fn discard(
    mut commands: Commands,
    mut dealt: ResMut<Dealt>,
    mut table: ResMut<super::table::Table>,
    sprites: Query<(), With<Sprite>>,
    cards: Query<&Card>,
) {
    dealt.0.retain(|sprite, card| {
        let keep = sprites.contains(*sprite);
        if !keep {
            if let Some(slot) = cards.get(*card).ok().and_then(|card| card.slot) {
                table.give(slot);
            }
            commands.entity(*card).despawn();
        }
        keep
    });
}

/// What a sprite stands with: up through its parents while they stay by it, as
/// a figure's rig does, and not to whatever holds a whole chunk of them.
pub(super) fn foot_of(
    mut at: Entity,
    parents: &Query<&ChildOf>,
    places: &Query<&GlobalTransform>,
) -> Option<GlobalTransform> {
    let here = places.get(at).ok()?.translation().truncate();
    let mut foot = *places.get(at).ok()?;
    while let Ok(parent) = parents.get(at) {
        at = parent.parent();
        let Ok(there) = places.get(at) else { break };
        if there.translation().truncate().distance(here) > NEAR {
            break;
        }
        foot = *there;
    }
    Some(foot)
}

/// Which way the walker a sprite belongs to last went.
pub(super) fn heading_of(
    mut at: Entity,
    parents: &Query<&ChildOf>,
    headings: &Headings,
) -> Option<super::Walk> {
    loop {
        if let Some(heading) = headings.of(at) {
            return Some(heading);
        }
        at = parents.get(at).ok()?.parent();
    }
}

/// Further than a figure's parts stray from its feet.
const NEAR: f32 = 64.0;

/// Which part of its image a sprite shows, in pixels, and the image's size.
fn shown(
    sprite: &Sprite,
    images: &Assets<Image>,
    layouts: &Assets<TextureAtlasLayout>,
) -> Option<(Rect, Vec2)> {
    let image = images.get(&sprite.image)?;
    // A sheet never uploaded, as a memao layer's grey original before its
    // repaint, can never be bound: its material would be retried every frame.
    if !image
        .asset_usage
        .contains(bevy::asset::RenderAssetUsages::RENDER_WORLD)
    {
        return None;
    }
    let size = image.size().as_vec2();
    let rect = match (&sprite.texture_atlas, sprite.rect) {
        (Some(atlas), _) => {
            let layout = layouts.get(&atlas.layout)?;
            let cell = layout.textures.get(atlas.index)?;
            Rect::new(
                cell.min.x as f32,
                cell.min.y as f32,
                cell.max.x as f32,
                cell.max.y as f32,
            )
        }
        (None, Some(rect)) => rect,
        (None, None) => Rect::from_corners(Vec2::ZERO, size),
    };
    Some((rect, size))
}

/// How much nearer the camera a card must stand for its bottom edge, `bottom`
/// art pixels above its feet (below, when negative), to clear the ground. A
/// row drawn under the feet sinks along the view's up, which falls by the
/// pitch's cosine for every unit and is only won back at its sine per unit
/// brought nearer.
pub(crate) fn clear_of_the_ground(bottom: f32) -> f32 {
    off_the_ground(bottom).max(0.0)
}

/// [`clear_of_the_ground`] for a bottom edge above the feet as well: how much
/// further from the camera, as a negative, such a card may stand before the
/// ground behind its feet covers its bottom edge.
pub(crate) fn off_the_ground(bottom: f32) -> f32 {
    let sin = super::squash();
    -bottom / K * (1.0 - sin * sin).sqrt() / sin
}

/// [`clear_of_the_ground`] undone: how far under its feet a card drawn
/// `nearer` meets the ground, and so a pond's surface.
pub(crate) fn under_the_feet(nearer: f32) -> f32 {
    let sin = super::squash();
    -nearer.max(0.0) * K * sin / (1.0 - sin * sin).sqrt()
}

/// How much nearer the camera a point `up` art pixels above the ground is:
/// height rises up the screen by the pitch's cosine and toward the camera by
/// its sine.
fn above_the_ground(up: f32) -> f32 {
    let sin = super::squash();
    up.max(0.0) / K * sin / (1.0 - sin * sin).sqrt()
}

/// How much nearer the camera to draw a body standing at `standing`, `world`
/// on the ground, for it to be drawn among its ship's layers: nought for one
/// not on a ship's deck.
fn aboard(
    world: Vec2,
    standing: Vec3,
    mut at: Entity,
    parents: &Query<&ChildOf>,
    storeys: &Query<&rareicon_world::structures::Storey>,
) -> f32 {
    let storey = loop {
        if let Ok(storey) = storeys.get(at) {
            break *storey;
        }
        match parents.get(at) {
            Ok(parent) => at = parent.parent(),
            Err(_) => return 0.0,
        }
    };
    if storey != rareicon_world::structures::Storey::ABOARD {
        return 0.0;
    }
    let now = super::now();
    let Some(ship) = rareicon_world::transport::airship::aboard(world, now) else {
        return 0.0;
    };
    let middle = rareicon_world::transport::airship::deck(ship, now).middle;
    let course = rareicon_world::transport::airship::course(ship, now);
    let back = view() * Vec3::Z;
    let apart = (standing - super::scene(middle / TILE_SIZE as f32, course.floor)).dot(back);
    // As near as the hull is drawn for its height, which every part of the
    // ship takes from it.
    let hull = above_the_ground(crate::transport::airship::aloft(course.up));
    hull + ABOARD_NEAR - apart + apart * ABOARD_ORDER
}

/// World pixels from the camera past which a sprite is not dealt: twice the
/// widest view an online client is allowed.
pub(crate) const FAR: f32 = 2.0 * crate::actor::camera::ONLINE_VIEW;

/// Bodies whose storey a deal keeps before it forgets the gone.
const STOOD_KEPT: usize = 4096;

/// World pixels the camera crosses before every card is dealt again: far
/// under how much further than the view [`FAR`] reaches.
const ALL_AGAIN: f32 = 256.0;

/// What has moved anything a sprite hangs from, however placed: dealt every
/// card every frame, it was most of what the game's own systems cost. A
/// sprite's own art, place and visibility are asked of it, which a parent's
/// move or hiding reaches: asked of every entity here, their scan was a
/// third of the deal.
type Touched = Or<(
    Changed<Perched>,
    Changed<Aloft>,
    Changed<Nearer>,
    Changed<SeenThrough>,
    Changed<super::Floored>,
)>;

/// A part of [`deal`] the clock names apart in the `over:` lines. `Sprites`
/// holds `Place` and `Spawn`; what it spends beyond them is the skip.
#[derive(Clone, Copy)]
enum Phase {
    Prune,
    Touched,
    Sprites,
    Place,
    Spawn,
}

/// Made once: the clock files a span by name when it is made, under a lock.
#[cfg(feature = "clock")]
fn phase(phase: Phase) -> bevy::log::tracing::span::Entered<'static> {
    static PHASES: std::sync::LazyLock<[bevy::log::tracing::Span; 5]> =
        std::sync::LazyLock::new(|| {
            [
                "rareicon::iso::cards::deal::prune",
                "rareicon::iso::cards::deal::touched",
                "rareicon::iso::cards::deal::sprites",
                "rareicon::iso::cards::deal::place",
                "rareicon::iso::cards::deal::spawn",
            ]
            .map(|name| info_span!("system", name = name))
        });
    PHASES[phase as usize].enter()
}

#[cfg(not(feature = "clock"))]
struct Unclocked;

#[cfg(not(feature = "clock"))]
fn phase(_: Phase) -> Unclocked {
    Unclocked
}

fn deal(
    mut commands: Commands,
    mut dealt: ResMut<Dealt>,
    blank: Res<Blank>,
    sprites: Query<(
        Entity,
        Ref<Sprite>,
        Ref<GlobalTransform>,
        Ref<InheritedVisibility>,
        Option<&Anchor>,
        Has<MemaoLayer>,
        Has<Footprint>,
        Has<Pool>,
        Has<Lies>,
        Has<Overhangs>,
        Option<&Aloft>,
        Option<&Nearer>,
        (Option<&Indexed>, Option<&SeenThrough>, Has<OverTheBlades>),
        Has<memao::Whole>,
        (Has<Turns>, Has<Broad>),
    )>,
    parents: Query<&ChildOf>,
    roots: Query<&GlobalTransform>,
    // Paired to stay under a system's sixteen parameters.
    (
        storeys,
        perches,
        floors,
        looking,
        alofts,
        touched_now,
        mut was,
        rides,
        mut curtains,
        restoried,
        mut stood_on,
        mut moving,
        mut stood,
    ): (
        Query<&rareicon_world::structures::Storey>,
        Query<&Perched>,
        Query<&super::Floored>,
        Query<&crate::actor::camera::CameraAnchor>,
        Query<&Aloft>,
        Query<Entity, Touched>,
        Local<Option<(IVec2, f32)>>,
        Query<(), With<Rides>>,
        Local<super::curtain::Curtains>,
        Query<
            (Entity, &rareicon_world::structures::Storey),
            Changed<rareicon_world::structures::Storey>,
        >,
        Local<EntityHashMap<rareicon_world::structures::Storey>>,
        Local<EntityHashSet>,
        Local<HashMap<[u32; 3], (Vec3, f32, f32)>>,
    ),
    headings: Res<Headings>,
    mut cards: Query<(
        &mut Card,
        Option<&mut MeshMaterial3d<FaceMaterial>>,
        Option<&mut MeshMaterial3d<IndexedMaterial>>,
        &mut Transform,
        &mut Visibility,
    )>,
    images: Res<Assets<Image>>,
    layouts: Res<Assets<TextureAtlasLayout>>,
    mut materials: ResMut<Assets<FaceMaterial>>,
    mut faces: ResMut<Faces>,
    mut indexed_materials: ResMut<Assets<IndexedMaterial>>,
    mut indexed_faces: ResMut<IndexedFaces>,
    mut table: ResMut<super::table::Table>,
) {
    {
        let _phase = phase(Phase::Prune);
        if faces.0.len() >= FACES_KEPT {
            let shown: HashSet<(AssetId<Image>, bool)> = cards
                .iter()
                .filter_map(|(card, ..)| card.drawn)
                .map(|face| (face.image, face.blend))
                .collect();
            faces.0.retain(|face, _| shown.contains(face));
        }
        if indexed_faces.0.len() >= FACES_KEPT {
            let shown: HashSet<(AssetId<Image>, bool, bool)> = cards
                .iter()
                .filter_map(|(card, ..)| card.drawn)
                .map(|face| (face.image, face.blend, face.solid))
                .collect();
            indexed_faces
                .0
                .retain(|(sheet, _, blend, solid), _| shown.contains(&(*sheet, *blend, *solid)));
        }
    }
    let looking = looking.iter().next().map(|anchor| anchor.0);
    stood.clear();
    // Every card again only when what places all of them moves: the zoom,
    // which is the grid they are snapped to, or the camera crossing a cell,
    // which is what is far enough off to leave alone. Otherwise only what
    // changed, or stands on something that rides.
    let now = (
        looking.map_or(IVec2::ZERO, |at| (at / ALL_AGAIN).floor().as_ivec2()),
        super::fine(),
    );
    let all = was.replace(now) != Some(now);
    let touched = &mut *moving;
    touched.clear();
    {
        let _phase = phase(Phase::Touched);
        touched.extend(touched_now.iter());
    }
    // A storey is written again every frame it is interpolated, the same
    // storey as before: what an unchanged one touched was most of a deal.
    for (body, storey) in &restoried {
        if stood_on.insert(body, *storey) != Some(*storey) {
            touched.insert(body);
        }
    }
    if stood_on.len() > STOOD_KEPT {
        stood_on.retain(|body, _| storeys.contains(*body));
    }
    let touched = &*touched;
    let moved = |mut at: Entity| loop {
        if touched.contains(&at) || rides.contains(at) {
            return true;
        }
        if storeys
            .get(at)
            .is_ok_and(|storey| *storey != rareicon_world::structures::Storey::GROUND)
        {
            return true;
        }
        match parents.get(at) {
            Ok(parent) => at = parent.parent(),
            Err(_) => return false,
        }
    };
    let _sprites = phase(Phase::Sprites);
    for (
        entity,
        sprite,
        at,
        seen,
        anchor,
        figure,
        print,
        pool,
        lies,
        overhangs,
        aloft,
        pulled,
        (indexed, seen_through, over_the_blades),
        whole,
        (turns, broad),
    ) in &sprites
    {
        // Hidden is left alone, whatever moved it: a baked figure's layers
        // rode with it and were placed every frame to be drawn by nobody.
        // Shown again, its visibility changing is what touches it. A layer
        // gives its card back, a dozen of them a figure.
        if !seen.get() {
            match figure {
                true => {
                    if let Some(card) = dealt.0.remove(&entity) {
                        if let Some(slot) = cards.get(card).ok().and_then(|(card, ..)| card.slot) {
                            table.give(slot);
                        }
                        commands.entity(card).despawn();
                    }
                }
                false => {
                    if let Some((.., mut visible)) = dealt
                        .0
                        .get(&entity)
                        .and_then(|card| cards.get_mut(*card).ok())
                    {
                        visible.set_if_neq(Visibility::Hidden);
                    }
                }
            }
            continue;
        }
        // The whole figure, baked, stands on its feet as its layers did.
        let figure = figure || whole;
        let far = || {
            looking.is_some_and(|looking| {
                looking.distance_squared(at.translation().truncate()) > FAR * FAR
            })
        };
        // No card for a sprite that far off until it comes near: one each
        // was dealt and hidden again every frame.
        let card = match dealt.0.get(&entity) {
            Some(card) => *card,
            None if far() => continue,
            None => *dealt.0.entry(entity).or_insert_with(|| {
                let _phase = phase(Phase::Spawn);
                let slot = table.take();
                let mut card = commands.spawn((
                    Mesh3d(blank.0.clone()),
                    Card {
                        drawn: None,
                        of: entity,
                        slot,
                    },
                    MeshTag::new(slot.unwrap_or(0)),
                    Transform::default(),
                    Visibility::Hidden,
                ));
                match indexed {
                    Some(_) => card.insert(MeshMaterial3d::<IndexedMaterial>::default()),
                    None => card.insert(MeshMaterial3d::<FaceMaterial>::default()),
                };
                card.id()
            }),
        };
        let Ok((mut card, material3d, indexed3d, mut placed, mut visible)) = cards.get_mut(card)
        else {
            continue;
        };
        let changed = sprite.is_changed() || at.is_changed() || seen.is_changed();
        if !all && !changed && card.drawn.is_some() && !moved(entity) {
            continue;
        }
        let _placing = phase(Phase::Place);
        // Neither placed nor shown: a keeper at a tower across the realm, or
        // a crew aboard a ship far off, asked the ground under it every frame,
        // and the ground lays out roads the first time it is asked.
        if far() {
            visible.set_if_neq(Visibility::Hidden);
            continue;
        }
        let Some((rect, image)) = shown(&sprite, &images, &layouts) else {
            *visible = Visibility::Hidden;
            continue;
        };
        visible.set_if_neq(Visibility::Inherited);

        let uv_size = rect.size() / image;
        let mut uv = Affine2::from_scale_angle_translation(uv_size, 0.0, rect.min / image);
        if sprite.flip_x {
            uv *= Affine2::from_scale_angle_translation(Vec2::new(-1.0, 1.0), 0.0, Vec2::X);
        }
        if sprite.flip_y {
            uv *= Affine2::from_scale_angle_translation(Vec2::new(1.0, -1.0), 0.0, Vec2::Y);
        }
        let tint = sprite.color.to_srgba().to_u8_array();
        // A pool is soft ink well under the cut-out's threshold, and tinted
        // opaque in full sun: cut out, it vanished entirely.
        let blend = tint[3] < u8::MAX || pool;
        let face = Face {
            image: sprite.image.id(),
            cell: [
                uv.matrix2.x_axis.x,
                uv.matrix2.x_axis.y,
                uv.matrix2.y_axis.x,
                uv.matrix2.y_axis.y,
                uv.translation.x,
                uv.translation.y,
            ]
            .map(f32::to_bits),
            tint: match blend {
                true => [tint[0], tint[1], tint[2], faded(tint[3])],
                false => tint,
            },
            blend,
            solid: seen_through.is_some_and(|seen| !seen.0),
        };
        if card.drawn != Some(face) {
            let Some(slot) = card.slot else {
                visible.set_if_neq(Visibility::Hidden);
                continue;
            };
            table.face(
                slot,
                Vec4::new(
                    uv.matrix2.x_axis.x,
                    uv.matrix2.x_axis.y,
                    uv.matrix2.y_axis.x,
                    uv.matrix2.y_axis.y,
                ),
                uv.translation,
                face.tint,
            );
            if let (Some(Indexed(palette)), Some(mut indexed3d)) = (indexed, indexed3d) {
                let handle = indexed_faces
                    .0
                    .entry((face.image, palette.id(), blend, face.solid))
                    .or_insert_with(|| {
                        indexed_materials.add(IndexedMaterial {
                            mode: Vec4::new(
                                f32::from(u8::from(blend)),
                                f32::from(u8::from(face.solid)),
                                0.0,
                                0.0,
                            ),
                            sheet: sprite.image.clone(),
                            palette: palette.clone(),
                            globals: super::globals::GLOBALS,
                            table: super::table::TABLE,
                        })
                    })
                    .clone();
                if indexed3d.0 != handle {
                    indexed3d.0 = handle;
                }
            } else if let Some(mut material3d) = material3d {
                let handle = faces
                    .0
                    .entry((face.image, face.blend))
                    .or_insert_with(|| {
                        materials.add(FaceMaterial {
                            sheet: sprite.image.clone(),
                            blended: Vec4::new(f32::from(u8::from(blend)), 0.0, 0.0, 0.0),
                            table: super::table::TABLE,
                        })
                    })
                    .clone();
                if material3d.0 != handle {
                    material3d.0 = handle;
                }
            }
            card.drawn = Some(face);
        }

        if print {
            let lying = Transform {
                translation: standing(at.translation().truncate()) + Vec3::Y * 0.02,
                rotation: Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
                scale: Vec3::new(
                    rect.width() / TILE_SIZE as f32,
                    rect.height() / TILE_SIZE as f32,
                    1.0,
                ),
            };
            if *placed != lying {
                *placed = lying;
            }
            continue;
        }
        if pool {
            // Ink on the ground under the boots, drawn already foreshortened:
            // laid facing the camera and stretched back out, at the feet.
            let feet = foot_of(entity, &parents, &roots)
                .map_or(at.translation(), |foot| foot.translation());
            // Sized as the sprite is: a slime's pool squashes with its body
            // and shrinks with its hop. Off its feet by its anchor, as a
            // cart's thrown shadow is, cut to the window of its render.
            let drawn = sprite.custom_size.unwrap_or(rect.size()) * at.scale().abs().truncate();
            let off = -anchor.map_or(Vec2::ZERO, |anchor| anchor.0) * drawn;
            // Its corner on the grid rather than its middle, and with its
            // offset in: snapped at the feet and moved off them after, a
            // pulled cart's shadow fell between pixels and swam.
            let across = view() * Vec3::X / K;
            let away = -(super::along_the_ground() * Vec3::Z) / (K * super::squash());
            let middle = standing_of(feet.truncate(), entity, &parents, &storeys)
                + across * off.x
                + away * off.y;
            let corner = middle - across * (drawn.x / 2.0) + away * (drawn.y / 2.0);
            let snapped = on_the_grid_heading(corner, heading_of(entity, &parents, &headings));
            let lift = match over_the_blades {
                true => super::tufts::BLADES + 0.005,
                false => 0.025,
            };
            let lying = Transform {
                translation: middle + (snapped - corner) + Vec3::Y * lift,
                rotation: super::along_the_ground()
                    * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
                scale: Vec3::new(drawn.x / K, drawn.y / (K * super::squash()), 1.0),
            };
            if *placed != lying {
                *placed = lying;
            }
            continue;
        }
        let Some(foot) = foot_of(entity, &parents, &roots) else {
            continue;
        };
        if lies {
            let (scale, _, here) = at.to_scale_rotation_translation();
            let size = sprite.custom_size.unwrap_or(rect.size()) * scale.truncate().abs();
            let anchor = anchor.map_or(Vec2::ZERO, |anchor| anchor.0);
            // Its middle from its foot, as the flat view drew it: across the
            // screen is across the ground, and up it is away along the ground.
            let off = (here - foot.translation()).truncate() - anchor * size;
            let away = -(super::along_the_ground() * Vec3::Z);
            let across = view() * Vec3::X;
            let world = foot.translation().truncate();
            let standing = super::floored_of(world, entity, &parents, &floors)
                .unwrap_or_else(|| standing_of(world, entity, &parents, &storeys));
            let shaft = in_the_shaft(world) + pulled.map_or(0.0, |pulled| pulled.0);
            let lying = Transform {
                translation: on_the_grid(standing)
                    + across * (off.x / K)
                    + away * (off.y / (K * super::squash()))
                    + Vec3::Y * 0.02
                    + view() * Vec3::Z * shaft,
                rotation: super::along_the_ground()
                    * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
                scale: Vec3::new(size.x / K, size.y / (K * super::squash()), 1.0),
            };
            if *placed != lying {
                *placed = lying;
            }
            continue;
        }
        let (scale, turn, here) = at.to_scale_rotation_translation();
        let size = sprite.custom_size.unwrap_or(rect.size()) * scale.truncate().abs();
        let anchor = anchor.map_or(Vec2::ZERO, |anchor| anchor.0);
        // On screen in the flat view, this sprite sat `off` from its root.
        // A Memao figure's feet are drawn up its cell; here they stand on the ground.
        let drop = if figure { memao::FEET } else { 0.0 };
        let perched = perched_of(entity, &parents, &perches);
        let off = (here - foot.translation()).truncate() - anchor * size - Vec2::Y * drop
            + Vec2::Y * perched.up;
        // By rank in its stack: a figure's layers are `STACK` apart, which
        // scaled down to depth is finer than the depth buffer keeps.
        let rank = ((here.z - foot.translation().z) / STACK).clamp(-64.0, 64.0);
        let nearer = match overhangs {
            true => clear_of_the_ground(off.y - size.y / 2.0),
            false => 0.0,
        } + aloft
            .map(|aloft| aloft.0)
            .or_else(|| aloft_of(entity, &parents, &alofts))
            .map_or(0.0, above_the_ground)
            + pulled.map_or(0.0, |pulled| pulled.0)
            + perched.nearer;
        // Once a foot: a figure's dozen layers stand on one, and each asked
        // the ground and the deck under it again.
        let (standing, deck, shaft) = *stood
            .entry(foot.translation().to_array().map(f32::to_bits))
            .or_insert_with(|| {
                let world = foot.translation().truncate();
                let standing = super::floored_of(world, entity, &parents, &floors)
                    .unwrap_or_else(|| standing_of(world, entity, &parents, &storeys));
                (
                    standing,
                    aboard(world, standing, entity, &parents, &storeys),
                    in_the_shaft(world),
                )
            });
        let nearer = nearer + deck + shaft;
        let off = match turns {
            true => {
                Vec2::from_angle(turn.to_euler(EulerRot::ZYX).0).rotate(off - Vec2::Y * perched.up)
                    + Vec2::Y * perched.up
            }
            false => off,
        };
        let drawn = on_the_grid_heading(standing, heading_of(entity, &parents, &headings))
            + view() * Vec3::new(off.x / K, off.y / K, 0.05 + rank * LAYER);
        let nearer = match broad {
            true => curtains.aside(
                foot.translation().truncate() / TILE_SIZE as f32,
                drawn,
                size / K / 2.0,
                nearer,
                // From its middle: below it a dragon's frame is room for a
                // wing banked down, and held clear of the ground by its
                // bottom edge, one just beyond a run was drawn over it.
                off_the_ground(off.y),
            ),
            false => nearer,
        };
        let middle = drawn + view() * Vec3::Z * nearer;
        let wanted = Transform {
            translation: middle,
            rotation: match turns {
                true => view() * turn,
                false => view(),
            },
            scale: Vec3::new(size.x / K, size.y / K, 1.0),
        };
        if *placed != wanted {
            *placed = wanted;
        }
    }
}

/// Every body standing in a lift's shaft marked as riding, and every body
/// that has stepped out of one no longer.
fn ride_shafts(
    mut commands: Commands,
    bodies: Query<
        (Entity, &GlobalTransform, Has<Rides>),
        (
            With<rareicon_world::structures::Storey>,
            Without<crate::scenery::lift::Lift>,
        ),
    >,
) {
    let now = super::now();
    for (body, at, riding) in &bodies {
        let inside =
            rareicon_world::structures::shaft_floor(at.translation().truncate(), now).is_some();
        match (inside, riding) {
            (true, false) => {
                commands.entity(body).insert(Rides);
            }
            (false, true) => {
                commands.entity(body).remove::<Rides>();
            }
            _ => {}
        }
    }
}

/// How much nearer the camera what rides in a lift's shaft at `world` is
/// sorted: as the shaft's own posts and beams are, by `scenery::lift::sunk`.
fn in_the_shaft(world: Vec2) -> f32 {
    rareicon_world::structures::shaft_floor(world, super::now())
        .map_or(0.0, crate::scenery::lift::sunk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_never_uploaded_is_not_dealt_a_face() {
        use bevy::asset::RenderAssetUsages;
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

        let sheet = |usage| {
            Image::new_fill(
                Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                &[0; 4],
                TextureFormat::Rgba8UnormSrgb,
                usage,
            )
        };
        let mut images = Assets::<Image>::default();
        let layouts = Assets::<TextureAtlasLayout>::default();
        let grey = Sprite::from_image(images.add(sheet(RenderAssetUsages::MAIN_WORLD)));
        let drawn = Sprite::from_image(images.add(sheet(RenderAssetUsages::RENDER_WORLD)));
        assert!(shown(&grey, &images, &layouts).is_none());
        assert!(shown(&drawn, &images, &layouts).is_some());
    }

    #[test]
    fn indexed_cards_of_a_sheet_share_a_material_and_each_has_its_row() {
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

        let mut app = App::new();
        app.init_resource::<Dealt>()
            .init_resource::<Faces>()
            .init_resource::<IndexedFaces>()
            .init_resource::<super::super::table::Table>()
            .init_resource::<Headings>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<TextureAtlasLayout>>()
            .init_resource::<Assets<FaceMaterial>>()
            .init_resource::<Assets<IndexedMaterial>>()
            .insert_resource(Blank(Handle::default()))
            .add_systems(Update, deal);
        let sheet = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(Image::new_fill(
                Extent3d {
                    width: 8,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                &[0],
                TextureFormat::R8Unorm,
                RenderAssetUsages::RENDER_WORLD,
            ));
        let cell = |x: f32, color: Color| {
            let mut sprite = Sprite::from_image(sheet.clone());
            sprite.rect = Some(Rect::new(x, 0.0, x + 4.0, 4.0));
            sprite.color = color;
            (
                sprite,
                Indexed(Handle::default()),
                GlobalTransform::default(),
                InheritedVisibility::VISIBLE,
            )
        };
        let left = app.world_mut().spawn(cell(0.0, Color::WHITE)).id();
        let right = app
            .world_mut()
            .spawn(cell(4.0, Color::srgb_u8(200, 100, 50)))
            .id();
        // Dealt the first update, drawn the second.
        app.update();
        app.update();

        let world = app.world_mut();
        let drawn = |sprite: Entity| {
            let card = world.resource::<Dealt>().0[&sprite];
            let card = world.entity(card);
            (
                card.get::<Card>().unwrap().slot.unwrap(),
                card.get::<MeshTag>().unwrap().value,
                card.get::<MeshMaterial3d<IndexedMaterial>>()
                    .unwrap()
                    .0
                    .clone(),
            )
        };
        let (left_slot, left_tag, left_material) = drawn(left);
        let (right_slot, right_tag, right_material) = drawn(right);
        assert_ne!(left_slot, right_slot);
        assert_eq!((left_tag, right_tag), (left_slot, right_slot));
        assert_eq!(left_material, right_material);
        let table = world.resource::<super::super::table::Table>();
        assert_eq!(table.row(left_slot)[6], u32::from_le_bytes([255; 4]));
        assert_eq!(
            table.row(right_slot)[6],
            u32::from_le_bytes([200, 100, 50, 255])
        );
        assert_eq!(f32::from_bits(table.row(right_slot)[4]), 0.5);
    }

    #[test]
    fn a_body_aloft_comes_as_near_as_its_height_above_the_feet() {
        let tan = 30.0_f32.to_radians().tan();
        assert!((above_the_ground(K) - tan).abs() < 1e-5);
        assert_eq!(above_the_ground(-10.0), 0.0, "nothing is below the ground");
    }

    #[test]
    fn a_card_drawn_wholly_above_its_feet_stays_where_it_stands() {
        assert_eq!(clear_of_the_ground(0.0), 0.0);
        assert_eq!(clear_of_the_ground(12.0), 0.0);
    }

    #[test]
    fn art_under_the_feet_is_brought_near_enough_to_clear_the_ground() {
        let under = 2.0;
        let nearer = clear_of_the_ground(-under * K);
        let sin = super::super::squash();
        let cos = (1.0 - sin * sin).sqrt();
        // The bottom row sinks `under * cos` and rises `nearer * sin`.
        assert!((nearer * sin - under * cos).abs() < 1e-4);
    }
}
