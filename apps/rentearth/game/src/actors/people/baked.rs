//! The crowd drawn from baked bones. A whole figure is a
//! skeleton posed on the CPU every frame and a skin buffer of its own; one
//! drawn from a bake has neither, and every one of a kind is the same mesh
//! and material, so they are drawn together.
//!
//! The bake is of the skeleton, not of the vertices as a creature's is
//! (`vat`): a texture with a row a frame and three texels a bone, the rows
//! of the bone's matrix. Whatever is skinned to that skeleton is drawn from
//! it (`baked.wesl`), so a new garment wants no bake of its own. It is made
//! here as the game starts: a hidden figure is stood at the origin and taken
//! through each sequence a frame at a time, and its bones read off.
//!
//! What is drawn from it is a look: a figure as dressed, body and gear. Each
//! of [`LOOKS`] is put on a figure stood out of sight, by the gear's own
//! rules, and what it is then drawn as is taken: its body with what the gear
//! covers left out, each piece at its coarsest level, its hair as thin as
//! distance has it. One of the crowd wears the look its seed gives it, and
//! is tinted by it: its skin, its clothes and its hair each one of a few
//! shades, so two in one look are not twins.
//!
//! The bones are kept between runs (`bones-<character>-<key>.bin` in the
//! user's cache), read back if the character's file and the sequences are
//! what they were made of. `RENTEARTH_BAKE_CACHE=0` makes them afresh.
//!
//! The crowd past its nearest few is drawn so (`crowd::tier`).
//! `RENTEARTH_BAKED_CROWD=<n>` stands `n` more in rows before the player,
//! walking and standing in place, to look at and to time.

use std::collections::HashMap;

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::VisibilityRange;
use bevy::gltf::{Gltf, GltfMaterialName, GltfMeshName};
use bevy::image::ImageSampler;
use bevy::light::NotShadowCaster;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{MeshTag, VertexAttributeValues};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;

use super::Player;
use super::garb::{self, LOOKS, Stuff};
use crate::actors::figure::Figure;
use crate::items::gear::{Clothed, WornPiece, level_of};

/// The sequences baked, whether each loops, and frames a second it is baked
/// at: the first six are wanted, the rest taken where the character's file or
/// its `footwork` and `crowd` packs have them. Standing about is baked at
/// half the rate of the feet's work, to keep the texture within [`ROWS`].
const BASE: usize = 6;
const WANTED: &[(&str, bool, f32)] = &[
    ("idle", true, 30.0),
    ("walk", true, 30.0),
    ("relaxed_idle", true, 30.0),
    ("relaxed_walk", true, 30.0),
    ("idle_break_1", false, 15.0),
    ("idle_break_2", false, 15.0),
    ("idle_break_3", false, 15.0),
    ("idle_break_4", false, 15.0),
    ("relaxed_idle_break_1", false, 15.0),
    ("relaxed_idle_break_2", false, 15.0),
    ("relaxed_idle_break_3", false, 15.0),
    ("relaxed_idle_break_4", false, 15.0),
    ("relaxed_idle_break_5", false, 15.0),
    ("relaxed_idle_break_6", false, 15.0),
    ("relaxed_idle_break_8", false, 15.0),
    ("relaxed_idle_break_9", false, 15.0),
    ("walk_start", false, 30.0),
    ("walk_stop", false, 30.0),
    ("relaxed_walk_start", false, 30.0),
    ("relaxed_walk_stop", false, 30.0),
    ("turn_045_l", false, 30.0),
    ("turn_045_r", false, 30.0),
    ("turn_090_l", false, 30.0),
    ("turn_090_r", false, 30.0),
    ("turn_135_l", false, 30.0),
    ("turn_135_r", false, 30.0),
    ("turn_180_l", false, 30.0),
    ("turn_180_r", false, 30.0),
    ("relaxed_turn_045_l", false, 30.0),
    ("relaxed_turn_045_r", false, 30.0),
    ("relaxed_turn_090_l", false, 30.0),
    ("relaxed_turn_090_r", false, 30.0),
    ("relaxed_turn_135_l", false, 30.0),
    ("relaxed_turn_135_r", false, 30.0),
    ("relaxed_turn_180_l", false, 30.0),
    ("relaxed_turn_180_r", false, 30.0),
    ("avoid_06_ll", false, 30.0),
    ("avoid_06_rr", false, 30.0),
    ("talk", true, 15.0),
    ("nod_yes", false, 15.0),
    ("shake_no", true, 15.0),
    ("phone", true, 15.0),
    ("arms_folded", true, 15.0),
    ("look_around", true, 15.0),
    ("tired", true, 15.0),
    ("drink", false, 15.0),
    ("chair_down", false, 30.0),
    ("chair_sit", true, 15.0),
    ("chair_talk", true, 15.0),
    ("chair_nod", true, 15.0),
    ("chair_up", false, 30.0),
    ("sit", true, 15.0),
];
const _: () = assert!(WANTED.len() <= CLIPS, "the tag and `clips` hold 64");
/// The packs the crowd's sequences are looked for in, past the file's own.
const PACKS: [&str; 2] = ["footwork", "crowd"];
/// The texture's rows at most: what every GPU takes.
const ROWS: u32 = 8192;
/// Hidden figures posed at once while the bones are read off.
const PUPPETS: usize = 8;
/// Seconds an instance's start is kept to, which the hour divides.
const SPAN: f32 = 900.0;
/// Sequences the shader's table holds, as six bits of a tag count them.
const CLIPS: usize = 64;
/// Where a figure is stood to be dressed, out of sight under the sea, and
/// how long what it is drawn as must stay as it is before it is taken.
pub(super) const DRESSED_AT: Vec3 = Vec3::new(0.0, -600.0, 0.0);
const SETTLED: f32 = 1.0;
/// A part of more triangles than this is thinned for the crowd, its
/// vertices within this of one another made one: a body is 25,000 triangles
/// with no coarser level of its own, and none of the crowd is seen from
/// nearer than its eight figures stand.
const THINNED_PAST: usize = 1_500;
const THINNED_TO: f32 = 0.03;
/// How far apart the trial's rows and files stand, and how far before the
/// player its first row.
const APART: f32 = 1.6;
const BEFORE: f32 = 4.0;

const SHADER: Handle<Shader> = uuid_handle!("c3f8a1d6-52e7-4b09-9a4d-7e61b0f3c825");

pub struct BakedPlugin;

impl Plugin for BakedPlugin {
    fn build(&self, app: &mut App) {
        if !crate::actors::model::exported() {
            return;
        }
        let count =
            crate::base::dev::get("RENTEARTH_BAKED_CROWD").and_then(|n| n.parse::<usize>().ok());
        app.add_plugins(MaterialPlugin::<BakedMaterial>::default())
            .insert_resource(Trial(count.unwrap_or(0)))
            .init_resource::<BakeShare>()
            .add_systems(Startup, (compile, begin))
            .add_systems(PostUpdate, record.after(TransformSystems::Propagate))
            .add_systems(Update, (dress, stand, shared));
    }
}

pub type BakedMaterial = ExtendedMaterial<StandardMaterial, Bones>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct Bones {
    /// Each sequence: first frame, frames, frames a second, loops (0 or 1).
    #[uniform(100)]
    clips: [Vec4; CLIPS],
    #[texture(101, sample_type = "float", filterable = false)]
    bones: Handle<Image>,
    /// Where in a tint its shade is and the bits of it, and the shades.
    #[uniform(102)]
    shades: Shades,
}

#[derive(ShaderType, Reflect, Debug, Clone)]
struct Shades {
    at: UVec4,
    dyes: [Vec4; 8],
}

