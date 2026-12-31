//! The ground about the eye as tiles of one mesh size, a metre between
//! vertices close by and twice as far each ring out, built off the frame
//! thread and swapped in a whole set at a time so no hole opens between them.

use std::collections::HashSet;
use std::sync::Arc;

use avian3d::prelude::{Collider, RigidBody};
use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::NoAutoAabb;
use bevy::math::DVec2;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::shore::Shore;
use super::{EDGE, Ground, Load, REACH, SEA, biome_at, height, height_at};
use crate::actors::camera::Eye;
use crate::world::anchor::{Carried, Rebased, Shown};
use crate::world::planet::Globe;

/// Quads a side of every tile, and metres a side of the finest.
const QUADS: u32 = 64;
const FINEST: f32 = 64.0;
/// Triangles in a drawn tile: two a quad, and four along each edge's skirt.
const TRIANGLES: usize = (QUADS * QUADS * 2 + 16 * QUADS) as usize;
/// Tile sizes, the coarsest 64 · 2⁸ m a side.
const LEVELS: u8 = 9;
/// A tile is split while the eye is nearer it than this many of its sides.
const SPLIT: f32 = 1.25;
/// Metres out the ground is drawn, at least: further as the horizon draws
/// away from an eye up high.
const NEAREST_REACH: f32 = 12_000.0;
/// Metres the eye moves before the tiles are worked out again.
const MOVED: f32 = 16.0;
/// Metres the eye may be from where the ground was last laid about and have
/// it still under it.
const LAID: f32 = 4_000.0;
/// Tiles' meshes handed to the GPU a frame.
const UPLOADS: usize = 6;
/// Under this, a tile lies too deep beneath the sea to be seen through it.
const DEEP: f32 = SEA - 10.0;
/// Metres inland every place on a planet with no sea is.
const DRY: f32 = 1_000.0;
/// Levels, finest first, of the tiles solid to what falls on them.
const SOLID: u8 = 1;
/// Metres the eye moves before the ground is bent over the planet about it
/// again.
const BENT: f32 = 4.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    level: u8,
    x: i32,
    z: i32,
}

impl Key {
    fn side(self) -> f32 {
        FINEST * (1u32 << self.level) as f32
    }

    fn corner(self) -> Vec2 {
        Vec2::new(self.x as f32, self.z as f32) * self.side()
    }

    fn children(self) -> [Key; 4] {
        let (level, x, z) = (self.level - 1, self.x * 2, self.z * 2);
        [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| Key {
            level,
            x: x + i,
            z: z + j,
        })
    }

    /// How far the eye is from the nearest of it, `eye.y` being its height
    /// over the ground.
    fn distance(self, eye: Vec3) -> f32 {
        let corner = self.corner();
        let nearest = eye.xz().clamp(corner, corner + Vec2::splat(self.side()));
        nearest.distance(eye.xz()).hypot(eye.y.max(0.0))
    }
}

/// The tiles wanted about `eye`, in the world `globe` lays out: coarse far
/// off, fine close by. Keys are on the plane, so a shifted world keeps them.
fn wanted(eye: Vec3, globe: &Globe) -> HashSet<Key> {
    let on = globe.plane(eye).as_vec2();
    let under = height(eye.x, eye.z).max(SEA);
    wanted_on(Vec3::new(on.x, eye.y, on.y), under, globe)
}

/// Metres out the ground is drawn about an eye `y` up.
pub(crate) fn reach(y: f32, globe: &Globe) -> f32 {
    // A peak shows over the eye's horizon as far again as its own reaches.
    let horizon = |up: f32| (2.0 * globe.planet.radius as f32 * up.max(0.0)).sqrt();
    (horizon(y - SEA) + horizon(globe.land.ridges)).clamp(NEAREST_REACH, REACH)
}

fn wanted_on(eye: Vec3, under: f32, globe: &Globe) -> HashSet<Key> {
    let reach = reach(eye.y, globe);
    let top = LEVELS - 1;
    let side = FINEST * (1u32 << top) as f32;
    let (from, to) = (
        ((eye.xz() - reach) / side).floor().as_ivec2(),
        ((eye.xz() + reach) / side).floor().as_ivec2(),
    );
    // On a mountain the ground about the eye is as near as it is by the sea.
    let eye = Vec3::new(eye.x, eye.y - under, eye.z);
    let mut out = HashSet::new();
    for z in from.y..=to.y {
        for x in from.x..=to.x {
            descend(Key { level: top, x, z }, eye, reach, &mut out);
        }
    }
    out
}

