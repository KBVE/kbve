//! The scene's meshes: every placement drawn, and made solid where it should
//! be, by what its tags and flags say.
//!
//! A placement is drawn from its piece's meshlet meshes when the `meshlets`
//! feature is on and the piece is opaque (scaled back up by what
//! `city_meshlets` built it smaller by), else as its glTF scene, full detail
//! near and each coarser LOD over its own band of distance. It is solid as
//! `bin/city_collision` made its piece (`collision.json`): boxes and hulls at
//! once, triangles once their glTF loads; without that file, on its full
//! triangles.
//!
//! What the level holds is all spawned; what a placement's tags ask is
//! policy, set here:
//! - `backdrop`: the level's painted skyline for Unreal's fixed camera,
//!   towers kilometres tall standing off in the sea. Kept, hidden
//!   ([`DRAW_BACKDROP`]), never solid and casting no shadow.
//! - `grass`: the foliage's tufts. Drawn ([`DRAW_GRASS`]), never solid,
//!   casting no shadow.

use std::collections::HashMap;

use avian3d::prelude::{Collider, CollisionLayers, LayerMask, Position, RigidBody, Rotation};
use bevy::camera::visibility::{NoCpuCulling, VisibilityClass, VisibilityRange};
use bevy::gltf::{Gltf, GltfMesh};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::world::anchor::{Carried, Rebased};
use bevy::world_serialization::WorldInstanceReady;
use serde::Deserialize;

use super::{Placement, SceneData};
use crate::places::solid::Layer;

/// Whether the level's backdrop is drawn: off, as in an open world its
/// towers stand kilometres tall in the sea. Its entities are there either way.
pub const DRAW_BACKDROP: bool = false;
/// Whether the foliage's grass is drawn.
pub const DRAW_GRASS: bool = true;

/// A piece of the catalog: its glTF, LODs and meshlet meshes.
#[derive(Deserialize)]
pub struct PieceFile {
    pub gltf: String,
    #[serde(default)]
    pub opaque: bool,
    #[serde(default)]
    pub meshlets: Vec<MeshletFile>,
    /// Its coarser LODs, nearest first: each drawn from its `from` metres
    /// off to the next one's, the full detail nearer than the first.
    #[serde(default)]
    pub lods: Vec<LodFile>,
    /// How far it reaches from its origin, metres: its bounds' farthest
    /// corner. A LOD hands over at its `from` plus this (times the
    /// placement's scale), as Bevy measures from the origin.
    #[serde(default)]
    pub reach: f32,
    /// Whether a material of its glTF is drawn from both sides, as a meshlet
    /// mesh's cannot be.
    #[cfg(feature = "meshlets")]
    #[serde(skip)]
    pub sheer: bool,
}

#[derive(Deserialize, Clone)]
pub struct LodFile {
    pub gltf: String,
    pub from: f32,
}

#[derive(Deserialize)]
#[cfg_attr(not(feature = "meshlets"), allow(dead_code))]
pub struct MeshletFile {
    pub file: String,
    pub material: Option<usize>,
    #[serde(default = "one")]
    pub scale: f32,
}

fn one() -> f32 {
    1.0
}

/// Of a switch distance, the share either side of it over which one LOD
/// fades into the next.
const LOD_FADE: f32 = 0.05;

/// The distances at which each of a piece's levels is drawn: the full
/// detail first, then each LOD in turn, the last out to any distance; none
/// for a level whose band is empty (two LODs the bake gave one distance:
/// drawn, it was only ever dithered in and out at once with its
/// neighbours).
///
/// Bevy measures a range from the placement's origin, and a building's
/// origin can lie hundreds of metres from its nearest wall: handed over at
/// its bare `from`, a 570 m module crossfaded, its whole bulk dithered
/// pixel by pixel, while a ship flew 60 m off it, and moving, TAA could not
/// smooth the dither away. Each hand-over is at `from` plus `reach`, so no
/// part of the piece is nearer than `from` when it happens.
pub fn lod_ranges(lods: &[LodFile], reach: f32) -> Vec<Option<VisibilityRange>> {
    let mut edges: Vec<f32> = Vec::with_capacity(lods.len());
    for lod in lods {
        let at = lod.from + reach;
        edges.push(edges.last().map_or(at, |&last: &f32| at.max(last)));
    }
    let fade = |at: f32| at * (1.0 - LOD_FADE)..at * (1.0 + LOD_FADE);
    (0..=edges.len())
        .map(|level| {
            let start = match level {
                0 => 0.0,
                n => edges[n - 1],
            };
            let end = edges.get(level).copied().unwrap_or(f32::MAX);
            (level == 0 || end > start).then(|| VisibilityRange {
                start_margin: match level {
                    0 => 0.0..0.0,
                    _ => fade(start),
                },
                end_margin: match edges.get(level) {
                    Some(&at) => fade(at),
                    None => f32::MAX..f32::MAX,
                },
                use_aabb: false,
            })
        })
        .collect()
}

