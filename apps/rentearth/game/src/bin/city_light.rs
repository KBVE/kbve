//! Bake the light the city's glows throw over the Grand Deck into an
//! ambient-cube volume (`places/baked.rs` reads it):
//!
//!     RENTEARTH_ASSETS=<assets> cargo run --release -p rentearth --bin city_light -- <out>
//!
//! Each glow is the one `places/glow` finds in a piece's glTF. A cell takes
//! each glow within reach that it can see, past the city's own triangles, on
//! each of its six sides, and one bounce of that off what is round it. Run it
//! again whenever the city's scene, additions or removals change.

use std::collections::HashMap;
use std::path::PathBuf;

use avian3d::parry::query::{Ray, RayCast};
use avian3d::parry::shape::TriMesh;
use bevy::math::{IVec3, UVec3, Vec3};
use rentearth::places::baked::{
    ALBEDO, BOUNCE_RAYS, CELL, FAINT, HIGH, LOW, REACH, Volume, inputs, rgb9e5,
};
use rentearth::places::glow::{Glow, by_night_every};
use rentearth::places::scene::{Role, read_at};

#[path = "shared/bake.rs"]
mod bake;
#[path = "shared/gltf.rs"]
mod gltf;

use bake::{SIDES, cells, index, spread};

const SCENE: &str = "city/mega_city/scene.json";

