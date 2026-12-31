//! A navmesh of what is built, for ways between floors (`bevy_rerecast`,
//! `polyanya`).

use avian_rerecast::ColliderToTriMesh;
use avian3d::prelude::{Collider, CollisionLayers, Position, Rotation, SimpleCollider};
use bevy::prelude::*;

use crate::world::anchor::{Carried, CarryApp, Rebased};
use bevy::shape::Aabb3d;
use bevy_rerecast::prelude::*;
use bevy_rerecast::rerecast::TriMesh;

use crate::actors::figure::Figure;
use crate::actors::people::Player;
use crate::places::solid::{Layer, RADIUS, STEP};

/// Metres about the player the mesh is made of, across and up and down, and
/// metres they go before it is made again about them.
const ABOUT: Vec3 = Vec3::new(48.0, 16.0, 48.0);
const MOVED: f32 = 24.0;
/// Seconds a mesh is waited for before another is asked for.
const GIVEN_UP: f32 = 30.0;

pub struct DecksPlugin;

impl Plugin for DecksPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(NavmeshPlugins::default())
            .set_navmesh_backend(props)
            .init_resource::<Decks>()
            .carry_resource::<Decks>()
            .add_observer(charted)
            .add_systems(Update, (chart, turned));
    }
}

/// The mesh in use, the one asked for, where it was asked for about, and
/// seconds since.
#[derive(Resource, Default)]
pub struct Decks {
    mesh: Option<polyanya::Mesh>,
    asked: Option<Handle<Navmesh>>,
    about: Vec3,
    making: Option<f32>,
    /// A made mesh being turned into one to find ways over, off the frame.
    turning: crate::base::Offload<Option<polyanya::Mesh>>,
}

/// A mesh made about the old origin finds no ways in the new: asked again.
impl Carried for Decks {
    fn carry(&mut self, _: &Rebased) {
        self.mesh = None;
        self.asked = None;
        self.making = None;
        self.turning.cancel();
    }
}

impl Decks {
    /// What is built has changed.
    pub fn redo(&mut self) {
        self.about = Vec3::splat(f32::MAX);
    }

    /// The way from `from` to `to` over what is built, the places to go by in
    /// turn.
    pub fn route(&self, from: Vec3, to: Vec3) -> Option<Vec<Vec3>> {
        self.mesh.as_ref()?.path_3d(from, to)
    }
}

/// A prop's place and reach and, once it has been within a mesh's box, its
/// triangles, worked out again only when it has moved.
type Known = std::collections::HashMap<Entity, ((Position, Rotation), Vec3, Vec3, Option<TriMesh>)>;

/// The props within the box a mesh is asked for, as triangles.
fn props(
    settings: In<NavmeshSettings>,
    mut known: Local<Known>,
    colliders: Query<(Entity, &Collider, &Position, &Rotation, &CollisionLayers)>,
) -> TriMesh {
    known.retain(|entity, _| colliders.contains(*entity));
    let within = settings.aabb;
    let mut all = TriMesh::default();
    for (entity, collider, at, turned, layers) in &colliders {
        if !layers.memberships.has_all(Layer::Prop) {
            continue;
        }
        let place = (*at, *turned);
        let measured = || {
            let reach = collider.aabb(at.0, **turned, 0.0);
            (place, reach.min, reach.max, None)
        };
        let one = known.entry(entity).or_insert_with(measured);
        if one.0 != place {
            *one = measured();
        }
        let (_, low, high, triangles) = one;
        let inside = within.is_none_or(|within| {
            low.cmple(Vec3::from(within.max)).all() && high.cmpge(Vec3::from(within.min)).all()
        });
        if !inside {
            continue;
        }
        if triangles.is_none() {
            *triangles = collider
                .to_trimesh(*at, *turned, 8)
                .map(|t| finite(entity, t));
        }
        if let Some(triangles) = triangles {
            all.extend(triangles.clone());
        }
    }
    all
}