impl Shades {
    fn of(stuff: Stuff, look: usize) -> Self {
        let (at, bits) = stuff.bits();
        Self {
            at: UVec4::new(at, bits, 0, 0),
            dyes: stuff.shades(look).map(|shade| shade.extend(1.0)),
        }
    }
}

impl MaterialExtension for Bones {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn deferred_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("baked.wesl"),
            "rentearth/people/baked.wesl".to_owned(),
        ),
    );
}

/// How many the trial stands.
#[derive(Resource)]
struct Trial(usize);

/// The bake under way: the hidden figures, and what has been read off them.
#[derive(Resource)]
struct Baking {
    gltf: Handle<Gltf>,
    packs: Vec<Handle<Gltf>>,
    puppets: Vec<Entity>,
    stage: Stage,
    /// Each bone's matrix, row by row, frame after frame.
    rows: Vec<f32>,
    cache: Option<std::path::PathBuf>,
    began: bevy::platform::time::Instant,
}

/// A sequence in the texture: its name, first row, rows, rate and whether
/// it loops.
#[derive(Clone, Debug, PartialEq)]
struct Laid {
    name: String,
    first: u32,
    frames: u32,
    rate: f32,
    loops: bool,
}

enum Stage {
    /// Waiting on the figure, its packs and its sequences.
    Loading,
    /// Each puppet set to a frame of a sequence, to be read next frame.
    Set {
        table: Vec<Laid>,
        nodes: Vec<AnimationNodeIndex>,
        /// Frames yet to be set, as (sequence, frame), the next last.
        left: Vec<(usize, u32)>,
        posing: Vec<Posing>,
        read: usize,
    },
}

/// A puppet: its animation player, its skin's joints, and the frame it was
/// set to.
struct Posing {
    player: Entity,
    joints: Vec<Entity>,
    set: Option<(usize, u32)>,
}

/// A look's parts, each a mesh and what draws it.
type Parts = Vec<(Handle<Mesh>, Handle<BakedMaterial>)>;

/// A look: its parts, and the one coarse mesh of them all that casts its
/// shadow. Each part drawn again into each of the sun's maps was most of
/// what a street of them cost.
struct Look {
    parts: Parts,
    shade: (Handle<Mesh>, Handle<BakedMaterial>),
}

/// The layer a look's shade is drawn on: the sun's, and no camera's.
pub const SHADES: usize = 1;
/// The grid a shade is thinned to, a shadow wanting less than a body does.
const SHADE_TO: f32 = 0.06;

/// Meshes made one, of the attributes every one of them has.
fn merged(meshes: &[Mesh]) -> Mesh {
    let mut made = Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    let Some((first, rest)) = meshes.split_first() else {
        return made;
    };
    for (attribute, values) in first.attributes() {
        let mut all = Some(values.clone());
        for mesh in rest {
            all = match (all, mesh.attribute(attribute.id)) {
                (
                    Some(VertexAttributeValues::Float32x2(mut a)),
                    Some(VertexAttributeValues::Float32x2(b)),
                ) => {
                    a.extend(b);
                    Some(VertexAttributeValues::Float32x2(a))
                }
                (
                    Some(VertexAttributeValues::Float32x3(mut a)),
                    Some(VertexAttributeValues::Float32x3(b)),
                ) => {
                    a.extend(b);
                    Some(VertexAttributeValues::Float32x3(a))
                }
                (
                    Some(VertexAttributeValues::Float32x4(mut a)),
                    Some(VertexAttributeValues::Float32x4(b)),
                ) => {
                    a.extend(b);
                    Some(VertexAttributeValues::Float32x4(a))
                }
                _ => None,
            };
        }
        if let Some(all) = all {
            made.insert_attribute(*attribute, all);
        }
    }
    let mut faces: Vec<u32> = Vec::new();
    let mut before = 0;
    for mesh in meshes {
        let count = mesh.count_vertices() as u32;
        match mesh.indices() {
            Some(bevy::mesh::Indices::U16(i)) => faces.extend(i.iter().map(|i| *i as u32 + before)),
            Some(bevy::mesh::Indices::U32(i)) => faces.extend(i.iter().map(|i| *i + before)),
            None => faces.extend(before..before + count),
        }
        before += count;
    }
    made.insert_indices(bevy::mesh::Indices::U32(faces));
    made
}

/// The skeleton as baked: its bones by name in the texture's order, each
/// one's bind, the texture and the sequences in it.
struct Rig {
    names: HashMap<String, u16>,
    binds: Vec<Mat4>,
    texture: Handle<Image>,
    clips: [Vec4; CLIPS],
}

/// Parts of a look drawn as one: of the same stuff and texture, and so of the
/// same material. Each is a draw of its own for every look in sight.
struct Alike {
    key: (
        Stuff,
        Option<AssetId<Image>>,
        Vec<bevy::mesh::MeshVertexAttributeId>,
    ),
    base: StandardMaterial,
    meshes: Vec<Mesh>,
}

/// What is inside a mouth or on a lid, by its material: none of it is seen
/// from as far off as a baked body is.
const UNSEEN: [&str; 2] = ["teeth", "hair_eyelashes"];

fn corners(mesh: &Mesh) -> usize {
    mesh.indices().map_or(mesh.count_vertices(), |i| i.len())
}

/// How far the crowd's bake is, nought to one, and what it is doing: there
/// is none without it.
#[derive(Resource, Default, PartialEq)]
pub struct BakeShare {
    pub share: f32,
    pub doing: String,
}

/// The bones first, a fifth of it, then each look in turn.
fn shared(
    baking: Option<Res<Baking>>,
    dressing: Option<Res<Dressing>>,
    baked: Option<Res<Baked>>,
    mut share: ResMut<BakeShare>,
) {
    if baked.is_some() && share.share == 1.0 {
        return;
    }
    let looks = LOOKS.len();
    let (now, doing) = match (baked, dressing, baking) {
        (Some(_), ..) => (1.0, "ready".to_string()),
        (None, Some(dressing), _) => {
            let done = dressing.looks_done.len();
            (
                0.2 + 0.8 * done as f32 / looks as f32,
                format!("dressing look {} of {looks}", (done + 1).min(looks)),
            )
        }
        (None, None, Some(baking)) => {
            let (read, all) = match &baking.stage {
                Stage::Set { read, left, .. } => (*read, *read + left.len()),
                Stage::Loading => (0, 1),
            };
            (
                0.2 * read as f32 / all.max(1) as f32,
                format!("learning how they move: {read} of {all} frames"),
            )
        }
        (None, None, None) => (0.0, "loading the figure".to_string()),
    };
    if share.share != now || share.doing != doing {
        *share = BakeShare { share: now, doing };
    }
}

/// The looks still to be taken, and the figure the next is being put on:
/// how many meshes it was last drawn as, and for how long that has held.
#[derive(Resource)]
struct Dressing {
    rig: Rig,
    left: Vec<usize>,
    on: Option<(Entity, usize, f32)>,
    looks_done: Vec<Look>,
    sequences: HashMap<String, Clip>,
    marks: Vec<Marks>,
}

/// The bake, done: each look's parts, to be drawn by every one that wears it.
#[derive(Resource)]
pub struct Baked {
    looks: Vec<Look>,
    sequences: HashMap<String, Clip>,
    /// Each frame's [`Marks`], row for row with the texture.
    marks: Vec<Marks>,
}

/// A sequence as the crowd plays it: its row of the shader's table and its
/// rows of the texture, and what the bake measured of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    at: u32,
    first: u32,
    frames: u32,
    rate: f32,
    pub loops: bool,
    /// Metres a second its feet go, as the character's bake measured.
    pub speed: f32,
    /// Radians it turns the body to the left, start to end.
    pub turned: f32,
    /// Where the pelvis ends over the ground, in the model's own frame.
    pub ends: Vec2,
}