/// A piece's collision, as `bin/city_collision` made it (`collision.json`).
#[derive(Deserialize)]
pub struct CollisionFile {
    pub kind: String,
    #[serde(rename = "box")]
    pub cuboid: Option<[f32; 6]>,
    #[serde(default)]
    pub hulls: Vec<Vec<f32>>,
    pub trimesh: Option<String>,
}

/// What a piece collides as, from its collision file: shapes made now, a
/// glTF whose triangles are to be loaded, or nothing.
pub enum Solid {
    Shapes(Vec<Collider>),
    Triangles(String),
    Nothing,
}

impl CollisionFile {
    pub(crate) fn hulls(&self, sign: Vec3) -> Vec<Collider> {
        self.hulls
            .iter()
            .filter_map(|flat| {
                let points: Vec<Vec3> = flat
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|p| Vec3::from_array(*p) * sign)
                    .collect();
                Collider::convex_hull(&points)
            })
            .collect()
    }

    pub fn solid(&self) -> Solid {
        self.solid_as(Vec3::ONE)
    }

    /// Its shapes turned over along each axis `sign` is negative on: avian
    /// scales a hull by a negative factor without turning it over, so a
    /// mirrored placement takes these and its scale unsigned.
    pub fn solid_as(&self, sign: Vec3) -> Solid {
        match self.kind.as_str() {
            "none" => Solid::Nothing,
            "box" => match self.cuboid {
                Some([cx, cy, cz, hx, hy, hz]) => Solid::Shapes(vec![Collider::compound(vec![(
                    Position(Vec3::new(cx, cy, cz) * sign),
                    Rotation::default(),
                    Collider::cuboid(hx * 2.0, hy * 2.0, hz * 2.0),
                )])]),
                None => Solid::Nothing,
            },
            // One collider, its hulls together: each on its own was a body of
            // its own, twenty thousand of them.
            "hulls" => {
                let hulls: Vec<_> = self
                    .hulls(sign)
                    .into_iter()
                    .map(|hull| (Position::default(), Rotation::default(), hull))
                    .collect();
                match hulls.is_empty() {
                    true => Solid::Nothing,
                    false => Solid::Shapes(vec![Collider::compound(hulls)]),
                }
            }
            _ => match &self.trimesh {
                Some(file) => Solid::Triangles(file.clone()),
                None => Solid::Nothing,
            },
        }
    }
}

/// How the scene's colliders come along: pieces to make solid from their
/// triangles, out of how many there were. The city waits on this.
#[derive(Resource, Debug, Default)]
pub struct Solidity {
    pub total: usize,
    unsolid: Vec<Unsolid>,
}

impl Carried for Solidity {
    fn carry(&mut self, by: &Rebased) {
        for piece in &mut self.unsolid {
            piece.frame.carry(by);
        }
    }
}

impl Solidity {
    /// Pieces still waiting on their triangles.
    pub fn left(&self) -> usize {
        self.unsolid.len()
    }

    /// A placement made solid some other way: not to be made so here.
    pub fn forget(&mut self, placed: Entity) {
        for piece in &mut self.unsolid {
            piece.at.retain(|(_, entity)| *entity != placed);
        }
        self.unsolid.retain(|piece| !piece.at.is_empty());
    }
}

/// A piece whose colliders wait on its glTF loading, in its scene's frame.
#[derive(Debug)]
struct Unsolid {
    gltf: Handle<Gltf>,
    at: Vec<(Transform, Entity)>,
    frame: Transform,
}

/// What a placement is to the game, by its tags.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    City,
    Backdrop,
    Grass,
}

impl Placement {
    pub fn role(&self) -> Role {
        if self.tags.iter().any(|t| t == "backdrop") {
            Role::Backdrop
        } else if self.tags.iter().any(|t| t == "grass") {
            Role::Grass
        } else {
            Role::City
        }
    }
}

/// A placed piece's entity: which piece and what it is, so a system can
/// find, say, every placement of the backdrop.
#[derive(Component, Debug)]
pub struct Placed {
    pub piece: String,
    pub role: Role,
}