fn main() {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("usage: city_light <out.light.bin>"),
    );
    let scene = read_at(SCENE).expect("the city's scene reads");
    let folder = rentearth::assets_dir().join(&scene.folder);
    let size = ((HIGH - LOW) / CELL).ceil().as_uvec3();
    let origin = LOW + CELL * 0.5;
    let (near_low, near_high) = (LOW - Vec3::splat(REACH), HIGH + Vec3::splat(REACH));

    let mut shapes: HashMap<String, (Vec<Vec3>, Vec<[u32; 3]>)> = HashMap::new();
    let mut lit: HashMap<String, Vec<Glow>> = HashMap::new();
    let (mut points, mut triangles, mut glows) = (Vec::new(), Vec::new(), Vec::new());
    for placement in &scene.placements {
        if placement.role() != Role::City || !placement.visible {
            continue;
        }
        let Some(piece) = scene.pieces.get(&placement.piece) else {
            continue;
        };
        let at = placement.at;
        let reach = piece.reach * at.scale.abs().max_element();
        let middle = at.translation;
        if (middle + Vec3::splat(reach)).cmplt(near_low).any()
            || (middle - Vec3::splat(reach)).cmpgt(near_high).any()
        {
            continue;
        }
        let coarse = piece.lods.first().map_or(&piece.gltf, |lod| &lod.gltf);
        let shape = shapes.entry(placement.piece.clone()).or_insert_with(|| {
            gltf::open(&folder.join(coarse))
                .and_then(|(doc, bin)| gltf::merged(&doc, &bin))
                .map(|(p, t)| (p.into_iter().map(Vec3::from_array).collect(), t))
                .unwrap_or_default()
        });
        let base = points.len() as u32;
        points.extend(shape.0.iter().map(|p| at.transform_point(*p)));
        triangles.extend(shape.1.iter().map(|t| t.map(|i| i + base)));
        let found = lit
            .entry(placement.piece.clone())
            .or_insert_with(|| by_night_every(&folder.join(&piece.gltf)).unwrap_or_default());
        let grown = at.scale.abs().max_element();
        glows.extend(found.iter().map(|glow| Glow {
            at: at.transform_point(glow.at),
            face: (at.rotation * glow.face).normalize_or_zero(),
            along: (at.rotation * glow.along).normalize_or(Vec3::X),
            long: glow.long * grown,
            wide: glow.wide * grown,
            colour: glow.colour,
            power: glow.power * grown * grown,
        }));
    }
    glows.retain(|g| g.at.cmpge(near_low).all() && g.at.cmple(near_high).all());
    println!(
        "city_light: {} glows, {} triangles to see past, {} cells",
        glows.len(),
        triangles.len(),
        size.x * size.y * size.z
    );
    let solid = TriMesh::new(points, triangles).expect("the city's triangles make one mesh");

    let mut grid: HashMap<IVec3, Vec<usize>> = HashMap::new();
    for (k, glow) in glows.iter().enumerate() {
        grid.entry(bucket(glow.at)).or_default().push(k);
    }
    let clear = |from: Vec3, to: Vec3| {
        let off = to - from;
        let far = off.length();
        far < 1e-3
            || solid
                .cast_local_ray(&Ray::new(from, off / far), far - 0.05, false)
                .is_none()
    };
    // Middle and ends, off the face, so a strip in a recess is seen past its lip.
    let sees = |from: Vec3, glow: &Glow| {
        let out = glow.at + glow.face * 0.15;
        let half = glow.along * glow.long * 0.4;
        [out, out - half, out + half]
            .into_iter()
            .filter(|to| clear(from, *to))
            .count() as f32
            / 3.0
    };

    let direct = cells(size, |at| {
        let p = origin + at.as_vec3() * CELL;
        let mut sides = [Vec3::ZERO; 6];
        let middle = bucket(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for &k in grid
                        .get(&(middle + IVec3::new(dx, dy, dz)))
                        .into_iter()
                        .flatten()
                    {
                        let glow = &glows[k];
                        let off = glow.at - p;
                        let far2 = off.length_squared() + 0.25 * glow.long * glow.wide + 0.25;
                        if glow.power / far2 < FAINT || far2 > REACH * REACH {
                            continue;
                        }
                        let way = off.normalize_or_zero();
                        let given = match glow.face == Vec3::ZERO {
                            true => 0.25,
                            false => (-way).dot(glow.face).max(0.0),
                        };
                        if given <= 0.0 {
                            continue;
                        }
                        let seen = sees(p, glow);
                        if seen <= 0.0 {
                            continue;
                        }
                        let light = glow.colour * glow.power * given * seen / far2;
                        for (side, axis) in SIDES.iter().enumerate() {
                            sides[side] += light * way.dot(*axis).max(0.0);
                        }
                    }
                }
            }
        }
        sides
    });

    let at_place = |p: Vec3, n: Vec3| {
        let c = ((p - origin) / CELL).round().as_ivec3();
        if c.cmplt(IVec3::ZERO).any() || c.cmpge(size.as_ivec3()).any() {
            return Vec3::ZERO;
        }
        let sides = &direct[index(size, c.as_uvec3())];
        SIDES
            .iter()
            .zip(sides)
            .map(|(axis, light)| *light * n.dot(*axis).max(0.0).powi(2))
            .sum()
    };
    let bounced = cells(size, |at| {
        let p = origin + at.as_vec3() * CELL;
        let mut sides = direct[index(size, at)];
        for (side, axis) in SIDES.iter().enumerate() {
            let mut thrown = Vec3::ZERO;
            for ray in 0..BOUNCE_RAYS {
                let way = spread(*axis, ray, BOUNCE_RAYS);
                if let Some(hit) =
                    solid.cast_local_ray_and_get_normal(&Ray::new(p, way), REACH, false)
                {
                    let normal = if hit.normal.dot(way) > 0.0 {
                        -hit.normal
                    } else {
                        hit.normal
                    };
                    let there = p + way * hit.time_of_impact + normal * 0.2;
                    thrown += at_place(there, normal) * ALBEDO * way.dot(*axis).max(0.0);
                }
            }
            sides[side] += thrown * 2.0 / BOUNCE_RAYS as f32;
        }
        sides
    });

    let made_from = inputs(&folder).expect("the city's files hash");
    let mut volume = Volume::new(size, origin, CELL, made_from);
    for z in 0..size.z {
        for y in 0..size.y {
            for x in 0..size.x {
                let at = UVec3::new(x, y, z);
                for (side, light) in bounced[index(size, at)].iter().enumerate() {
                    let texel = volume.index(at, side);
                    volume.texels[texel] = rgb9e5(*light);
                }
            }
        }
    }
    volume.write(&out).expect("the volume writes");
    let bytes = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    println!("city_light: {} written, {bytes} bytes", out.display());
}

fn bucket(p: Vec3) -> IVec3 {
    (p / REACH).floor().as_ivec3()
}
