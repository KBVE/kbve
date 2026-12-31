//! Give each of the city's pieces the cheapest collision that still fits
//! it, once, ahead of time: run by `bake/export_city.sh` after the pieces
//! are made.
//!
//!     cargo run --release -p rentearth --bin city_collision -- <assets/city/name>
//!
//! Unreal's pack authored no simple collision: every piece collided on its
//! full triangles, a landing pad on 196,000 of them. Here each piece gets one
//! of:
//!
//! - `none`: what nothing should stand on or bump into (grass, vegetation,
//!   holograms, the skyline's backdrop towers);
//! - `trimesh`: a walkable surface (floors, decks, landing pads, bridges,
//!   stairs, ramps, walkways, platforms) or a hollow one walked through
//!   (tunnels, interior modules, door frames), exact, from a coarser LOD's
//!   triangles where it has one;
//! - `box`: a piece no bigger than [`HULLS_UP_TO`] that nearly fills its
//!   bounding box, as that box (a tower's hull fills its box and still has
//!   ledges, setbacks and arcades a box closes);
//! - `trimesh` too: a piece bigger than [`HULLS_UP_TO`] across that is not
//!   a box: a building is walked around, under and through, and a few dozen
//!   hulls over a megastructure fill its arcades and the decks beneath its
//!   overhangs (one of Mega City's, 240 m across, had a 106 x 30 x 76 m
//!   hull standing over open deck: invisible walls, and a figure set down
//!   there stood eight metres up inside it);
//! - `hulls`: anything else, a prop, as a V-HACD convex decomposition
//!   (parry's, as avian builds colliders with), a few convex hulls in place
//!   of its triangles;
//!
//! and a piece the decomposition cannot take falls back to `trimesh`.
//! Written to `collision.json` beside `city.json`, in each piece's own frame:
//!
//!     { piece: { kind, box?: [cx, cy, cz, hx, hy, hz],
//!                hulls?: [[x, y, z, x, y, z, ...], ...],
//!                trimesh?: "pieces/<piece>[.lodN].gltf",
//!                triangles: n } }

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use avian3d::parry::math::Vector;
use avian3d::parry::shape::ConvexPolyhedron;
use avian3d::parry::transformation::vhacd::{VHACD, VHACDParameters};
use serde_json::{Value, json};

#[path = "shared/gltf.rs"]
mod gltf;

/// Pieces nothing collides with, by name.
const NONE: &[&str] = &["grass", "vegetation", "background_building", "hologram"];
/// Pieces walked on or through, by name: kept exact. A tunnel, a room or a
/// door frame is hollow: a box or a decomposition (which fills cavities)
/// would close it.
const WALKED: &[&str] = &[
    "floor",
    "landing_pad",
    "deck",
    "bridge",
    "stair",
    "ramp",
    "walkway",
    "platform",
    "tunnel",
    "interior_module",
    "door_frame",
];
/// Metres across past which a piece that is not a box is too big for hulls.
const HULLS_UP_TO: f32 = 30.0;
/// How much of its bounding box a piece's convex hull must fill to be a box.
const BOXY: f32 = 0.85;
/// The decomposition: voxel resolution and the most hulls a piece gets.
const RESOLUTION: u32 = 64;
const MOST_HULLS: u32 = 24;