/// Every placement drawn and made solid, under `root`, which stands at
/// `frame` in the world.
pub fn spawn(
    commands: &mut Commands,
    assets: &AssetServer,
    data: &SceneData,
    root: Entity,
    frame: Transform,
) {
    let folder = &data.folder;
    let mut by_piece: HashMap<&str, Vec<(usize, &Placement)>> = HashMap::new();
    for (index, placement) in data.placements.iter().enumerate() {
        by_piece
            .entry(placement.piece.as_str())
            .or_default()
            .push((index, placement));
    }
    // Each placement's entity, by index, for what rests on what.
    let mut made: HashMap<usize, Entity> = HashMap::new();
    // The gates that lead somewhere: a shell in their way is carved.
    let leading: Vec<&Placement> = data
        .placements
        .iter()
        .filter(|gate| gate.role() == Role::City && super::gate::is(&gate.piece))
        .filter(|gate| super::carve::leads(gate, &data.placements))
        .collect();
    let (mut drawn, mut shaped, mut hidden) = (0, 0, 0);
    // Counted only where meshlets are drawn.
    #[cfg_attr(not(feature = "meshlets"), allow(unused_mut))]
    let mut meshlets = 0;
    let mut unsolid = Vec::new();
    let mut tufts = Vec::new();
    let mut tuft = None;
    let mut pieces: Vec<_> = by_piece.into_iter().collect();
    pieces.sort_by_key(|(name, _)| *name);
    for (name, placements) in pieces {
        let Some(piece) = data.pieces.get(name) else {
            warn!("scene: {name} is placed but has no piece");
            continue;
        };
        let gltf_path = format!("{folder}/{}", piece.gltf);
        // The city's placements that collide, each with its entity: its
        // colliders point back at it ([`Part`]).
        let mut solid_at: Vec<(Transform, Entity)> = Vec::new();
        for &(index, placement) in &placements {
            let at = placement.at;
            let role = placement.role();
            // Grass is drawn by blades where its tufts were (`grass`).
            if role == Role::Grass {
                tufts.push(at.translation);
                tuft.get_or_insert_with(|| gltf_path.clone());
                continue;
            }
            let shown = placement.visible
                && match role {
                    Role::City => true,
                    Role::Backdrop => DRAW_BACKDROP,
                    Role::Grass => DRAW_GRASS,
                };
            let shadowless = role != Role::City || !placement.shadow;
            let visibility = match shown {
                true => Visibility::Inherited,
                false => Visibility::Hidden,
            };
            drawn += 1;
            hidden += usize::from(!shown);
            let mark = Placed {
                piece: name.to_string(),
                role,
            };
            // A gate is drawn and made solid by its own parts.
            if role == Role::City && super::gate::is(name) {
                let leads = super::carve::leads(placement, &data.placements);
                let gate = super::gate::Gate::of(assets, gltf_path.clone(), leads);
                made.insert(
                    index,
                    commands
                        .spawn((mark, gate, at, visibility, ChildOf(root)))
                        .id(),
                );
                continue;
            }
            let holes = super::carve::holes(placement, piece.reach, &leading);
            let hall = walked_into(name, data.collision.as_ref());
            #[cfg(feature = "meshlets")]
            if shown
                && piece.opaque
                && !piece.meshlets.is_empty()
                && !mirrored(&at)
                && !hall
                && !(role == Role::City && !holes.is_empty())
                && !piece.sheer
            {
                let parent = commands.spawn((mark, at, visibility, ChildOf(root))).id();
                made.insert(index, parent);
                if role == Role::City && placement.collides {
                    solid_at.push((at, parent));
                }
                for meshlet in &piece.meshlets {
                    // The glTF's own material, as the StandardMaterial bevy made
                    // of it beside the GltfMaterial (`MaterialN/std`).
                    let material: Handle<StandardMaterial> =
                        meshlet.material.map_or_else(Handle::default, |index| {
                            assets.load(format!("{gltf_path}#Material{index}/std"))
                        });
                    let mut mesh = commands.spawn((
                        bevy::pbr::experimental::meshlet::MeshletMesh3d(
                            assets.load(format!("{folder}/{}", meshlet.file)),
                        ),
                        MeshMaterial3d(material.clone()),
                        Own(material),
                        Transform::from_scale(Vec3::splat(meshlet.scale)),
                        ChildOf(parent),
                    ));
                    if shadowless {
                        mesh.insert(NotShadowCaster);
                    }
                    if let Some(index) = meshlet.material {
                        mesh.insert(Unnamed {
                            gltf: assets.load(gltf_path.clone()),
                            index,
                        });
                    }
                }
                meshlets += 1;
                continue;
            }
            #[cfg(not(feature = "meshlets"))]
            let _ = (piece.opaque, &piece.meshlets, mirrored(&at));
            // The full detail, then each coarser LOD, each drawn only over
            // its own band of distance.
            let parent = commands
                .spawn((mark, at, visibility, NoCpuCulling, ChildOf(root)))
                .id();
            made.insert(index, parent);
            if role == Role::City && placement.collides {
                solid_at.push((at, parent));
            }
            if role == Role::City && !holes.is_empty() {
                let carving = super::carve::Carving::of(assets, gltf_path.clone(), holes);
                commands.entity(parent).insert(carving);
            }
            let levels = std::iter::once(gltf_path.clone()).chain(
                piece
                    .lods
                    .iter()
                    .map(|lod| format!("{folder}/{}", lod.gltf)),
            );
            let scale = at.scale.abs().max_element();
            for (level, range) in levels.zip(lod_ranges(&piece.lods, piece.reach * scale)) {
                // A level with no band of its own is never drawn.
                let Some(range) = range else {
                    continue;
                };
                commands
                    .spawn((
                        WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(level))),
                        Transform::IDENTITY,
                        NoCpuCulling,
                        ChildOf(parent),
                        Dressing {
                            range: (!piece.lods.is_empty()).then_some(range),
                            shadowless,
                            hall,
                        },
                    ))
                    .observe(dress);
            }
        }
        // Solid: the city's placements that collide, as the piece's
        // collision says; never the backdrop or the grass. Under no parent:
        // avian walks every tree with a collider in it each step, and the
        // scene's root has every placement under it.
        if solid_at.is_empty() {
            continue;
        }
        let file = data.collision.as_ref().and_then(|c| c.get(name));
        let solid = match file {
            Some(file) => file.solid(),
            None => Solid::Triangles(piece.gltf.clone()),
        };
        match solid {
            Solid::Nothing => {}
            Solid::Shapes(shapes) => {
                shaped += 1;
                let mut turned: Vec<(Vec3, Vec<Collider>)> = Vec::new();
                for (at, placed) in &solid_at {
                    let sign = at.scale.signum();
                    let shapes = match (sign == Vec3::ONE, file) {
                        (false, Some(file)) => {
                            let i = match turned.iter().position(|(s, _)| *s == sign) {
                                Some(i) => i,
                                None => {
                                    let made = match file.solid_as(sign) {
                                        Solid::Shapes(made) => made,
                                        _ => Vec::new(),
                                    };
                                    turned.push((sign, made));
                                    turned.len() - 1
                                }
                            };
                            &turned[i].1
                        }
                        _ => &shapes,
                    };
                    let at = Transform {
                        scale: at.scale.abs(),
                        ..*at
                    };
                    for shape in shapes {
                        commands.spawn((
                            RigidBody::Static,
                            shape.clone(),
                            CollisionLayers::new(Layer::Prop, LayerMask::ALL),
                            frame.mul_transform(at),
                            Part(*placed),
                        ));
                    }
                }
            }
            Solid::Triangles(file) => unsolid.push(Unsolid {
                gltf: assets.load(format!("{folder}/{file}")),
                at: solid_at,
                frame,
            }),
        }
    }
    let (mut surfaces, mut resting) = (0, 0);
    for (index, &entity) in &made {
        if super::surface::Surface::is(&data.placements[*index].piece) {
            commands.entity(entity).insert(super::surface::Surface);
            surfaces += 1;
        }
        if let Some(rest) = data.rests.get(*index).copied().flatten()
            && let Some(&on) = made.get(&rest.on)
        {
            commands.entity(entity).insert(super::surface::RestsOn {
                on,
                spot: rest.spot,
            });
            resting += 1;
        }
    }
    info!("scene: {resting} pieces rest on {surfaces} surfaces");
    info!(
        "scene: {drawn} placed ({hidden} hidden by policy), {meshlets} as meshlet meshes, \
         {shaped} pieces solid as shapes, {} to make solid from triangles",
        unsolid.len()
    );
    commands.queue(move |world: &mut World| {
        let mut solidity = world.get_resource_or_init::<Solidity>();
        solidity.total += unsolid.len();
        solidity.unsolid.extend(unsolid);
    });
    if DRAW_GRASS && !tufts.is_empty() {
        commands.insert_resource(super::grass::Cover::of(&tufts, root).drawn_from(tuft));
    }
}

