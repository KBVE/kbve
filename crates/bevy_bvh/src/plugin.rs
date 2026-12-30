//! The trees kept up with the world: built on the async compute pool, and
//! swapped in on a later frame without waiting.

use std::sync::Arc;

use bevy::asset::{AssetEventSystems, RenderAssetUsages};
use bevy::ecs::entity::EntityHashMap;
use bevy::ecs::system::SystemParam;
use bevy::math::{Affine3A, Isometry3d};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};

use crate::mesh::{MeshTree, Triangles};
use crate::scene::{Placed, SceneHit, SceneTree, Shape};

/// Bytes of meshes copied in a frame before the rest wait for the next: a
/// tenth of a millisecond or so of copying.
const COPIED: usize = 1 << 20;

/// On a thing rays can strike, and what of it they meet, in its own space.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub enum Traced {
    /// The triangles of its `Mesh3d` as the mesh has them, so not for a
    /// skinned or morphed one.
    #[default]
    Mesh,
    /// All within `radius` of the line from `a` to `b`.
    Capsule {
        a: Vec3,
        b: Vec3,
        radius: f32,
    },
    Cuboid {
        min: Vec3,
        max: Vec3,
    },
}

pub struct BvhPlugin;

/// Where the trees are kept up, in `PostUpdate` once things stand where they
/// will be drawn.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BvhSystems;

impl Plugin for BvhPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MeshTrees>()
            .init_resource::<Scene>()
            .add_systems(
                PostUpdate,
                (note, meshes, scene)
                    .chain()
                    .in_set(BvhSystems)
                    .after(TransformSystems::Propagate)
                    .after(AssetEventSystems),
            );
    }
}

#[derive(Default)]
struct Grown {
    tree: Option<Arc<MeshTree>>,
    growing: Option<Task<Arc<MeshTree>>>,
    /// The mesh has changed since it was last copied.
    stale: bool,
    /// Its tree was given, and the mesh is not read for one.
    given: bool,
}

/// The tree of every mesh traced.
#[derive(Resource, Default)]
pub struct MeshTrees {
    all: HashMap<AssetId<Mesh>, Grown>,
    /// Those with something still to do.
    busy: HashSet<AssetId<Mesh>>,
    /// What the scene has yet to be told.
    news: Vec<(AssetId<Mesh>, Option<Arc<MeshTree>>)>,
}

impl MeshTrees {
    /// A tree built beforehand, for a mesh whose vertices are only on the GPU.
    pub fn insert(&mut self, mesh: AssetId<Mesh>, tree: MeshTree) {
        let tree = Arc::new(tree);
        self.busy.remove(&mesh);
        self.news.push((mesh, Some(tree.clone())));
        self.all.insert(
            mesh,
            Grown {
                tree: Some(tree),
                given: true,
                ..default()
            },
        );
    }

    pub fn get(&self, mesh: AssetId<Mesh>) -> Option<&Arc<MeshTree>> {
        self.all.get(&mesh)?.tree.as_ref()
    }

    /// Meshes still waiting for a tree, or for a newer one.
    pub fn waiting(&self) -> usize {
        self.busy.len()
    }

    /// Bytes of memory all of them hold.
    pub fn bytes(&self) -> usize {
        self.all
            .values()
            .filter_map(|grown| grown.tree.as_ref())
            .map(|tree| tree.bytes())
            .sum()
    }

    fn want(&mut self, mesh: AssetId<Mesh>) {
        self.all.entry(mesh).or_insert_with(|| {
            self.busy.insert(mesh);
            Grown {
                stale: true,
                ..default()
            }
        });
    }