fn main() {
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("usage: city_collision <assets/city/name>"),
    );
    let city: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join("city.json")).expect("city.json reads"),
    )
    .expect("city.json parses");
    let pieces = city["pieces"].as_object().expect("city.json has pieces");
    let mut out = BTreeMap::new();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let (mut before, mut after) = (0usize, 0usize);
    for (name, piece) in pieces {
        let full = piece["gltf"]
            .as_str()
            .expect("a piece has a gltf")
            .to_string();
        let lods: Vec<String> = piece["lods"]
            .as_array()
            .map(|l| {
                l.iter()
                    .filter_map(|lod| lod["gltf"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let made = collide(&dir, name, &full, &lods);
        let made = match made {
            Ok(made) => made,
            Err(error) => {
                eprintln!("city_collision: {name}: {error}");
                continue;
            }
        };
        before += piece["triangles"].as_u64().unwrap_or(0) as usize;
        after += made["triangles"].as_u64().unwrap_or(0) as usize;
        *kinds
            .entry(made["kind"].as_str().unwrap_or("?").to_string())
            .or_default() += 1;
        out.insert(name.clone(), made);
    }
    std::fs::write(
        dir.join("collision.json"),
        serde_json::to_string(&out).expect("collision encodes"),
    )
    .expect("collision.json writes");
    println!(
        "city_collision: {} pieces {kinds:?}; collision triangles {before} -> {after} (hulls counted by faces)",
        out.len()
    );
}

/// One piece's collision.
fn collide(dir: &Path, name: &str, full: &str, lods: &[String]) -> Result<Value, String> {
    if NONE.iter().any(|n| name.contains(n)) {
        return Ok(json!({ "kind": "none", "triangles": 0 }));
    }
    let (doc, bin) = gltf::open(&dir.join(full))?;
    if gltf::mesh_node_moved(&doc) {
        return Err("its mesh node is moved; collision is made in the piece's own frame".into());
    }
    let (points, triangles) = gltf::merged(&doc, &bin)?;
    if points.is_empty() || triangles.is_empty() {
        return Ok(json!({ "kind": "none", "triangles": 0 }));
    }
    if WALKED.iter().any(|w| name.contains(w)) {
        return exact(dir, full, lods.first().map(String::as_str));
    }
    let (low, high) = bounds(&points);
    let size = high - low;
    let vectors: Vec<Vector> = points
        .iter()
        .map(|p| Vector::new(p[0], p[1], p[2]))
        .collect();
    let boxed = size.x * size.y * size.z;
    if boxed > 0.0
        && size.max_element() <= HULLS_UP_TO
        && let Some(hull) = ConvexPolyhedron::from_convex_hull(&vectors)
        && volume(&hull) / boxed >= BOXY
    {
        let centre = (low + high) * 0.5;
        let half = size * 0.5;
        let shape = [centre.x, centre.y, centre.z, half.x, half.y, half.z].map(round);
        return Ok(json!({ "kind": "box", "box": shape, "triangles": 12 }));
    }
    if size.max_element() > HULLS_UP_TO {
        return exact(dir, full, lods.first().map(String::as_str));
    }
    let params = VHACDParameters {
        resolution: RESOLUTION,
        max_convex_hulls: MOST_HULLS,
        ..VHACDParameters::default()
    };
    let decomposed = VHACD::decompose(&params, &vectors, &triangles, false);
    let hulls = decomposed.compute_convex_hulls(4);
    if hulls.is_empty() {
        return exact(dir, full, lods.last().map(String::as_str));
    }
    // A hull V-HACD leaves flat (its points on one plane) has no volume and
    // builds no collider: dropped, so every hull written is one that builds.
    let hulls: Vec<_> = hulls
        .into_iter()
        .filter(|(points, _)| ConvexPolyhedron::from_convex_hull(points).is_some())
        .collect();
    if hulls.is_empty() {
        return exact(dir, full, lods.last().map(String::as_str));
    }
    let faces: usize = hulls.iter().map(|(_, faces)| faces.len()).sum();
    let hulls: Vec<Vec<f32>> = hulls
        .iter()
        .map(|(points, _)| {
            points
                .iter()
                .flat_map(|p| [p.x, p.y, p.z].map(round))
                .collect()
        })
        .collect();
    Ok(json!({ "kind": "hulls", "hulls": hulls, "triangles": faces }))
}

/// A piece collided on its triangles: from `lod` if it has one, else its
/// full detail.
fn exact(dir: &Path, full: &str, lod: Option<&str>) -> Result<Value, String> {
    let file = lod.unwrap_or(full);
    let (doc, bin) = gltf::open(&dir.join(file))?;
    let (_, triangles) = gltf::merged(&doc, &bin)?;
    Ok(json!({ "kind": "trimesh", "trimesh": file, "triangles": triangles.len() }))
}

fn bounds(points: &[[f32; 3]]) -> (Vector, Vector) {
    points.iter().fold(
        (Vector::splat(f32::MAX), Vector::splat(f32::MIN)),
        |(low, high), p| {
            let p = Vector::new(p[0], p[1], p[2]);
            (low.min(p), high.max(p))
        },
    )
}

/// A convex polyhedron's volume, as tetrahedra from its centre over each
/// face's fan of triangles.
fn volume(hull: &ConvexPolyhedron) -> f32 {
    let points = hull.points();
    let centre = points.iter().copied().fold(Vector::ZERO, |a, p| a + p) / points.len() as f32;
    let mut total = 0.0;
    for face in hull.faces() {
        let first = face.first_vertex_or_edge as usize;
        let count = face.num_vertices_or_edges as usize;
        let ring: Vec<Vector> = (0..count)
            .map(|i| points[hull.vertices_adj_to_face()[first + i] as usize])
            .collect();
        for i in 1..count.saturating_sub(1) {
            total += (ring[0] - centre)
                .dot((ring[i] - centre).cross(ring[i + 1] - centre))
                .abs()
                / 6.0;
        }
    }
    total
}

fn round(v: f32) -> f32 {
    (v * 10_000.0).round() / 10_000.0
}