/// Metres past which a triangle is too big for `rerecast` to clip finely.
const WIDEST: f32 = 2_000.0;

/// `triangles` without any that have a corner at no number, no area, or a
/// side past [`WIDEST`]: each overran `rerecast`'s clipping buffer and took
/// the game down as a ship came in to land.
fn finite(entity: Entity, mut triangles: TriMesh) -> TriMesh {
    let had = triangles.indices.len();
    let vertices = &triangles.vertices;
    let whole = |i: &UVec3| {
        let [a, b, c] = i.to_array().map(|v| Vec3::from(vertices[v as usize]));
        let sides = [b - a, c - b, a - c];
        a.is_finite()
            && b.is_finite()
            && c.is_finite()
            && sides.iter().all(|side| side.length() <= WIDEST)
            && (b - a).cross(c - a).length_squared() > 1e-12
    };
    let (indices, areas): (Vec<UVec3>, Vec<_>) = triangles
        .indices
        .iter()
        .zip(&triangles.area_types)
        .filter(|(i, _)| whole(i))
        .map(|(i, a)| (*i, *a))
        .unzip();
    if indices.len() != had {
        warn!(
            "decks: {entity} gave {} of {had} triangles too broken to chart",
            had - indices.len()
        );
    }
    (triangles.indices, triangles.area_types) = (indices, areas);
    triangles
}

/// A mesh is asked for about a player standing on what is built, and again as
/// they go on.
fn chart(
    time: Res<Time>,
    mut decks: ResMut<Decks>,
    mut generator: NavmeshGenerator,
    player: Query<(&Transform, &Figure), With<Player>>,
) {
    let Ok((at, figure)) = player.single() else {
        return;
    };
    if let Some(since) = decks.making.as_mut() {
        *since += time.delta_secs();
        if *since < GIVEN_UP {
            return;
        }
        decks.making = None;
    }
    if decks.turning.busy() {
        return;
    }
    let here = at.translation;
    let wanted =
        figure.on.is_some() && (decks.mesh.is_none() || decks.about.distance(here) > MOVED);
    if !wanted {
        return;
    }
    let settings = NavmeshSettings {
        walkable_climb: STEP,
        aabb: Some(Aabb3d::new(here, ABOUT)),
        ..NavmeshSettings::from_agent_3d(RADIUS, 1.8)
    };
    let asked = match decks.asked.clone() {
        Some(handle) => generator.regenerate(&handle, settings),
        None => {
            decks.asked = Some(generator.generate(settings));
            true
        }
    };
    if asked {
        decks.about = here;
        decks.making = Some(0.0);
    }
}

/// A mesh made is turned into one to find ways over on another thread:
/// done here it was 4 to 8 ms of the frame it came in on.
fn charted(ready: On<NavmeshReady>, navmeshes: Res<Assets<Navmesh>>, mut decks: ResMut<Decks>) {
    if decks.asked.as_ref().map(Handle::id) != Some(ready.0) {
        return;
    }
    decks.making = None;
    let Some(made) = navmeshes.get(ready.0) else {
        return;
    };
    let (polygon, detail) = (made.polygon.clone(), made.detail.clone());
    decks.turning.start(move || {
        let polygons = polygon.polygon_count();
        match polyanya::Mesh::try_from(polyanya::RecastFullMesh::new(polygon, detail)) {
            Ok(mut mesh) => {
                mesh.search_delta = 0.25;
                mesh.search_steps = 12;
                info!("decks: a mesh of {polygons} polygons about the player");
                Some(mesh)
            }
            Err(error) => {
                warn!("decks: a mesh of {polygons} polygons not to be gone over: {error:?}");
                None
            }
        }
    });
}

/// The mesh turned is the one in use.
fn turned(mut decks: ResMut<Decks>) {
    if let Some(mesh) = decks.turning.done() {
        decks.mesh = mesh;
    }
}