    fn heard(&mut self, event: &AssetEvent<Mesh>) {
        match event {
            AssetEvent::Added { id } | AssetEvent::Modified { id } => {
                if let Some(grown) = self.all.get_mut(id).filter(|grown| !grown.given) {
                    grown.stale = true;
                    self.busy.insert(*id);
                }
            }
            AssetEvent::Unused { id } if self.all.remove(id).is_some() => {
                self.busy.remove(id);
                self.news.push((*id, None));
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy)]
enum Form {
    Mesh(AssetId<Mesh>),
    Own(Traced),
}

/// What has changed since the last build began.
#[derive(Default)]
struct Changes {
    /// Nothing for a thing that is gone.
    things: EntityHashMap<Option<(Form, Affine3A)>>,
    meshes: Vec<(AssetId<Mesh>, Option<Arc<MeshTree>>)>,
}

/// Everything the tree is built from. It goes with the build and comes back,
/// so the frame only ever copies what changed.
#[derive(Default)]
struct Stock {
    things: EntityHashMap<(Form, Affine3A)>,
    meshes: HashMap<AssetId<Mesh>, Arc<MeshTree>>,
}

impl Stock {
    fn take(&mut self, changes: Changes) {
        for (mesh, tree) in changes.meshes {
            match tree {
                Some(tree) => self.meshes.insert(mesh, tree),
                None => self.meshes.remove(&mesh),
            };
        }
        for (entity, thing) in changes.things {
            match thing {
                Some(thing) => self.things.insert(entity, thing),
                None => self.things.remove(&entity),
            };
        }
    }

    fn placed(&self) -> impl Iterator<Item = Placed> {
        self.things.iter().filter_map(|(entity, (form, at))| {
            let shape = match *form {
                Form::Mesh(mesh) => Shape::Mesh(self.meshes.get(&mesh)?.clone()),
                Form::Own(Traced::Capsule { a, b, radius }) => Shape::Capsule { a, b, radius },
                Form::Own(Traced::Cuboid { min, max }) => Shape::Cuboid { min, max },
                Form::Own(Traced::Mesh) => return None,
            };
            Some(Placed {
                entity: *entity,
                shape,
                at: *at,
            })
        })
    }
}

/// The last good tree over the traced things, and the next one on its way.
#[derive(Resource, Default)]
pub struct Scene {
    tree: Arc<SceneTree>,
    /// How the world has been moved since the tree was as things stood.
    moved: Isometry3d,
    /// The same of the one being built.
    moved_meanwhile: Isometry3d,
    stock: Stock,
    building: Option<Task<(Stock, Arc<SceneTree>)>>,
    /// Replaced, and let go of by the next build: freeing it takes a while.
    spent: Option<Arc<SceneTree>>,
    changes: Changes,
}

impl Scene {
    /// The whole world was moved, as by a floating origin: until a tree built
    /// since is in, rays are taken back by as much. Call it as the transforms
    /// are moved, with what moved them.
    pub fn carry(&mut self, by: Isometry3d) {
        self.moved = by * self.moved;
        self.moved_meanwhile = by * self.moved_meanwhile;
    }

    /// The tree as it is now. Its own frame lags the world's after a
    /// [`Self::carry`]; [`SceneRays`] allows for that.
    pub fn tree(&self) -> &Arc<SceneTree> {
        &self.tree
    }

    /// Whether every change noted so far is in the tree.
    pub fn settled(&self) -> bool {
        self.building.is_none() && self.changes.things.is_empty() && self.changes.meshes.is_empty()
    }

    /// The nearest thing within `reach` that `wanted` says yes to.
    pub fn cast(
        &self,
        ray: Ray3d,
        reach: f32,
        wanted: impl Fn(Entity) -> bool,
    ) -> Option<SceneHit> {
        let back = self.moved.inverse();
        let then = Ray3d {
            origin: (back * ray.origin),
            direction: back.rotation * ray.direction,
        };
        self.tree.cast(then, reach, wanted)
    }
}

/// Rays against the traced things, in place, over the last good tree. That
/// may be some frames old: a thing struck may have moved on or be gone.
#[derive(SystemParam)]
pub struct SceneRays<'w> {
    scene: Res<'w, Scene>,
}

impl SceneRays<'_> {
    /// The nearest thing within `reach`.
    pub fn cast(&self, ray: Ray3d, reach: f32) -> Option<SceneHit> {
        self.scene.cast(ray, reach, |_| true)
    }

    /// The nearest thing within `reach` that `wanted` says yes to; the ray
    /// goes through the others.
    pub fn cast_where(
        &self,
        ray: Ray3d,
        reach: f32,
        wanted: impl Fn(Entity) -> bool,
    ) -> Option<SceneHit> {
        self.scene.cast(ray, reach, wanted)
    }
}