impl Clip {
    pub fn length(&self) -> f32 {
        self.frames as f32 / self.rate
    }

    /// Metres its body would have been carried, which the bake took out.
    pub fn travel(&self) -> f32 {
        self.speed * self.length()
    }

    #[cfg(test)]
    pub(super) fn sample(length: f32, loops: bool) -> Self {
        Self {
            at: 0,
            first: 0,
            frames: (length * 30.0) as u32,
            rate: 30.0,
            loops,
            speed: 0.0,
            turned: 0.0,
            ends: Vec2::ZERO,
        }
    }

    /// Its row at `secs` into it, as the shader picks it.
    fn row(&self, secs: f32) -> u32 {
        let frame = (secs.max(0.0) * self.rate + 0.5).floor() as u32;
        let frame = match self.loops {
            true => frame % self.frames.max(1),
            false => frame.min(self.frames.saturating_sub(1)),
        };
        self.first + frame
    }
}

/// Where a frame has the feet and the hands, about the pelvis on the ground
/// and over the floor, and the pelvis's own height: what one frame is told
/// from another by, to join two sequences where they look most alike.
type Marks = [Vec3; 5];

/// What of a character's sequences the bake reads: how fast each goes.
#[derive(serde::Deserialize, Default)]
struct Measured {
    #[serde(default)]
    sequences: HashMap<String, Pace>,
}

#[derive(serde::Deserialize, Default, Clone, Copy)]
struct Pace {
    #[serde(default)]
    speed: f32,
}

/// The character's file, its packs the crowd plays from, and its measures.
fn files(cast: &str) -> (String, Vec<String>, Vec<std::path::PathBuf>) {
    let folder = crate::actors::model::folder(cast);
    let packs: Vec<String> = PACKS
        .iter()
        .map(|pack| format!("{folder}/packs/{pack}.glb"))
        .filter(|file| crate::assets_dir().join(file).is_file())
        .collect();
    let measures = std::iter::once(format!("{folder}/character.json"))
        .chain(packs.iter().map(|pack| pack.replace(".glb", ".json")))
        .map(|file| crate::assets_dir().join(file))
        .collect();
    (format!("{folder}/character.glb"), packs, measures)
}

fn begin(mut commands: Commands, assets: Res<AssetServer>, mut images: ResMut<Assets<Image>>) {
    let cast = crate::actors::model::default_cast();
    let (file, packs, measures) = files(cast);
    let speeds = speeds(&measures);
    let read: Vec<std::path::PathBuf> = std::iter::once(&file)
        .chain(&packs)
        .map(|file| crate::assets_dir().join(file))
        .collect();
    let cache = kept_at(cast, &read);
    if let Some(kept) = cache.as_deref().and_then(Kept::read) {
        info!(
            "baked: {} bones of {} sequences read back from a run before, {} KiB",
            kept.names.len(),
            kept.done.len(),
            kept.bytes() / 1024
        );
        commands.insert_resource(kept.dressing(&mut images, &speeds));
        return;
    }
    let puppets = (0..PUPPETS)
        .map(|nth| {
            commands
                .spawn((
                    Name::new(format!("baked: puppet {nth}")),
                    WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(file.clone()))),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                ))
                .id()
        })
        .collect();
    commands.insert_resource(Baking {
        gltf: assets.load(file),
        packs: packs.into_iter().map(|pack| assets.load(pack)).collect(),
        puppets,
        stage: Stage::Loading,
        rows: Vec::new(),
        cache,
        began: bevy::platform::time::Instant::now(),
    });
}

/// Each sequence's speed by name, from every file of measures.
fn speeds(files: &[std::path::PathBuf]) -> HashMap<String, f32> {
    files
        .iter()
        .filter_map(|file| crate::base::kept::read::<Measured>(file))
        .flat_map(|measured| measured.sequences.into_iter())
        .map(|(name, pace)| (name, pace.speed))
        .collect()
}

/// A vertex's three heaviest bones and the first two's weights.
fn heaviest(bones: [u16; 4], weights: [f32; 4]) -> ([f32; 4], [f32; 2]) {
    let mut order = [0, 1, 2, 3];
    order.sort_by(|a, b| weights[*b].total_cmp(&weights[*a]));
    let kept = [order[0], order[1], order[2]];
    let sum: f32 = kept.iter().map(|i| weights[*i]).sum::<f32>().max(1e-6);
    (
        [
            bones[kept[0]] as f32,
            bones[kept[1]] as f32,
            bones[kept[2]] as f32,
            0.0,
        ],
        [weights[kept[0]] / sum, weights[kept[1]] / sum],
    )
}

/// A part's mesh as the bake draws it: its bones in its colour and their
/// weights in its second UV set. A part hung on one bone, with no skin of
/// its own, is carried into that bone's frame (`into`) and given to it whole.
/// One bound to another build's bones is carried to the bake's by `bound`.
fn part(mesh: &Mesh, rigid: Option<(u16, Mat4)>, order: &[u16], bound: &[Mat4]) -> Option<Mesh> {
    let mut made = mesh.clone();
    let count = made.count_vertices();
    let (colours, weights): (Vec<[f32; 4]>, Vec<[f32; 2]>) = match rigid {
        Some((bone, into)) => {
            if let Some(VertexAttributeValues::Float32x3(places)) =
                made.attribute_mut(Mesh::ATTRIBUTE_POSITION)
            {
                for place in places.iter_mut() {
                    *place = into.transform_point3(Vec3::from(*place)).to_array();
                }
            }
            if let Some(VertexAttributeValues::Float32x3(normals)) =
                made.attribute_mut(Mesh::ATTRIBUTE_NORMAL)
            {
                for normal in normals.iter_mut() {
                    *normal = into
                        .transform_vector3(Vec3::from(*normal))
                        .normalize_or_zero()
                        .to_array();
                }
            }
            (
                vec![[bone as f32, 0.0, 0.0, 0.0]; count],
                vec![[1.0, 0.0]; count],
            )
        }
        None => {
            let VertexAttributeValues::Uint16x4(bones) =
                mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX)?
            else {
                return None;
            };
            let VertexAttributeValues::Float32x4(weights) =
                mesh.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT)?
            else {
                return None;
            };
            if !bound.is_empty() {
                let carry = |n: usize| {
                    (0..4).fold(Mat4::ZERO, |m, i| {
                        let by = bound.get(bones[n][i] as usize).copied();
                        m + by.unwrap_or(Mat4::IDENTITY) * weights[n][i]
                    })
                };
                if let Some(VertexAttributeValues::Float32x3(places)) =
                    made.attribute_mut(Mesh::ATTRIBUTE_POSITION)
                {
                    for (n, place) in places.iter_mut().enumerate() {
                        *place = carry(n).transform_point3(Vec3::from(*place)).to_array();
                    }
                }
                if let Some(VertexAttributeValues::Float32x3(normals)) =
                    made.attribute_mut(Mesh::ATTRIBUTE_NORMAL)
                {
                    for (n, normal) in normals.iter_mut().enumerate() {
                        *normal = carry(n)
                            .transform_vector3(Vec3::from(*normal))
                            .normalize_or_zero()
                            .to_array();
                    }
                }
            }
            // Its bones as the bake numbers them.
            let baked = |bone: u16| order.get(bone as usize).copied().unwrap_or(0);
            bones
                .iter()
                .zip(weights)
                .map(|(b, w)| heaviest(b.map(baked), *w))
                .unzip()
        }
    };
    made.remove_attribute(Mesh::ATTRIBUTE_JOINT_INDEX);
    made.remove_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT);
    made.remove_attribute(Mesh::ATTRIBUTE_TANGENT);
    made.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    made.insert_attribute(Mesh::ATTRIBUTE_UV_1, weights);
    Some(made)
}