fn descend(key: Key, eye: Vec3, reach: f32, out: &mut HashSet<Key>) {
    let distance = key.distance(eye);
    if distance >= reach {
        return;
    }
    if key.level > 0 && distance < SPLIT * key.side() {
        for child in key.children() {
            descend(child, eye, reach, out);
        }
    } else {
        out.insert(key);
    }
}

/// A tile as built: nothing to draw if it lies deep under the sea.
pub struct Built {
    key: Key,
    drawn: Option<(Mesh, Option<Collider>, Aabb)>,
}

/// A tile's mesh handed to the GPU, what stands on it, and its bounds as bent.
type Uploaded = (Handle<Mesh>, Option<Collider>, Aabb);

/// The tiles shown, and the next set on its way: built, then handed to the
/// GPU a few a frame, then swapped in at once.
#[derive(Resource)]
pub struct Stream {
    material: Handle<Ground>,
    shore: Arc<Shore>,
    shown: Shown<Key>,
    building: crate::base::Offloads<Built>,
    built: Vec<Built>,
    uploaded: Vec<(Key, Option<Uploaded>)>,
    target: HashSet<Key>,
    from: Option<Vec3>,
}

impl Carried for Stream {
    fn carry(&mut self, by: &Rebased) {
        self.from.carry(by);
        self.shown.carry(by);
        if by.shift().is_some() {
            return;
        }
        // Keys on the old plane name other ground on the new one.
        self.building.clear();
        self.built.clear();
        self.uploaded.clear();
        self.target.clear();
        self.from = None;
    }
}

impl Stream {
    pub fn new(material: Handle<Ground>, shore: Shore) -> Self {
        Self {
            material,
            shore: Arc::new(shore),
            shown: Shown::default(),
            building: default(),
            built: Vec::new(),
            uploaded: Vec::new(),
            target: HashSet::new(),
            from: None,
        }
    }

    /// Whether the ground about `eye` is in.
    pub fn laid_at(&self, eye: Vec3) -> bool {
        self.settled()
            && !self.shown.is_empty()
            && (self.from).is_some_and(|from| from.xz().distance(eye.xz()) < LAID)
    }

    fn settled(&self) -> bool {
        self.building.is_empty() && self.built.is_empty() && self.uploaded.is_empty()
    }
}

pub fn stream(
    mut commands: Commands,
    stream: Option<ResMut<Stream>>,
    space: Option<Res<crate::world::space::Space>>,
    globe: Res<Globe>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut load: ResMut<Load>,
) {
    let Some(mut stream) = stream else {
        return;
    };
    let stream = &mut *stream;
    let done = stream.building.done();
    load.built += done.len() as u64;
    stream.built.extend(done);
    let uploads = stream.built.len().min(UPLOADS);
    for built in stream.built.drain(..uploads) {
        let drawn = built
            .drawn
            .map(|(mesh, collider, bounds)| (meshes.add(mesh), collider, bounds));
        stream.uploaded.push((built.key, drawn));
    }
    if stream.building.is_empty() && stream.built.is_empty() && !stream.uploaded.is_empty() {
        swap(&mut commands, stream, &globe);
    }
    load.tiles = stream.shown.values().flatten().count();
    load.triangles = load.tiles * TRIANGLES;
    load.building = stream.building.len();
    load.waiting = stream.built.len() + stream.uploaded.len();
    if !stream.settled() || space.is_some_and(|space| space.at.is_some()) {
        return;
    }
    let Ok(eye) = eye.single() else {
        return;
    };
    let eye = eye.translation();
    if stream.from.is_some_and(|from| from.distance(eye) < MOVED) {
        return;
    }
    stream.from = Some(eye);
    let wanted = wanted(eye, &globe);
    if wanted.len() == stream.shown.len() && wanted.iter().all(|key| stream.shown.contains_key(key))
    {
        return;
    }
    for &key in wanted.iter().filter(|key| !stream.shown.contains_key(key)) {
        let (shore, globe) = (stream.shore.clone(), *globe);
        stream.building.start(move || tile(key, &shore, &globe));
    }
    stream.target = wanted;
    if stream.building.is_empty() {
        swap(&mut commands, stream, &globe);
    }
}