type Standing<'a> = (Entity, &'a Traced, &'a GlobalTransform, Option<&'a Mesh3d>);
type Altered = Or<(Changed<Traced>, Changed<GlobalTransform>, Changed<Mesh3d>)>;

fn note(
    mut scene: ResMut<Scene>,
    mut trees: ResMut<MeshTrees>,
    altered: Query<Standing, Altered>,
    meshed: Query<(), (With<Traced>, With<Mesh3d>)>,
    traced: Query<&Traced>,
    (mut untraced, mut unmeshed): (RemovedComponents<Traced>, RemovedComponents<Mesh3d>),
) {
    let things = &mut scene.bypass_change_detection().changes.things;
    for entity in untraced.read() {
        if !traced.contains(entity) {
            things.insert(entity, None);
        }
    }
    for entity in unmeshed.read() {
        if traced.get(entity).is_ok_and(|it| *it == Traced::Mesh) && !meshed.contains(entity) {
            things.insert(entity, None);
        }
    }
    for (entity, traced, at, mesh) in &altered {
        let form = match (traced, mesh) {
            (Traced::Mesh, Some(mesh)) => {
                trees.want(mesh.id());
                Some(Form::Mesh(mesh.id()))
            }
            (Traced::Mesh, None) => None,
            (own, _) => Some(Form::Own(*own)),
        };
        things.insert(entity, form.map(|form| (form, at.affine())));
    }
}

fn meshes(
    mut trees: ResMut<MeshTrees>,
    mut scene: ResMut<Scene>,
    assets: Res<Assets<Mesh>>,
    mut events: MessageReader<AssetEvent<Mesh>>,
) {
    for event in events.read() {
        trees.heard(event);
    }
    let MeshTrees { all, busy, news } = &mut *trees;
    let mut copied = 0;
    busy.retain(|id| {
        let Some(grown) = all.get_mut(id) else {
            return false;
        };
        if let Some(tree) = grown.growing.as_mut().and_then(check_ready) {
            grown.growing = None;
            news.push((*id, Some(tree.clone())));
            grown.tree = Some(tree);
        }
        // One under way is let finish, or a mesh changed every frame would
        // never have a tree.
        if !grown.stale || grown.growing.is_some() {
            return grown.growing.is_some();
        }
        let Some(mesh) = assets.get(*id) else {
            return true;
        };
        // One bound for the render world only is not here to copy next frame.
        if copied >= COPIED && mesh.asset_usage.contains(RenderAssetUsages::MAIN_WORLD) {
            return true;
        }
        grown.stale = false;
        match Triangles::of(mesh) {
            Ok(triangles) => {
                copied += triangles.bytes();
                let grow = async move { Arc::new(MeshTree::from(&triangles)) };
                grown.growing = Some(AsyncComputeTaskPool::get().spawn(grow));
                true
            }
            Err(why) => {
                if grown.tree.is_none() {
                    warn!("mesh {id} cannot be traced: {why}");
                }
                false
            }
        }
    });
    if !news.is_empty() {
        scene.changes.meshes.append(news);
    }
}

fn scene(mut scene: ResMut<Scene>) {
    let scene = scene.bypass_change_detection();
    if let Some((stock, tree)) = scene.building.as_mut().and_then(check_ready) {
        scene.building = None;
        scene.stock = stock;
        scene.spent = Some(std::mem::replace(&mut scene.tree, tree));
        scene.moved = scene.moved_meanwhile;
    }
    if !scene.settled() && scene.building.is_none() {
        let mut stock = std::mem::take(&mut scene.stock);
        let changes = std::mem::take(&mut scene.changes);
        let spent = scene.spent.take();
        scene.moved_meanwhile = Isometry3d::IDENTITY;
        scene.building = Some(AsyncComputeTaskPool::get().spawn(async move {
            drop(spent);
            stock.take(changes);
            let tree = Arc::new(SceneTree::new(stock.placed()));
            (stock, tree)
        }));
    }
}