/// A mesh with every vertex in the same cell of a grid `cell` across made
/// one, and the triangles that close up left out: a coarser level, made here
/// for want of one baked.
fn thinned(mesh: &Mesh, cell: f32) -> Mesh {
    let Some(VertexAttributeValues::Float32x3(places)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        return mesh.clone();
    };
    let corners: Vec<usize> = match mesh.indices() {
        Some(bevy::mesh::Indices::U16(i)) => i.iter().map(|i| *i as usize).collect(),
        Some(bevy::mesh::Indices::U32(i)) => i.iter().map(|i| *i as usize).collect(),
        None => (0..places.len()).collect(),
    };
    // Each cell's first vertex stands for all in it.
    let mut first: HashMap<[i32; 3], u32> = HashMap::new();
    let mut kept: Vec<usize> = Vec::new();
    let stands: Vec<u32> = places
        .iter()
        .enumerate()
        .map(|(vertex, place)| {
            let key = place.map(|v| (v / cell).floor() as i32);
            *first.entry(key).or_insert_with(|| {
                kept.push(vertex);
                kept.len() as u32 - 1
            })
        })
        .collect();
    let faces: Vec<u32> = corners
        .as_chunks::<3>()
        .0
        .iter()
        .map(|face| face.map(|corner| stands[corner]))
        .filter(|face| face[0] != face[1] && face[1] != face[2] && face[0] != face[2])
        .flatten()
        .collect();
    let mut made = Mesh::new(mesh.primitive_topology(), RenderAssetUsages::default());
    for (attribute, values) in mesh.attributes() {
        let values = match values {
            VertexAttributeValues::Float32x2(v) => {
                VertexAttributeValues::Float32x2(kept.iter().map(|i| v[*i]).collect())
            }
            VertexAttributeValues::Float32x3(v) => {
                VertexAttributeValues::Float32x3(kept.iter().map(|i| v[*i]).collect())
            }
            VertexAttributeValues::Float32x4(v) => {
                VertexAttributeValues::Float32x4(kept.iter().map(|i| v[*i]).collect())
            }
            _ => continue,
        };
        made.insert_attribute(*attribute, values);
    }
    made.insert_indices(bevy::mesh::Indices::U32(faces));
    made
}

/// The hidden figures taken through the sequences a frame at a time, each
/// one's bones read off after it has been posed; then the bake made of them.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn record(
    mut commands: Commands,
    baking: Option<ResMut<Baking>>,
    gltfs: Res<Assets<Gltf>>,
    sequences: Res<Assets<AnimationClip>>,
    binds: Res<Assets<SkinnedMeshInverseBindposes>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut images: ResMut<Assets<Image>>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut players: Query<&mut AnimationPlayer>,
    skins: Query<&SkinnedMesh>,
    places: Query<&GlobalTransform>,
) {
    let Some(mut baking) = baking else {
        return;
    };
    let skin_of = |puppet: Entity| {
        children
            .iter_descendants(puppet)
            .find_map(|part| skins.get(part).ok())
    };
    let Some(skin) = baking.puppets.first().and_then(|p| skin_of(*p)) else {
        return;
    };
    let Some(bind) = binds.get(&skin.inverse_bindposes) else {
        return;
    };
    let bones = skin.joints.len();
    let baking = &mut *baking;
    match &mut baking.stage {
        Stage::Loading => {
            let Some(gltf) = gltfs.get(&baking.gltf) else {
                return;
            };
            let Some(packs) = baking
                .packs
                .iter()
                .map(|pack| gltfs.get(pack))
                .collect::<Option<Vec<_>>>()
            else {
                return;
            };
            let mut posing = Vec::new();
            for puppet in &baking.puppets {
                let player = children
                    .iter_descendants(*puppet)
                    .find(|part| players.contains(*part));
                let (Some(player), Some(skin)) = (player, skin_of(*puppet)) else {
                    return;
                };
                posing.push(Posing {
                    player,
                    joints: skin.joints.clone(),
                    set: None,
                });
            }
            let mut clips = Vec::new();
            let mut table = Vec::new();
            for (nth, (name, loops, rate)) in WANTED.iter().enumerate() {
                let clip = std::iter::once(gltf)
                    .chain(packs.iter().copied())
                    .find_map(|file| file.named_animations.get(*name));
                let Some(clip) = clip else {
                    if nth < BASE {
                        warn!("baked: no sequence {name}");
                        commands.remove_resource::<Baking>();
                        return;
                    }
                    continue;
                };
                let Some(length) = sequences.get(clip).map(|clip| clip.duration()) else {
                    return;
                };
                let frames = (length * rate).round().max(1.0) as u32;
                let first = table
                    .last()
                    .map_or(0, |last: &Laid| last.first + last.frames);
                if first + frames > ROWS || table.len() == CLIPS {
                    warn!("baked: no room for {name}");
                    continue;
                }
                clips.push(clip.clone());
                table.push(Laid {
                    name: (*name).to_owned(),
                    first,
                    frames,
                    rate: *rate,
                    loops: *loops,
                });
            }
            let (graph, nodes) = AnimationGraph::from_clips(clips);
            let graph = graphs.add(graph);
            for pose in &posing {
                commands
                    .entity(pose.player)
                    .insert(AnimationGraphHandle(graph.clone()));
                let Ok(mut playing) = players.get_mut(pose.player) else {
                    return;
                };
                for node in &nodes {
                    playing.play(*node).pause().set_weight(0.0).seek_to(0.0);
                }
            }
            let total = table.last().map_or(0, |last| last.first + last.frames);
            baking.rows = vec![0.0; total as usize * bones * 12];
            let mut left: Vec<(usize, u32)> = table
                .iter()
                .enumerate()
                .flat_map(|(at, laid)| (0..laid.frames).map(move |frame| (at, frame)))
                .collect();
            left.reverse();
            baking.stage = Stage::Set {
                table,
                nodes,
                left,
                posing,
                read: 0,
            };
        }
        Stage::Set {
            table,
            nodes,
            left,
            posing,
            read,
        } => {
            for pose in posing.iter_mut() {
                // The frame set a frame ago has been posed: read it.
                if let Some((sequence, frame)) = pose.set.take() {
                    let row = (table[sequence].first + frame) as usize * bones * 12;
                    for (bone, joint) in pose.joints.iter().enumerate() {
                        let Ok(at) = places.get(*joint) else {
                            pose.set = Some((sequence, frame));
                            return;
                        };
                        let matrix = at.to_matrix() * bind[bone];
                        for r in 0..3 {
                            let to = row + bone * 12 + r * 4;
                            baking.rows[to..to + 4].copy_from_slice(&matrix.row(r).to_array());
                        }
                    }
                    *read += 1;
                }
                let Some((sequence, frame)) = left.pop() else {
                    continue;
                };
                if let Ok(mut playing) = players.get_mut(pose.player) {
                    for (at, node) in nodes.iter().enumerate() {
                        if let Some(active) = playing.animation_mut(*node) {
                            let on = at == sequence;
                            active.set_weight(f32::from(u8::from(on)));
                            if on {
                                active.seek_to(frame as f32 / table[sequence].rate);
                            }
                        }
                    }
                }
                pose.set = Some((sequence, frame));
            }
            if !left.is_empty() || posing.iter().any(|pose| pose.set.is_some()) {
                return;
            }

            // Every sequence read: kept for the next run, and made the rig.
            let names: Vec<String> = skin
                .joints
                .iter()
                .map(|joint| {
                    names
                        .get(*joint)
                        .map(|name| name.to_string())
                        .unwrap_or_default()
                })
                .collect();
            let kept = Kept {
                names,
                binds: bind.to_vec(),
                done: std::mem::take(table),
                rows: std::mem::take(&mut baking.rows),
            };
            if let Some(file) = &baking.cache {
                kept.write(file);
            }
            let took = baking.began.elapsed().as_secs_f32();
            info!(
                "baked: {} bones over {} frames of {} sequences, {} KiB in {took:.1} s, {:.2} s a sequence",
                kept.names.len(),
                kept.done.iter().map(|laid| laid.frames).sum::<u32>(),
                kept.done.len(),
                kept.bytes() / 1024,
                took / kept.done.len() as f32
            );
            for puppet in &baking.puppets {
                commands.entity(*puppet).despawn();
            }
            commands.remove_resource::<Baking>();
            let (_, _, measures) = files(crate::actors::model::default_cast());
            commands.insert_resource(kept.dressing(&mut images, &speeds(&measures)));
        }
    }
}