/// The ground bent over the planet about the eye.
pub fn bend(
    stream: Option<Res<Stream>>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut buffers: ResMut<Assets<bevy::render::storage::ShaderBuffer>>,
    mut about: Local<Option<Vec3>>,
) {
    let (Some(_), Ok(eye)) = (stream, eye.single()) else {
        return;
    };
    let eye = eye.translation();
    if about.is_some_and(|about| about.distance(eye) < BENT) {
        return;
    }
    *about = Some(eye);
    let over = eye.y - height(eye.x, eye.z).max(SEA);
    crate::base::held::put(&mut buffers, &super::ROUND, super::bent(eye, over));
}

/// The new set in and the old out, in the one frame.
fn swap(commands: &mut Commands, stream: &mut Stream, globe: &Globe) {
    stream.shown.sweep(commands);
    for (key, drawn) in stream.uploaded.drain(..) {
        let entity = drawn.map(|(mesh, collider, bounds)| {
            let corner = globe.from_plane(key.corner().as_dvec2());
            let mut tile = commands.spawn((
                Mesh3d(mesh),
                MeshMaterial3d(stream.material.clone()),
                bounds,
                NoAutoAabb,
                Transform::from_xyz(corner.x, 0.0, corner.y),
            ));
            if let Some(collider) = collider {
                tile.insert((RigidBody::Static, collider));
            }
            tile.id()
        });
        stream.shown.insert(key, entity);
    }
    let target = &stream.target;
    stream.shown.retain(|key, entity| {
        let kept = target.contains(key);
        if !kept && let Some(entity) = entity {
            commands.entity(*entity).despawn();
        }
        kept
    });
}

/// How far off a tile of `level` gives way to its parent: never, at the top.
fn merged(level: u8) -> f32 {
    match level + 1 >= LEVELS {
        true => f32::MAX,
        false => 2.0 * SPLIT * FINEST * (1u32 << level) as f32,
    }
}

/// Metres a tile's far corner is bent down over the planet at the furthest
/// it is drawn: its parent split within [`merged`], or the reach at the top.
fn dropped(key: Key, globe: &Globe) -> f32 {
    let far = merged(key.level).min(REACH) + 2.0 * std::f32::consts::SQRT_2 * key.side();
    let radius = globe.planet.radius;
    let half = (far as f64 / radius * 0.5)
        .min(std::f64::consts::FRAC_PI_2)
        .sin();
    (2.0 * radius * half * half) as f32
}

/// Metres from the shoreline at a point, negative inland: measured round the
/// island, and out past it guessed from the height over the sea, so a
/// cliff's foot has its strip of sand as the island's does. `home` is the
/// point on home's plane.
fn ashore(shore: &Shore, home: Option<Vec2>, y: f32) -> f32 {
    match home.filter(|home| home.x.abs() < EDGE && home.y.abs() < EDGE) {
        Some(home) => shore.distance(home.x, home.y),
        None if y < SEA => 50.0,
        None => (SEA - y) * 4.0,
    }
}