/// A collider's placement: what a ray that hits it has found.
#[derive(Component, Debug, Clone, Copy)]
pub struct Part(pub Entity);

/// Each waiting piece's colliders, once its glTF is in: a trimesh a
/// primitive, built once and shared by every placement.
pub fn solidify(
    mut commands: Commands,
    solidity: Option<ResMut<Solidity>>,
    gltfs: Res<Assets<Gltf>>,
    gltf_meshes: Res<Assets<GltfMesh>>,
    meshes: Res<Assets<Mesh>>,
) {
    let Some(mut solidity) = solidity else {
        return;
    };
    if solidity.unsolid.is_empty() {
        return;
    }
    solidity.unsolid.retain(|piece| {
        let Some(gltf) = gltfs.get(&piece.gltf) else {
            return true;
        };
        let mut shapes = Vec::new();
        for handle in &gltf.meshes {
            let Some(gltf_mesh) = gltf_meshes.get(handle) else {
                return true;
            };
            for primitive in &gltf_mesh.primitives {
                let Some(mesh) = meshes.get(&primitive.mesh) else {
                    return true;
                };
                shapes.extend(Collider::trimesh_from_mesh(mesh));
            }
        }
        for (at, placed) in &piece.at {
            for shape in &shapes {
                commands.spawn((
                    RigidBody::Static,
                    shape.clone(),
                    CollisionLayers::new(Layer::Prop, LayerMask::ALL),
                    piece.frame.mul_transform(*at),
                    Part(*placed),
                ));
            }
        }
        false
    });
    if solidity.unsolid.is_empty() {
        info!("scene: solid");
    }
}