/// The bones as read off the hidden figures, or read back from a run before:
/// each bone's name and bind, each sequence as laid in the texture, and every
/// bone's matrix row by row, frame after frame.
struct Kept {
    names: Vec<String>,
    binds: Vec<Mat4>,
    done: Vec<Laid>,
    rows: Vec<f32>,
}

const KEPT_AS: &[u8; 8] = b"REBONES2";
/// Radians a sequence's pelvis must turn for it to be taken as turning the
/// body: a stop's ends in a stance turned some degrees from a walk's.
const TURNS: f32 = 0.5;
/// The bones whose places tell one frame from another: the pelvis first.
const MARKED: [&str; 5] = ["pelvis", "foot_l", "foot_r", "hand_l", "hand_r"];

impl Kept {
    /// The texture's size: three `Rgba32Float` texels a bone, a row a frame.
    fn bytes(&self) -> usize {
        let frames: u32 = self.done.iter().map(|laid| laid.frames).sum();
        self.names.len() * 3 * frames as usize * 16
    }

    /// The texture made of them, and the looks to be taken with it.
    fn dressing(self, images: &mut Assets<Image>, speeds: &HashMap<String, f32>) -> Dressing {
        let total: u32 = self.done.iter().map(|laid| laid.frames).sum();
        let marks = self.marks();
        let mut image = Image::new(
            Extent3d {
                width: self.names.len() as u32 * 3,
                height: total,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            self.rows
                .iter()
                .flat_map(|value| value.to_le_bytes())
                .collect(),
            TextureFormat::Rgba32Float,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::nearest();
        let mut clips = [Vec4::ZERO; CLIPS];
        let mut sequences = HashMap::new();
        for (at, laid) in self.done.iter().enumerate() {
            clips[at] = Vec4::new(
                laid.first as f32,
                laid.frames as f32,
                laid.rate,
                f32::from(u8::from(laid.loops)),
            );
            let last = (laid.first + laid.frames).saturating_sub(1);
            let (start, end) = (self.pelvis(laid.first), self.pelvis(last));
            let pelvis = marks.get(last as usize).map_or(Vec3::ZERO, |m| m[0]);
            sequences.insert(
                laid.name.clone(),
                Clip {
                    at: at as u32,
                    first: laid.first,
                    frames: laid.frames,
                    rate: laid.rate,
                    loops: laid.loops,
                    speed: speeds.get(&laid.name).copied().unwrap_or(0.0),
                    turned: Some(turned(start, end))
                        .filter(|by| by.abs() > TURNS)
                        .unwrap_or(0.0),
                    ends: pelvis.xz(),
                },
            );
        }
        let names = self.names.into_iter().enumerate();
        Dressing {
            rig: Rig {
                names: names.map(|(bone, name)| (name, bone as u16)).collect(),
                binds: self.binds,
                texture: images.add(image),
                clips,
            },
            left: (0..LOOKS.len()).rev().collect(),
            on: None,
            looks_done: Vec::new(),
            sequences,
            marks,
        }
    }

    /// A bone's skinning matrix at a row of the texture.
    fn matrix(&self, bone: usize, row: u32) -> Option<Mat4> {
        let at = (row as usize * self.names.len() + bone) * 12;
        let m = self.rows.get(at..at + 12)?;
        Some(Mat4::from_cols_array(&[
            m[0], m[4], m[8], 0.0, m[1], m[5], m[9], 0.0, m[2], m[6], m[10], 0.0, m[3], m[7],
            m[11], 1.0,
        ]))
    }

    fn pelvis(&self, row: u32) -> Option<Mat4> {
        let bone = self.names.iter().position(|name| name == MARKED[0])?;
        self.matrix(bone, row)
    }

    /// Each frame's [`Marks`], from where each marked bone's bind is carried.
    fn marks(&self) -> Vec<Marks> {
        let total: u32 = self.done.iter().map(|laid| laid.frames).sum();
        let bones: Vec<Option<(usize, Vec3)>> = MARKED
            .iter()
            .map(|name| {
                let bone = self.names.iter().position(|n| n == name)?;
                let rest = self.binds.get(bone)?.inverse().w_axis.truncate();
                Some((bone, rest))
            })
            .collect();
        (0..total)
            .map(|row| {
                let place = |n: usize| {
                    bones[n]
                        .and_then(|(bone, rest)| {
                            Some(self.matrix(bone, row)?.transform_point3(rest))
                        })
                        .unwrap_or(Vec3::ZERO)
                };
                let pelvis = place(0);
                let mut marks = [Vec3::ZERO; 5];
                marks[0] = pelvis;
                for (n, mark) in marks.iter_mut().enumerate().skip(1) {
                    *mark = place(n) - Vec3::new(pelvis.x, 0.0, pelvis.z);
                }
                marks
            })
            .collect()
    }

    fn write(&self, file: &std::path::Path) {
        let mut bytes: Vec<u8> = KEPT_AS.to_vec();
        let number = |bytes: &mut Vec<u8>, n: u32| bytes.extend(n.to_le_bytes());
        let text = |bytes: &mut Vec<u8>, text: &str| {
            bytes.extend((text.len() as u32).to_le_bytes());
            bytes.extend(text.as_bytes());
        };
        number(&mut bytes, self.names.len() as u32);
        number(&mut bytes, self.done.len() as u32);
        for laid in &self.done {
            text(&mut bytes, &laid.name);
            number(&mut bytes, laid.first);
            number(&mut bytes, laid.frames);
            number(&mut bytes, laid.rate.to_bits());
            number(&mut bytes, u32::from(laid.loops));
        }
        for name in &self.names {
            text(&mut bytes, name);
        }
        let floats = self.binds.iter().flat_map(|bind| bind.to_cols_array());
        bytes.extend(
            floats
                .chain(self.rows.iter().copied())
                .flat_map(f32::to_le_bytes),
        );
        let written = file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(file, bytes));
        if let Err(error) = written {
            warn!("baked: {} not written: {error}", file.display());
        }
    }

    fn read(file: &std::path::Path) -> Option<Self> {
        let bytes = std::fs::read(file).ok()?;
        let mut at = KEPT_AS.len();
        if bytes.get(..at)? != KEPT_AS {
            return None;
        }
        let number = |at: &mut usize| {
            let n = u32::from_le_bytes(bytes.get(*at..*at + 4)?.try_into().ok()?);
            *at += 4;
            Some(n)
        };
        let text = |at: &mut usize| {
            let length = number(at)? as usize;
            let text = String::from_utf8(bytes.get(*at..*at + length)?.to_vec()).ok()?;
            *at += length;
            Some(text)
        };
        let (bones, sequences) = (number(&mut at)? as usize, number(&mut at)? as usize);
        let mut done = Vec::new();
        for _ in 0..sequences {
            done.push(Laid {
                name: text(&mut at)?,
                first: number(&mut at)?,
                frames: number(&mut at)?,
                rate: f32::from_bits(number(&mut at)?),
                loops: number(&mut at)? != 0,
            });
        }
        let mut names = Vec::new();
        for _ in 0..bones {
            names.push(text(&mut at)?);
        }
        let floats: Vec<f32> = bytes
            .get(at..)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|four| f32::from_le_bytes(*four))
            .collect();
        let total: u32 = done.iter().map(|laid| laid.frames).sum();
        if floats.len() != bones * 16 + total as usize * bones * 12 {
            return None;
        }
        let (binds, rows) = floats.split_at(bones * 16);
        Some(Self {
            names,
            binds: binds
                .as_chunks::<16>()
                .0
                .iter()
                .map(Mat4::from_cols_array)
                .collect(),
            done,
            rows: rows.to_vec(),
        })
    }
}