/// A tile of ground, its vertices from its corner so each is culled by its
/// own bounds, with a skirt hung round its edge to hide the cracks where it
/// meets a coarser one. Normals come from the field about each vertex, not
/// the faces, so they agree across tiles.
pub fn tile(key: Key, shore: &Shore, globe: &Globe) -> Built {
    let n = QUADS as i32 + 1;
    let step = key.side() / QUADS as f32;
    let corner = key.corner().as_dvec2();
    let on = |i: i32, j: i32| corner + DVec2::new(i as f64, j as f64) * step as f64;
    let home = |i: i32, j: i32| {
        globe
            .from_home(globe.way_at(on(i, j)))
            .filter(|_| globe.land.island)
            .map(|home| home.as_vec2())
    };
    let wide = n + 4;
    let mut field = Vec::with_capacity((wide * wide) as usize);
    for j in -2..=n + 1 {
        for i in -2..=n + 1 {
            field.push(height_at(globe, on(i, j)));
        }
    }
    let h = |i: i32, j: i32| field[((j + 2) * wide + i + 2) as usize];
    let island = match (home(0, 0), home(n - 1, n - 1)) {
        (Some(a), Some(b)) => {
            a.min(b).cmplt(Vec2::splat(EDGE)).all() && a.max(b).cmpgt(Vec2::splat(-EDGE)).all()
        }
        _ => false,
    };
    if !island && globe.land.sea && field.iter().all(|&y| y < DEEP) {
        return Built { key, drawn: None };
    }
    let count = (n * n + 4 * n) as usize;
    let (mut positions, mut normals, mut weights, mut morphs, mut onward) = (
        Vec::with_capacity(count),
        Vec::with_capacity(count),
        Vec::with_capacity(count),
        Vec::with_capacity(count),
        Vec::with_capacity(count),
    );
    let mut climes: Vec<[f32; 4]> = Vec::with_capacity(count);
    // Where a vertex lies on the parent's grid, every other one of ours, cut
    // along the same diagonals: a tile morphed whole is its parent.
    let coarse = |i: i32, j: i32| match (i % 2, j % 2) {
        (0, 0) => h(i, j),
        (1, 0) => (h(i - 1, j) + h(i + 1, j)) * 0.5,
        (0, _) => (h(i, j - 1) + h(i, j + 1)) * 0.5,
        _ => (h(i - 1, j - 1) + h(i + 1, j + 1)) * 0.5,
    };
    // And how far the parent itself moves toward its own parent there, so
    // where the parent is part way there the tile is too, and the two agree
    // when one gives way to the other.
    let half = QUADS as i32 / 2;
    let (ox, oz) = (key.x.rem_euclid(2) * half, key.z.rem_euclid(2) * half);
    let parents = |i: i32, j: i32| match ((ox + i / 2) % 2, (oz + j / 2) % 2) {
        (0, 0) => 0.0,
        (1, 0) => (h(i - 2, j) + h(i + 2, j)) * 0.5 - h(i, j),
        (0, _) => (h(i, j - 2) + h(i, j + 2)) * 0.5 - h(i, j),
        _ => (h(i - 2, j - 2) + h(i + 2, j + 2)) * 0.5 - h(i, j),
    };
    let further = |i: i32, j: i32| match (i % 2, j % 2) {
        (0, 0) => parents(i, j),
        (1, 0) => (parents(i - 1, j) + parents(i + 1, j)) * 0.5,
        (0, _) => (parents(i, j - 1) + parents(i, j + 1)) * 0.5,
        _ => (parents(i - 1, j - 1) + parents(i + 1, j + 1)) * 0.5,
    };
    let (merged, parent_merged) = (merged(key.level), merged(key.level + 1));
    for j in 0..n {
        for i in 0..n {
            let y = h(i, j);
            let normal = Vec3::new(
                h(i - 1, j) - h(i + 1, j),
                2.0 * step,
                h(i, j - 1) - h(i, j + 1),
            )
            .normalize();
            positions.push(Vec3::new(i as f32 * step, y, j as f32 * step));
            normals.push(normal.to_array());
            let [beach, forest, snow, rock, desert, tundra, marsh] = biome_at(
                globe,
                on(i, j),
                y,
                normal.y,
                match globe.land.sea {
                    true => ashore(shore, home(i, j), y),
                    false => -DRY,
                },
            );
            weights.push([beach, forest, snow, rock]);
            climes.push([desert, tundra, marsh, 0.0]);
            morphs.push([coarse(i, j) - y, merged]);
            onward.push([further(i, j), parent_merged]);
        }
    }
    let mut faces: Vec<u32> = Vec::with_capacity((QUADS * QUADS * 6 + QUADS * 48) as usize);
    let at = |i: i32, j: i32| (j * n + i) as u32;
    for j in 0..n - 1 {
        for i in 0..n - 1 {
            let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
            faces.extend([a, c, b, a, d, c]);
        }
    }
    let collider = (key.level < SOLID)
        .then(|| {
            let triangles = faces.chunks(3).map(|f| [f[0], f[1], f[2]]).collect();
            Collider::try_trimesh(positions.clone(), triangles).ok()
        })
        .flatten();
    let last = n - 1;
    let rim: Vec<u32> = (0..last)
        .map(|i| at(i, 0))
        .chain((0..last).map(|j| at(last, j)))
        .chain((0..last).map(|i| at(last - i, last)))
        .chain((0..last).map(|j| at(0, last - j)))
        .collect();
    let hang = step * 1.5 + 1.0;
    let first = positions.len() as u32;
    for &v in &rim {
        let v = v as usize;
        positions.push(positions[v] - Vec3::Y * hang);
        normals.push(normals[v]);
        weights.push(weights[v]);
        climes.push(climes[v]);
        morphs.push(morphs[v]);
        onward.push(onward[v]);
    }
    for k in 0..rim.len() {
        let next = (k + 1) % rim.len();
        let (a, b) = (rim[k], rim[next]);
        let (c, d) = (first + next as u32, first + k as u32);
        faces.extend([a, b, c, a, c, d, a, c, b, a, d, c]);
    }
    let (low, high) = positions.iter().fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(low, high), &p| (low.min(p), high.max(p)),
    );
    let bounds = Aabb::from_min_max(low - Vec3::Y * dropped(key, globe), high);
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        positions.iter().map(|p| p.to_array()).collect::<Vec<_>>(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, weights)
    // The climate's three layers, which the colour has no room for.
    .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, climes)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, morphs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, onward)
    .with_inserted_indices(Indices::U16(faces.into_iter().map(|f| f as u16).collect()));
    Built {
        key,
        drawn: Some((mesh, collider, bounds)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heights(built: &Built) -> Vec<[f32; 3]> {
        let (mesh, ..) = built.drawn.as_ref().expect("a tile on the island is drawn");
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap()
            .to_vec()
    }

    #[test]
    fn a_tile_morphed_whole_lies_on_its_parent() {
        let shore = Shore::measure();
        let parent = heights(&tile(
            Key {
                level: 2,
                x: 0,
                z: 0,
            },
            &shore,
            &Globe::starter(),
        ));
        let child = tile(
            Key {
                level: 1,
                x: 0,
                z: 0,
            },
            &shore,
            &Globe::starter(),
        );
        let (mesh, ..) = child.drawn.as_ref().unwrap();
        let Some(bevy::mesh::VertexAttributeValues::Float32x2(morphs)) =
            mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("no morphs");
        };
        let child = heights(&child);
        let n = QUADS as usize + 1;
        let up = |i: usize, j: usize| parent[j * n + i][1];
        for j in (0..n - 1).step_by(2) {
            for i in (0..n - 1).step_by(2) {
                let (pi, pj) = (i / 2, j / 2);
                let morphed = |i: usize, j: usize| child[j * n + i][1] + morphs[j * n + i][0];
                assert!((morphed(i, j) - up(pi, pj)).abs() < 1e-3);
                let along = (up(pi, pj) + up(pi + 1, pj)) * 0.5;
                assert!((morphed(i + 1, j) - along).abs() < 1e-3);
                let across = (up(pi, pj) + up(pi + 1, pj + 1)) * 0.5;
                assert!((morphed(i + 1, j + 1) - across).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn a_tile_moves_on_with_its_parent() {
        let shore = Shore::measure();
        let uvs = |built: &Built, which| {
            let (mesh, ..) = built.drawn.as_ref().unwrap();
            match mesh.attribute(which) {
                Some(bevy::mesh::VertexAttributeValues::Float32x2(v)) => v.clone(),
                _ => panic!("no morphs"),
            }
        };
        let parent = tile(
            Key {
                level: 2,
                x: -1,
                z: -1,
            },
            &shore,
            &Globe::starter(),
        );
        let child = tile(
            Key {
                level: 1,
                x: -1,
                z: -2,
            },
            &shore,
            &Globe::starter(),
        );
        let (parent_y, parent_on) = (heights(&parent), uvs(&parent, Mesh::ATTRIBUTE_UV_0));
        let (child_y, child_to, child_on) = (
            heights(&child),
            uvs(&child, Mesh::ATTRIBUTE_UV_0),
            uvs(&child, Mesh::ATTRIBUTE_UV_1),
        );
        let n = QUADS as usize + 1;
        let (ox, oz) = (QUADS as usize / 2, 0);
        for j in (0..n).step_by(2) {
            for i in (0..n).step_by(2) {
                let c = j * n + i;
                let p = (oz + j / 2) * n + ox + i / 2;
                let child_whole = child_y[c][1] + child_to[c][0] + child_on[c][0];
                let parent_whole = parent_y[p][1] + parent_on[p][0];
                assert!((child_whole - parent_whole).abs() < 1e-3, "{i} {j}");
            }
        }
        assert_eq!(child_on[0][1], merged(2));
    }

    #[test]
    fn tiles_side_by_side_meet_without_a_seam() {
        let shore = Shore::measure();
        let (a, b) = (
            tile(
                Key {
                    level: 0,
                    x: -1,
                    z: 0,
                },
                &shore,
                &Globe::starter(),
            ),
            tile(
                Key {
                    level: 0,
                    x: 0,
                    z: 0,
                },
                &shore,
                &Globe::starter(),
            ),
        );
        let (a, b) = (heights(&a), heights(&b));
        let n = QUADS as usize + 1;
        for j in 0..n {
            assert_eq!(a[j * n + n - 1][1], b[j * n][1]);
        }
    }

    #[test]
    fn the_eye_has_the_finest_tiles_about_it_and_coarse_ones_far_off() {
        let eye = Vec3::new(10.0, 2.0, -20.0);
        let tiles = wanted(eye, &Globe::starter());
        let under = tiles
            .iter()
            .find(|key| {
                let c = key.corner();
                (c.x..c.x + key.side()).contains(&eye.x) && (c.y..c.y + key.side()).contains(&eye.z)
            })
            .expect("a tile under the eye");
        assert_eq!(under.level, 0);
        assert!(tiles.iter().any(|key| key.level >= 5));
        for up in [2.0, 500.0, 3_500.0, 18_000.0] {
            let count = wanted(Vec3::new(10.0, up, -20.0), &Globe::starter()).len();
            assert!(count < 400, "{count} tiles from {up} m up");
        }
    }

    #[test]
    fn the_tiles_cover_the_ground_once() {
        let eye = Vec3::new(300.0, 40.0, 900.0);
        let tiles = wanted(eye, &Globe::starter());
        let tiles: Vec<Key> = tiles.into_iter().collect();
        let area: f32 = tiles.iter().map(|key| key.side() * key.side()).sum();
        for (n, a) in tiles.iter().enumerate() {
            for b in &tiles[n + 1..] {
                let (ca, cb) = (a.corner(), b.corner());
                let apart = ca.x >= cb.x + b.side()
                    || cb.x >= ca.x + a.side()
                    || ca.y >= cb.y + b.side()
                    || cb.y >= ca.y + a.side();
                assert!(apart, "{a:?} overlaps {b:?}");
            }
        }
        assert!(area > std::f32::consts::PI * NEAREST_REACH * NEAREST_REACH);
    }

    #[test]
    fn a_drawn_tile_has_the_triangles_counted() {
        let (shore, globe) = (Shore::measure(), Globe::starter());
        let built = tile(
            Key {
                level: 0,
                x: 0,
                z: 0,
            },
            &shore,
            &globe,
        );
        let (mesh, ..) = built.drawn.as_ref().expect("home is drawn");
        assert_eq!(mesh.indices().unwrap().len(), 3 * TRIANGLES);
    }

    #[test]
    fn a_far_tile_holds_its_ground_as_bent() {
        let (shore, globe) = (Shore::measure(), Globe::starter());
        let eye = Vec3::new(10.0, 3_500.0, -20.0);
        let mut far: Vec<Key> = wanted(eye, &globe)
            .into_iter()
            .filter(|key| key.level + 1 == LEVELS)
            .collect();
        far.sort_by(|a, b| b.distance(eye).total_cmp(&a.distance(eye)));
        let (key, built) = far
            .into_iter()
            .map(|key| (key, tile(key, &shore, &globe)))
            .find(|(_, built)| built.drawn.is_some())
            .expect("a far tile drawn");
        let (_, _, bounds) = built.drawn.as_ref().unwrap();
        let corner = globe.from_plane(key.corner().as_dvec2());
        let radius = globe.planet.radius as f32;
        let mut furthest: f32 = 0.0;
        for p in heights(&built) {
            let off = (corner + Vec2::new(p[0], p[2])).distance(eye.xz());
            furthest = furthest.max(off);
            let half = (off / radius * 0.5).sin();
            let bent = p[1] - 2.0 * radius * half * half;
            assert!(
                bent >= bounds.min().y,
                "{bent} under {:?} at {off} m",
                bounds.min()
            );
        }
        assert!(furthest > 40_000.0, "{furthest} m is not far");
    }
}