/// Pieces drawn as meshlets whose mesh or material is still loading: the
/// loading screen waits on them, as no collider does.
#[derive(Resource, Default)]
pub struct Undrawn(pub usize);

/// A meshlet piece's part's own material, kept when its wall is lit: its
/// textures are what there is to wait for.
#[cfg(feature = "meshlets")]
#[derive(Component)]
pub struct Own(Handle<StandardMaterial>);

/// A meshlet piece's part whose material is yet to be named as its glTF
/// names it, which is what the city's lit walls are known by.
#[cfg(feature = "meshlets")]
#[derive(Component)]
pub struct Unnamed {
    gltf: Handle<Gltf>,
    index: usize,
}

#[cfg(feature = "meshlets")]
pub fn name_meshlets(
    mut commands: Commands,
    gltfs: Res<Assets<Gltf>>,
    unnamed: Query<(Entity, &Unnamed)>,
) {
    for (part, of) in &unnamed {
        let Some(gltf) = gltfs.get(&of.gltf) else {
            continue;
        };
        let mut part = commands.entity(part);
        part.try_remove::<Unnamed>();
        let named = gltf.materials.get(of.index).and_then(|made| {
            let (name, _) = gltf.named_materials.iter().find(|(_, m)| *m == made)?;
            Some(name.to_string())
        });
        if let Some(name) = named {
            part.try_insert(bevy::gltf::GltfMaterialName(name));
        }
    }
}

#[cfg(feature = "meshlets")]
#[allow(clippy::type_complexity)]
pub fn await_meshlets(
    assets: Res<AssetServer>,
    pieces: Query<(&bevy::pbr::experimental::meshlet::MeshletMesh3d, &Own)>,
    mut undrawn: ResMut<Undrawn>,
) {
    use bevy::asset::UntypedAssetId;
    let loading = |id: UntypedAssetId| {
        assets.is_managed(id)
            && !assets.is_loaded_with_dependencies(id)
            && !assets
                .get_recursive_dependency_load_state(id)
                .is_some_and(|state| state.is_failed())
    };
    undrawn.0 = pieces
        .iter()
        .filter(|(mesh, own)| loading(mesh.id().into()) || loading(own.0.id().into()))
        .count();
}

/// Whether a placement mirrors its piece: drawn the standard way, as a
/// meshlet mesh's clusters have one winding.
pub fn mirrored(at: &Transform) -> bool {
    at.scale.x * at.scale.y * at.scale.z < 0.0
}

/// A mirrored mesh's triangles wind the other way on screen, and bevy culls
/// by winding: drawn with its material's front faces culled, not its backs.
#[allow(clippy::type_complexity)]
pub fn turn_mirrored(
    mut meshes: ParamSet<(
        Query<Entity, Changed<MeshMaterial3d<StandardMaterial>>>,
        Query<(&GlobalTransform, &mut MeshMaterial3d<StandardMaterial>)>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut turned: Local<HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>>,
    mut waiting: Local<Vec<Entity>>,
) {
    waiting.extend(meshes.p0().iter());
    let mut meshes = meshes.p1();
    waiting.retain(|&entity| {
        let Ok((at, mut material)) = meshes.get_mut(entity) else {
            return false;
        };
        if at.affine().matrix3.determinant() >= 0.0
            || turned.values().any(|done| done.id() == material.0.id())
        {
            return false;
        }
        if let Some(done) = turned.get(&material.0.id()) {
            material.0 = done.clone();
            return false;
        }
        let Some(own) = materials.get(&material.0) else {
            return true;
        };
        // Drawn from both sides already, it needs no turning.
        if own.cull_mode.is_none() {
            return false;
        }
        let mut flipped = own.clone();
        flipped.cull_mode = flipped
            .cull_mode
            .map(|_| bevy::render::render_resource::Face::Front);
        let done = materials.add(flipped);
        turned.insert(material.0.id(), done.clone());
        material.0 = done;
        false
    });
}

/// Whether a glTF has a material drawn from both sides.
#[cfg(feature = "meshlets")]
pub fn sheer(path: &std::path::Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| {
        text.split("\"doubleSided\"").skip(1).any(|rest| {
            rest.trim_start()
                .strip_prefix(':')
                .is_some_and(|value| value.trim_start().starts_with("true"))
        })
    })
}