/// Radians a bone turns to the left about the up, between two of its poses.
fn turned(from: Option<Mat4>, to: Option<Mat4>) -> f32 {
    let (Some(from), Some(to)) = (from, to) else {
        return 0.0;
    };
    let by = to * from.inverse();
    let x = by.transform_vector3(Vec3::X);
    (-x.z).atan2(x.x)
}

/// Where a character's bones are kept between runs: named by the files they
/// were read off and the sequences taken, so either changing makes it afresh.
fn kept_at(cast: &str, files: &[std::path::PathBuf]) -> Option<std::path::PathBuf> {
    use std::hash::{Hash, Hasher};
    if crate::base::dev::get("RENTEARTH_BAKE_CACHE").is_some_and(|v| v == "0") {
        return None;
    }
    let mut key = std::collections::hash_map::DefaultHasher::new();
    for file in files {
        let made = std::fs::metadata(file).ok()?;
        (made.len(), made.modified().ok()?).hash(&mut key);
    }
    for (name, loops, rate) in WANTED {
        (name, loops, rate.to_bits()).hash(&mut key);
    }
    let name = format!("bones-{cast}-{:016x}.bin", key.finish());
    Some(dirs::cache_dir()?.join("rentearth").join(name))
}

/// Each look put on a figure out of sight, and what the figure is drawn as
/// taken once it has stopped changing.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn dress(
    mut commands: Commands,
    time: Res<Time>,
    dressing: Option<ResMut<Dressing>>,
    mut meshes: ResMut<Assets<Mesh>>,
    standard: Res<Assets<StandardMaterial>>,
    mut materials: ResMut<Assets<BakedMaterial>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
    pieces: Query<&WornPiece>,
    clothed: Query<(), With<Clothed>>,
    binds: Res<Assets<SkinnedMeshInverseBindposes>>,
    drawn: Query<(
        Entity,
        &Mesh3d,
        &MeshMaterial3d<StandardMaterial>,
        Option<&SkinnedMesh>,
        Option<&GltfMeshName>,
        Option<&GltfMaterialName>,
        &InheritedVisibility,
    )>,
    places: Query<&GlobalTransform>,
) {
    let Some(mut dressing) = dressing else {
        return;
    };
    let Some((figure, was, held)) = dressing.on else {
        let Some(look) = dressing.left.pop() else {
            return;
        };
        let figure = commands
            .spawn((
                Name::new(format!("baked: look {look}")),
                Figure::default(),
                LOOKS[look].wears(),
                Transform::from_translation(DRESSED_AT),
                Visibility::Inherited,
            ))
            .id();
        if let Some(cast) = LOOKS[look].cast() {
            commands.entity(figure).insert(cast);
        }
        dressing.on = Some((figure, 0, 0.0));
        return;
    };
    let at = dressing.looks_done.len();
    // What it is drawn as: every mesh in sight under it, a piece of gear at
    // its coarsest level only.
    let all: Vec<_> = children
        .iter_descendants(figure)
        .filter_map(|part| drawn.get(part).ok())
        .filter(|(.., seen)| seen.get())
        .collect();
    let piece_of = |part: Entity| {
        parents
            .iter_ancestors(part)
            .find(|above| pieces.contains(*above))
    };
    let level = |name: Option<&GltfMeshName>| name.and_then(|name| level_of(&name.0));
    let mut coarsest: HashMap<Entity, usize> = HashMap::new();
    for (part, _, _, _, name, ..) in &all {
        if let (Some(piece), Some(level)) = (piece_of(*part), level(*name)) {
            let most = coarsest.entry(piece).or_default();
            *most = (*most).max(level);
        }
    }
    let kept: Vec<_> = all
        .into_iter()
        .filter(
            |(part, _, _, _, name, ..)| match (piece_of(*part), level(*name)) {
                (Some(piece), Some(level)) => coarsest.get(&piece) == Some(&level),
                _ => true,
            },
        )
        .collect();
    let held = if kept.len() == was && was > 0 && clothed.contains(figure) {
        held + time.delta_secs()
    } else {
        0.0
    };
    if held < SETTLED {
        dressing.on = Some((figure, kept.len(), held));
        return;
    }
    let mut alike: Vec<Alike> = Vec::new();
    {
        let rig = &dressing.rig;
        let bone = |entity: Entity| {
            let name = names.get(entity).ok()?;
            rig.names.get(name.as_str()).copied()
        };
        for (entity, mesh, material, skinned, _, named, _) in kept {
            let (Some(mesh), Some(base)) = (meshes.get(&mesh.0), standard.get(&material.0)) else {
                continue;
            };
            let named = named.map_or("", |name| name.0.as_str());
            let slot = piece_of(entity).and_then(|piece| pieces.get(piece).ok());
            let stuff = Stuff::of(slot.map(|piece| piece.slot), named);
            if LOOKS[at].leaves_out(stuff, named) || UNSEEN.iter().any(|n| named.starts_with(n)) {
                continue;
            }
            let (rigid, order, bound) = match skinned {
                // Its own bones, as the bake numbers them, one it does not have
                // as the nearest above it; and what carries each from where it
                // is bound to where the bake's is.
                Some(skin) => {
                    let on: Vec<(u16, bool)> = (skin.joints.iter())
                        .map(|joint| match bone(*joint) {
                            Some(bone) => (bone, true),
                            None => {
                                let above = parents.iter_ancestors(*joint).find_map(bone);
                                (above.unwrap_or(0), false)
                            }
                        })
                        .collect();
                    let own = binds.get(&skin.inverse_bindposes);
                    let carries = |n: usize| {
                        let own = own.and_then(|own| own.get(n)).copied()?;
                        Some(rig.binds[on[n].0 as usize].inverse() * own)
                    };
                    let bound: Vec<Mat4> = (0..on.len())
                        .map(|n| {
                            let same = on.iter().position(|other| *other == (on[n].0, true));
                            let same = if on[n].1 { Some(n) } else { same };
                            same.and_then(carries).unwrap_or(Mat4::IDENTITY)
                        })
                        .collect();
                    let order: Vec<u16> = on.into_iter().map(|(bone, _)| bone).collect();
                    (None, order, bound)
                }
                // A part with no skin hangs on the nearest bone above it.
                None => {
                    let above = parents
                        .iter_ancestors(entity)
                        .find_map(|above| Some((bone(above)?, above)));
                    let Some((bone, above)) = above else {
                        continue;
                    };
                    let (Ok(part_at), Ok(bone_at)) = (places.get(entity), places.get(above)) else {
                        continue;
                    };
                    let hung = bone_at.to_matrix().inverse() * part_at.to_matrix();
                    let into = rig.binds[bone as usize].inverse() * hung;
                    (Some((bone, into)), Vec::new(), Vec::new())
                }
            };
            let Some(mut made) = part(mesh, rigid, &order, &bound) else {
                continue;
            };
            if corners(&made) / 3 > THINNED_PAST {
                // Hair's cards thinned as a body is leave it bald.
                let cell = match stuff {
                    Stuff::Hair => THINNED_TO * 0.4,
                    _ => THINNED_TO,
                };
                made = thinned(&made, cell);
            }
            let has: Vec<_> = made.attributes().map(|(a, _)| a.id).collect();
            let cloth = match stuff {
                Stuff::Cloth(cloth, _) => Stuff::Cloth(cloth, crate::items::gear::Slot::Torso),
                stuff => stuff,
            };
            let key = (cloth, base.base_color_texture.as_ref().map(|t| t.id()), has);
            match alike.iter_mut().find(|alike| alike.key == key) {
                Some(alike) => alike.meshes.push(made),
                None => alike.push(Alike {
                    key,
                    base: base.clone(),
                    meshes: vec![made],
                }),
            }
        }
    }
    let mut parts: Parts = Vec::new();
    let mut whole: Vec<Mesh> = Vec::new();
    let mut triangles = 0;
    for alike in alike {
        let made = merged(&alike.meshes);
        triangles += corners(&made) / 3;
        whole.push(made.clone());
        let material = BakedMaterial {
            base: alike.base,
            extension: Bones {
                clips: dressing.rig.clips,
                bones: dressing.rig.texture.clone(),
                shades: Shades::of(alike.key.0, at),
            },
        };
        parts.push((meshes.add(made), materials.add(material)));
    }
    let shade = (
        meshes.add(thinned(&merged(&whole), SHADE_TO)),
        materials.add(BakedMaterial {
            base: StandardMaterial::default(),
            extension: Bones {
                clips: dressing.rig.clips,
                bones: dressing.rig.texture.clone(),
                shades: Shades::of(Stuff::Undyed, 0),
            },
        }),
    );
    info!(
        "baked: a look of {} parts and {triangles} triangles, {} to go",
        parts.len(),
        dressing.left.len()
    );
    commands.entity(figure).despawn();
    dressing.on = None;
    dressing.looks_done.push(Look { parts, shade });
    if dressing.left.is_empty() {
        commands.insert_resource(Baked {
            looks: std::mem::take(&mut dressing.looks_done),
            sequences: std::mem::take(&mut dressing.sequences),
            marks: std::mem::take(&mut dressing.marks),
        });
        commands.remove_resource::<Dressing>();
    }
}

/// An instance's tag (`baked.wesl`): its sequence in six bits, its speed in
/// four (0.5 to 2 in tenths), its tint in eight, and when it began in
/// fourteen, sixteenths of a second into the [`SPAN`].
fn tagged(clip: u32, speed: f32, began: f32, tint: u8) -> MeshTag {
    let pace = pace_of(speed);
    let since = (began.rem_euclid(SPAN) * 16.0) as u32 & 0x3fff;
    MeshTag::new((clip & 63) | (pace << 6) | ((tint as u32) << 10) | (since << 18))
}

fn pace_of(speed: f32) -> u32 {
    ((speed - 0.5) * 10.0).round().clamp(0.0, 15.0) as u32
}

/// How far apart two frames look: the hands and feet about the pelvis, and
/// the pelvis's height.
fn apart(a: &Marks, b: &Marks) -> f32 {
    let height = (a[0].y - b[0].y).powi(2);
    height
        + a.iter()
            .zip(b)
            .skip(1)
            .map(|(a, b)| a.distance_squared(*b))
            .sum::<f32>()
}

impl Baked {
    #[cfg(test)]
    pub(super) fn bare() -> Self {
        Self {
            looks: Vec::new(),
            sequences: HashMap::new(),
            marks: Vec::new(),
        }
    }

    pub fn clip(&self, name: &str) -> Option<Clip> {
        self.sequences.get(name).copied()
    }

    /// What one plays, and its shades: a sequence at a speed, begun at
    /// `began` (seconds, wrapped or not), tinted by `tint`.
    pub fn playing(&self, clip: Clip, speed: f32, began: f32, tint: u8) -> MeshTag {
        tagged(clip.at, speed, began, tint)
    }

    /// The speed a tag plays at, as it is kept.
    pub fn paced(speed: f32) -> f32 {
        0.5 + pace_of(speed) as f32 * 0.1
    }