/// Whether a piece's file is the glTF itself rather than the LFS pointer a
/// clone holds until `git lfs pull` fetches it.
pub fn fetched(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 24];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .is_ok_and(|()| !head.starts_with(b"version https://git-lfs"))
}

/// What a placed piece's meshes are given once its scene is in: the band of
/// distance its LOD is drawn over, whether it casts a shadow, and whether it
/// is a hall walked into, drawn from both sides.
#[derive(Component)]
struct Dressing {
    range: Option<VisibilityRange>,
    shadowless: bool,
    hall: bool,
}

/// A building solid by its triangles, so one may walk into it: its walls
/// face out, and from inside were not drawn while their colliders stood.
fn walked_into(name: &str, collision: Option<&HashMap<String, CollisionFile>>) -> bool {
    name.starts_with("city_buildings__")
        && collision
            .and_then(|c| c.get(name))
            .is_none_or(|file| file.kind == "trimesh")
}

fn dress(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    dressing: Query<&Dressing>,
    children: Query<&Children>,
    meshes: Query<Option<&MeshMaterial3d<StandardMaterial>>, With<Mesh3d>>,
    drawn: Query<(), With<VisibilityClass>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Ok(dressing) = dressing.get(ready.entity) else {
        return;
    };
    for part in children.iter_descendants(ready.entity) {
        let Ok(material) = meshes.get(part) else {
            // Nothing to see of it, so nothing to look for in every view.
            if !drawn.contains(part) {
                commands.entity(part).insert(NoCpuCulling);
            }
            continue;
        };
        if dressing.hall
            && let Some(mut own) = material.and_then(|m| materials.get_mut(&m.0))
            && own.cull_mode.is_some()
        {
            own.cull_mode = None;
            own.double_sided = true;
        }
        let mut mesh = commands.entity(part);
        if let Some(range) = &dressing.range {
            mesh.insert(range.clone());
        }
        if dressing.shadowless {
            mesh.insert(NotShadowCaster);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::city_frame;
    use avian3d::prelude::SimpleCollider;
    use bevy::math::DVec3;

    use super::*;

    /// Where a ray first strikes a hull's triangles.
    fn strikes(hull: &Collider, from: Vec3, way: Vec3) -> Option<f64> {
        let (points, faces) = hull.shape_scaled().as_convex_polyhedron()?.to_trimesh();
        let (from, way) = (from.as_dvec3(), way.as_dvec3());
        faces
            .iter()
            .filter_map(|face| {
                let [a, b, c] = face.map(|i| {
                    let p = points[i as usize];
                    DVec3::new(p.x.into(), p.y.into(), p.z.into())
                });
                let (ab, ac, off) = (b - a, c - a, from - a);
                let p = way.cross(ac);
                let det = ab.dot(p);
                if det.abs() < 1e-14 {
                    return None;
                }
                let q = off.cross(ab);
                let (u, v, far) = (off.dot(p) / det, way.dot(q) / det, ac.dot(q) / det);
                (u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9 && far >= 0.0).then_some(far)
            })
            .reduce(f64::min)
    }

    /// A compound is as true to its hulls as they were apart, for the city's
    /// own pieces, stretched and mirrored as placed: a ray cast at a hull now
    /// and then meets an edge it passes by, and no oftener together.
    #[test]
    fn a_pieces_hulls_are_as_solid_together_as_apart() {
        let path = crate::assets_dir().join("city/mega_city/collision.json");
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let files: std::collections::BTreeMap<String, CollisionFile> =
            serde_json::from_str(&text).unwrap();
        let mut seed = 7u32;
        let mut chance = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32 * 2.0 - 1.0
        };
        let (mut rays, mut hits, mut wrong, mut wrong_apart) = (0, 0, 0, 0);
        for file in files.values().filter(|f| f.kind == "hulls") {
            let Solid::Shapes(together) = file.solid() else {
                continue;
            };
            assert_eq!(together.len(), 1);
            for scale in [Vec3::ONE, Vec3::new(-1.0, 1.3, 0.7)] {
                let sized = |c: &Collider| {
                    let mut c = c.clone();
                    c.set_scale(scale, 10);
                    c
                };
                let whole = sized(&together[0]);
                let hulls: Vec<Collider> = file.hulls(Vec3::ONE).iter().map(sized).collect();
                let bounds = whole.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
                let (mid, half) = (
                    (bounds.min + bounds.max) * 0.5,
                    (bounds.max - bounds.min) * 0.5,
                );
                for _ in 0..400 {
                    let aim = mid + half * Vec3::new(chance(), chance(), chance());
                    let away = Vec3::new(chance(), chance(), chance()).normalize_or(Vec3::Y);
                    let from = aim + away * (half.length() * 2.0 + 1.0);
                    let cast = |c: &Collider| {
                        c.cast_ray(Vec3::ZERO, Quat::IDENTITY, from, -away, 1e4, true)
                            .map(|(far, _)| f64::from(far))
                    };
                    let met = cast(&whole);
                    let apart = hulls.iter().filter_map(cast).reduce(f64::min);
                    let truly = hulls
                        .iter()
                        .filter_map(|hull| strikes(hull, from, -away))
                        .reduce(f64::min);
                    let near = f64::from(1e-2 * half.length().max(1.0));
                    let off = |met: Option<f64>| match (met, truly) {
                        (Some(a), Some(b)) => (a - b).abs() > near,
                        (a, b) => a.is_some() != b.is_some(),
                    };
                    rays += 1;
                    hits += usize::from(met.is_some());
                    wrong += usize::from(off(met));
                    wrong_apart += usize::from(off(apart));
                }
            }
        }
        assert!(hits > rays / 4, "{hits} of {rays}");
        assert!(wrong <= wrong_apart, "{wrong}, {wrong_apart} apart");
        assert!(wrong * 1000 < rays, "{wrong} of {rays}");
    }

    /// A mirrored placement is solid where it is drawn: inside each hull's
    /// middle, turned over as the piece is.
    #[test]
    fn a_mirrored_placement_is_solid_where_it_is_drawn() {
        let path = crate::assets_dir().join("ships/spaceship_kit/collision.json");
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let files: std::collections::BTreeMap<String, CollisionFile> =
            serde_json::from_str(&text).unwrap();
        let scale = Vec3::new(-1.0, 1.3, 0.7);
        let mut checked = 0;
        for file in files.values().filter(|f| f.kind == "hulls") {
            let Solid::Shapes(shapes) = file.solid_as(scale.signum()) else {
                continue;
            };
            let mut whole = shapes[0].clone();
            whole.set_scale(scale.abs(), 10);
            for flat in &file.hulls {
                let points = flat.as_chunks::<3>().0;
                let middle =
                    points.iter().map(|p| Vec3::from_array(*p)).sum::<Vec3>() / points.len() as f32;
                assert!(
                    whole.contains_point(Vec3::ZERO, Quat::IDENTITY, middle * scale),
                    "{middle}"
                );
                checked += 1;
            }
        }
        assert!(checked > 0);
    }

    /// A collider under no parent lies where one under the scene's root did.
    #[test]
    fn a_collider_lies_where_its_placement_does() {
        let root = city_frame();
        let at = Transform::from_xyz(12.0, 3.0, -40.0)
            .with_rotation(Quat::from_rotation_y(0.7))
            .with_scale(Vec3::new(-1.0, 1.3, 0.7));
        let under = GlobalTransform::from(root).mul_transform(at).affine();
        let alone = GlobalTransform::from(root.mul_transform(at)).affine();
        for p in [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z] {
            let apart = under.transform_point3(p) - alone.transform_point3(p);
            assert!(apart.length() < 1e-2, "{apart}");
        }
    }

    #[test]
    fn each_level_is_drawn_over_its_own_band_of_distance() {
        let lods = [140.0, 1_100.0, 6_300.0].map(|from| LodFile {
            gltf: String::new(),
            from,
        });
        let ranges: Vec<VisibilityRange> = lod_ranges(&lods, 0.0).into_iter().flatten().collect();
        assert_eq!(ranges.len(), 4);
        assert_eq!(ranges[0].start_margin, 0.0..0.0);
        assert!(ranges[0].end_margin.contains(&140.0));
        assert!(ranges[1].start_margin.contains(&140.0) && ranges[1].end_margin.contains(&1_100.0));
        assert_eq!(ranges[3].end_margin.end, f32::MAX);
        for pair in ranges.windows(2) {
            assert_eq!(pair[0].end_margin, pair[1].start_margin);
        }
        assert_eq!(lod_ranges(&[], 0.0).len(), 1);
    }

    #[test]
    fn a_hand_over_waits_until_all_of_the_piece_is_that_far_off() {
        let lods = [264.0].map(|from| LodFile {
            gltf: String::new(),
            from,
        });
        let ranges = lod_ranges(&lods, 285.0);
        let first = ranges[0].as_ref().expect("the full detail is drawn");
        assert!(first.end_margin.contains(&549.0));
    }

    #[test]
    fn levels_given_one_distance_are_not_drawn_but_the_last() {
        let lods = [21.7, 21.7, 21.7].map(|from| LodFile {
            gltf: String::new(),
            from,
        });
        let drawn: Vec<bool> = lod_ranges(&lods, 0.0).iter().map(Option::is_some).collect();
        assert_eq!(drawn, [true, false, false, true]);
    }

    #[test]
    fn an_lfs_pointer_is_not_a_fetched_piece() {
        let dir = std::env::temp_dir().join(format!("rentearth-scene-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp dir");
        let pointer = dir.join("pointer.gltf");
        let piece = dir.join("piece.gltf");
        std::fs::write(
            &pointer,
            "version https://git-lfs.github.com/spec/v1\noid sha256:00\n",
        )
        .expect("written");
        std::fs::write(&piece, r#"{"asset":{"version":"2.0"},"scenes":[]}"#).expect("written");
        assert!(!fetched(&pointer));
        assert!(fetched(&piece));
        assert!(!fetched(&dir.join("missing.gltf")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "meshlets")]
    #[test]
    fn a_gltf_with_a_two_sided_material_is_sheer() {
        let dir = std::env::temp_dir().join(format!("rentearth-sheer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp dir");
        let sided = dir.join("sided.gltf");
        let one = dir.join("one.gltf");
        std::fs::write(
            &sided,
            r#"{"materials":[{"name":"a"},{"doubleSided" : true}]}"#,
        )
        .expect("written");
        std::fs::write(&one, r#"{"materials":[{"doubleSided":false}]}"#).expect("written");
        assert!(sheer(&sided));
        assert!(!sheer(&one));
        assert!(!sheer(&dir.join("missing.gltf")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_negative_scale_mirrors_and_two_do_not() {
        let at = |s: [f32; 3]| Transform::from_scale(Vec3::from_array(s));
        assert!(mirrored(&at([-1.0, 1.0, 1.0])));
        assert!(!mirrored(&at([-1.0, -1.0, 1.0])));
        assert!(!mirrored(&at([1.0, 1.0, 1.0])));
    }

    #[test]
    fn a_placement_is_the_city_unless_its_tags_say_otherwise() {
        let with = |tags: &[&str]| Placement {
            piece: String::new(),
            at: Transform::IDENTITY,
            tags: tags.iter().map(|t| t.to_string()).collect(),
            visible: true,
            shadow: true,
            collides: true,
        };
        assert_eq!(with(&[]).role(), Role::City);
        assert_eq!(with(&["backdrop"]).role(), Role::Backdrop);
        assert_eq!(with(&["grass"]).role(), Role::Grass);
    }

    #[test]
    fn every_piece_placed_is_in_the_catalog_with_collision_that_builds() {
        let Some(data) = super::super::data() else {
            return; // not baked or not fetched: nothing to check
        };
        for placement in &data.placements {
            assert!(
                data.pieces.contains_key(&placement.piece),
                "{} has no piece",
                placement.piece
            );
        }
        let Some(collision) = data.collision.as_ref() else {
            return;
        };
        let dir = crate::assets_dir().join(&data.folder);
        for (name, piece) in &data.pieces {
            for meshlet in &piece.meshlets {
                assert!(meshlet.scale > 0.0, "{name}");
                assert!(
                    dir.join(&meshlet.file).exists(),
                    "{name}: {} missing",
                    meshlet.file
                );
            }
            let file = collision
                .get(name)
                .unwrap_or_else(|| panic!("{name} has no collision"));
            match file.solid() {
                Solid::Shapes(shapes) => {
                    assert_eq!(shapes.len(), 1, "{name}");
                    assert_eq!(
                        file.hulls(Vec3::ONE).len(),
                        file.hulls.len(),
                        "{name}: a hull did not build"
                    );
                }
                Solid::Triangles(trimesh) => {
                    assert!(dir.join(&trimesh).exists(), "{name}: {trimesh} missing");
                }
                Solid::Nothing => {
                    assert_eq!(file.kind, "none", "{name}: {} made nothing", file.kind)
                }
            }
        }
    }
}