    /// Seconds into `to`, within its first `within`, where it looks most as
    /// `from` does `secs` into it: where to take it up from. A sequence that
    /// turned the body is taken as turned back, as its figure will be.
    pub fn joined(&self, from: Clip, secs: f32, to: Clip, within: f32) -> f32 {
        let Some(here) = self.marks.get(from.row(secs) as usize) else {
            return 0.0;
        };
        let back = Quat::from_rotation_y(match from.loops {
            true => 0.0,
            false => -from.turned,
        });
        let mut here = *here;
        for mark in here.iter_mut().skip(1) {
            *mark = back * *mark;
        }
        let frames = ((within * to.rate).ceil() as u32).clamp(1, to.frames.max(1));
        (0..frames)
            .filter_map(|frame| {
                let there = self.marks.get((to.first + frame) as usize)?;
                Some((frame, apart(&here, there)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(0.0, |(frame, _)| frame as f32 / to.rate)
    }

    /// One of them under `parent` in the look and build given it, playing that:
    /// its body, its parts to be set playing something else, and last of
    /// them its shade. `shadowed` is whether that casts.
    pub fn body(
        &self,
        commands: &mut Commands,
        parent: Entity,
        (seed, build): (u32, Vec3),
        playing: &MeshTag,
        shadowed: bool,
    ) -> (Entity, Vec<Entity>) {
        let look = &self.looks[garb::which(seed)];
        let body = commands
            .spawn((
                Transform::from_scale(build),
                Visibility::Inherited,
                ChildOf(parent),
            ))
            .id();
        let mut parts = Vec::with_capacity(look.parts.len() + 1);
        for (mesh, material) in &look.parts {
            let part = commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                MeshTag::new(playing.value),
                VisibilityRange {
                    start_margin: 0.0..0.0,
                    end_margin: super::crowd::FADES,
                    use_aabb: false,
                },
                NotShadowCaster,
                ChildOf(body),
            ));
            parts.push(part.id());
        }
        let mut shade = commands.spawn((
            Mesh3d(look.shade.0.clone()),
            MeshMaterial3d(look.shade.1.clone()),
            MeshTag::new(playing.value),
            bevy::camera::visibility::RenderLayers::layer(SHADES),
            ChildOf(body),
        ));
        if !shadowed {
            shade.insert(NotShadowCaster);
        }
        parts.push(shade.id());
        (body, parts)
    }
}

/// The trial: rows of them before the player, each playing one of the
/// sequences in turn, the table's order.
fn stand(
    mut commands: Commands,
    time: Res<Time>,
    trial: Option<Res<Trial>>,
    baked: Option<Res<Baked>>,
    player: Query<&Transform, With<Player>>,
    mut stood: Local<bool>,
) {
    let (Some(trial), Some(baked), Ok(player)) = (trial, baked, player.single()) else {
        return;
    };
    if *stood || trial.0 == 0 || time.elapsed_secs() < 12.0 {
        return;
    }
    *stood = true;
    let mut table: Vec<(&String, &Clip)> = baked.sequences.iter().collect();
    table.sort_by_key(|(_, clip)| clip.at);
    let across = (trial.0 as f32).sqrt().ceil().max(1.0) as usize;
    let ahead = player.rotation * Vec3::NEG_Z;
    let aside = player.rotation * Vec3::X;
    for nth in 0..trial.0 {
        let (file, row) = (nth % across, nth / across);
        let at = player.translation
            + ahead * (BEFORE + row as f32 * APART)
            + aside * ((file as f32 - (across as f32 - 1.0) / 2.0) * APART);
        let (name, clip) = table[nth % table.len()];
        let began = time.elapsed_secs_wrapped() - nth as f32 * 0.37;
        let one = commands
            .spawn((
                Name::new(format!("baked: one of the crowd, {name}")),
                Transform::from_translation(at).with_rotation(player.rotation),
                Visibility::Inherited,
            ))
            .id();
        let tint = (nth as u32).wrapping_mul(0x9e37_79b1).to_le_bytes()[3];
        let playing = baked.playing(*clip, 1.0, began, tint);
        baked.body(
            &mut commands,
            one,
            (nth as u32, garb::build(nth as u32)),
            &playing,
            true,
        );
    }
    info!("baked: {} stood before the player", trial.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bones_kept_are_read_back_as_they_were_written() {
        let done: Vec<Laid> = (0..3)
            .map(|n| Laid {
                name: format!("sequence_{n}"),
                first: n * 2,
                frames: 2,
                rate: 15.0 * (n + 1) as f32,
                loops: n != 1,
            })
            .collect();
        let total = done.len() * 2;
        let kept = Kept {
            names: vec!["root".into(), "spine_01".into()],
            binds: vec![Mat4::IDENTITY, Mat4::from_translation(Vec3::Y)],
            done,
            rows: (0..total * 2 * 12).map(|n| n as f32 * 0.5).collect(),
        };
        let file = std::env::temp_dir().join(format!("rentearth-bones-{}.bin", std::process::id()));
        kept.write(&file);
        let back = Kept::read(&file).expect("what was written is read");
        let _ = std::fs::remove_file(&file);
        assert_eq!(back.names, kept.names);
        assert_eq!(back.binds, kept.binds);
        assert_eq!((back.done, back.rows), (kept.done, kept.rows));
        assert!(Kept::read(&file).is_none(), "nothing there, nothing read");
    }

    #[test]
    fn the_texture_weighs_what_its_rows_do() {
        let laid = |first, frames| Laid {
            name: String::new(),
            first,
            frames,
            rate: 30.0,
            loops: true,
        };
        let kept = Kept {
            names: vec!["root".into(), "spine_01".into()],
            binds: vec![Mat4::IDENTITY; 2],
            done: vec![laid(0, 3), laid(3, 5)],
            rows: vec![0.0; 8 * 2 * 12],
        };
        assert_eq!(kept.bytes(), kept.rows.len() * size_of::<f32>());
        assert_eq!(kept.bytes(), 2 * 3 * 8 * 16);
    }

    #[test]
    fn a_sequence_past_thirty_two_keeps_its_place_and_the_rest_theirs() {
        for clip in [16, 32, 48, 63] {
            let tag = tagged(clip, 2.0, 3599.9375, 255).value;
            assert_eq!(tag & 63, clip);
            assert_eq!((tag >> 6) & 15, 15);
            assert_eq!((tag >> 10) & 255, 255);
            assert_eq!(tag >> 18, 14_399);
        }
    }

    /// The tag's clock is the shader's, wrapped each hour, though the crowd's
    /// own goes on.
    #[test]
    fn a_start_past_the_hour_is_tagged_as_the_shader_counts_it() {
        assert_eq!(
            tagged(1, 1.0, 3700.5, 0).value,
            tagged(1, 1.0, 100.5, 0).value
        );
        assert_eq!(
            tagged(1, 1.0, -0.5, 0).value,
            tagged(1, 1.0, 3599.5, 0).value
        );
    }

    #[test]
    fn a_tag_holds_its_sequence_speed_shades_and_start() {
        let tag = tagged(45, 1.2, 1000.5, 0b10_110_011).value;
        assert_eq!(tag & 63, 45);
        assert_eq!((tag >> 6) & 15, 7);
        assert_eq!((tag >> 10) & 255, 0b10_110_011);
        assert_eq!(
            tag >> 18,
            1608,
            "a hundred seconds and a half into the span"
        );
    }

    #[test]
    fn a_bone_read_back_from_its_rows_is_the_matrix_laid() {
        let matrix =
            Mat4::from_rotation_translation(Quat::from_rotation_y(0.7), Vec3::new(0.3, 1.1, -0.4));
        let kept = Kept {
            names: vec!["pelvis".into()],
            binds: vec![Mat4::IDENTITY],
            done: vec![Laid {
                name: "idle".into(),
                first: 0,
                frames: 1,
                rate: 30.0,
                loops: true,
            }],
            rows: (0..3).flat_map(|r| matrix.row(r).to_array()).collect(),
        };
        assert!(kept.matrix(0, 0).unwrap().abs_diff_eq(matrix, 1e-6));
        let turned = turned(Some(Mat4::IDENTITY), kept.matrix(0, 0));
        assert!((turned - 0.7).abs() < 1e-5, "{turned}");
    }

    #[test]
    fn a_clip_picks_its_frame_as_the_shader_does() {
        let clip = Clip {
            at: 0,
            first: 100,
            frames: 30,
            rate: 15.0,
            loops: true,
            speed: 1.0,
            turned: 0.0,
            ends: Vec2::ZERO,
        };
        assert_eq!(clip.row(0.0), 100);
        assert_eq!(clip.row(1.0), 115);
        assert_eq!(clip.row(2.5), 108, "round again");
        let once = Clip {
            loops: false,
            ..clip
        };
        assert_eq!(once.row(9.0), 129, "held at its end");
        assert!((clip.length() - 2.0).abs() < 1e-6 && (clip.travel() - 2.0).abs() < 1e-6);
    }

    #[test]
    fn a_vertex_keeps_its_three_heaviest_bones_and_they_sum_to_one() {
        let (bones, weights) = heaviest([4, 9, 2, 7], [0.1, 0.5, 0.05, 0.35]);
        assert_eq!(&bones[..3], &[9.0, 7.0, 4.0]);
        let third = 1.0 - weights[0] - weights[1];
        assert!((weights[0] - 0.5 / 0.95).abs() < 1e-5 && third > 0.0);
        assert!((weights[0] + weights[1] + third - 1.0).abs() < 1e-6);
    }

    #[test]
    fn thinned_a_mesh_has_one_vertex_a_cell_and_no_closed_triangle() {
        // Two triangles side by side, the second's far corner a hair from
        // the first's: it closes up.
        let mesh = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [1.001, 0.001, 0.0],
            ],
        )
        .with_inserted_indices(bevy::mesh::Indices::U32(vec![0, 1, 2, 1, 3, 2]));
        let made = thinned(&mesh, 0.05);
        assert_eq!(made.count_vertices(), 3);
        assert_eq!(made.indices().map(|i| i.len()), Some(3));
    }

    #[test]
    fn a_part_on_one_bone_is_carried_into_its_frame_and_given_to_it() {
        let mesh = Mesh::from(Cuboid::new(1.0, 1.0, 1.0));
        let into = Mat4::from_translation(Vec3::new(0.0, 2.0, 0.0));
        let made = part(&mesh, Some((5, into)), &[], &[]).unwrap();
        let Some(VertexAttributeValues::Float32x3(places)) =
            made.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("no positions");
        };
        assert!(places.iter().all(|place| place[1] >= 1.5));
        let Some(VertexAttributeValues::Float32x4(bones)) = made.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("no bones");
        };
        assert!(bones.iter().all(|bone| bone[0] == 5.0));
    }
}
