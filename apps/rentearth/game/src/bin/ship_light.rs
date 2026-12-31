//! Bake the starship's light by circuit into one ambient-cube volume each
//! (`places/circuit_light.rs` reads them):
//!
//!     RENTEARTH_ASSETS=<assets> cargo run --release -p rentearth --bin ship_light
//!
//! A cell takes each of its circuit's lamps it can see past the ship's own
//! triangles, and one bounce of that off what is round it. The live lamps give
//! `circuit::LIVE` of their light, so the bake keeps the rest of the direct
//! light and all of the bounce, as a `balance()`th of it so it fits RGB9E5.
//! Run it again whenever the ship's scene, its
//! circuits or its lamps change.

use std::collections::HashMap;

use avian3d::parry::query::{Ray, RayCast};
use avian3d::parry::shape::TriMesh;
use bevy::color::LinearRgba;
use bevy::math::{IVec3, UVec3, Vec3};
use rentearth::craft::starship::{LIGHT, balance, laid_out, scene, wired};
use rentearth::places::baked::{Volume, rgb9e5};
use rentearth::places::circuit::LIVE;
use rentearth::places::circuit_light::{ALBEDO, BOUNCE_RAYS, CELL, MARGIN, file, inputs};

#[path = "shared/bake.rs"]
mod bake;
#[path = "shared/gltf.rs"]
mod gltf;

use bake::{SIDES, cells, index, spread};

/// Metres off a lamp's face its light is looked for from, so its own fitting
/// does not hide it.
const OFF_FACE: f32 = 0.05;

struct Lamp {
    at: Vec3,
    /// Zero for a point.
    face: Vec3,
    across: [Vec3; 2],
    colour: Vec3,
    /// Candelas straight out of it.
    candelas: f32,
    range: f32,
}

fn main() {
    let scene = scene().expect("the starship's scene reads");
    let shape = laid_out().expect("the starship has a shape");
    let circuits = wired(shape);
    let folder = rentearth::assets_dir().join(&scene.folder);
    let out = rentearth::assets_dir().join(LIGHT);

    let mut shapes: HashMap<String, (Vec<Vec3>, Vec<[u32; 3]>)> = HashMap::new();
    let (mut points, mut triangles) = (Vec::new(), Vec::new());
    for placement in scene.placements.iter().filter(|p| p.visible) {
        let Some(piece) = scene.pieces.get(&placement.piece) else {
            continue;
        };
        let coarse = piece.lods.first().map_or(&piece.gltf, |lod| &lod.gltf);
        let shape = shapes.entry(placement.piece.clone()).or_insert_with(|| {
            gltf::open(&folder.join(coarse))
                .and_then(|(doc, bin)| gltf::merged(&doc, &bin))
                .map(|(p, t)| (p.into_iter().map(Vec3::from_array).collect(), t))
                .unwrap_or_default()
        });
        let base = points.len() as u32;
        points.extend(shape.0.iter().map(|p| placement.at.transform_point(*p)));
        triangles.extend(shape.1.iter().map(|t| t.map(|i| i + base)));
    }
    println!("ship_light: {} triangles to see past", triangles.len());
    let solid = TriMesh::new(points, triangles).expect("the ship's triangles make one mesh");
    let clear = |from: Vec3, to: Vec3| {
        let off = to - from;
        let far = off.length();
        far < 1e-3
            || solid
                .cast_local_ray(&Ray::new(from, off / far), far - 0.05, false)
                .is_none()
    };

    let mut lamps: Vec<Vec<Lamp>> = circuits.boxes().map(|_| Vec::new()).collect();
    for light in scene.lights(balance()) {
        let at = light.at.translation;
        let Some(n) = circuits.holding(at) else {
            println!("ship_light: {} at {at} is on no circuit", light.name);
            continue;
        };
        let colour = LinearRgba::from(light.colour);
        lamps[n].push(match light.point {
            true => Lamp {
                at,
                face: Vec3::ZERO,
                across: [Vec3::ZERO; 2],
                colour: Vec3::new(colour.red, colour.green, colour.blue),
                candelas: light.lumens / (4.0 * std::f32::consts::PI),
                range: light.range,
            },
            false => Lamp {
                at,
                face: *light.at.forward(),
                across: [
                    *light.at.right() * light.width * 0.4,
                    *light.at.up() * light.height * 0.4,
                ],
                colour: Vec3::new(colour.red, colour.green, colour.blue),
                candelas: light.lumens / std::f32::consts::PI,
                range: light.range,
            },
        });
    }

    let made_from = inputs(&folder, &circuits, balance()).expect("the ship's files hash");
    for ((id, low, high), lamps) in circuits.boxes().zip(&lamps) {
        let (low, high) = (low - Vec3::splat(MARGIN), high + Vec3::splat(MARGIN));
        let size = ((high - low) / CELL).ceil().as_uvec3();
        let origin = low + Vec3::splat(CELL * 0.5);
        let started = std::time::Instant::now();

        let direct = cells(size, |at| {
            let p = origin + at.as_vec3() * CELL;
            let mut sides = [Vec3::ZERO; 6];
            for lamp in lamps {
                let off = lamp.at - p;
                let far2 = off.length_squared();
                let range2 = lamp.range * lamp.range;
                if far2 >= range2 {
                    continue;
                }
                let way = off.normalize_or_zero();
                let given = match lamp.face == Vec3::ZERO {
                    true => 1.0,
                    false => (-way).dot(lamp.face).max(0.0),
                };
                if given <= 0.0 {
                    continue;
                }
                let out = lamp.at + lamp.face * OFF_FACE;
                let looks = [
                    out,
                    out + lamp.across[0],
                    out - lamp.across[0],
                    out + lamp.across[1],
                    out - lamp.across[1],
                ];
                let tried = if lamp.face == Vec3::ZERO { 1 } else { 5 };
                let seen =
                    looks[..tried].iter().filter(|to| clear(p, **to)).count() as f32 / tried as f32;
                if seen <= 0.0 {
                    continue;
                }
                let falloff = (1.0 - (far2 / range2).powi(2)).clamp(0.0, 1.0).powi(2);
                let lux = lamp.candelas * given * seen * falloff / far2.max(0.04);
                for (side, axis) in SIDES.iter().enumerate() {
                    sides[side] += lamp.colour * lux * way.dot(*axis).max(0.0);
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
        let reach = (high - low).max_element();
        let baked = cells(size, |at| {
            let p = origin + at.as_vec3() * CELL;
            let mut sides = direct[index(size, at)].map(|light| light * (1.0 - LIVE));
            for (side, axis) in SIDES.iter().enumerate() {
                let mut thrown = Vec3::ZERO;
                for ray in 0..BOUNCE_RAYS {
                    let way = spread(*axis, ray, BOUNCE_RAYS);
                    if let Some(hit) =
                        solid.cast_local_ray_and_get_normal(&Ray::new(p, way), reach, false)
                    {
                        let normal = if hit.normal.dot(way) > 0.0 {
                            -hit.normal
                        } else {
                            hit.normal
                        };
                        let there = p + way * hit.time_of_impact + normal * CELL;
                        thrown += at_place(there, normal) * ALBEDO * way.dot(*axis).max(0.0);
                    }
                }
                sides[side] += thrown * 2.0 / BOUNCE_RAYS as f32;
            }
            sides
        });

        let mut volume = Volume::new(size, origin, Vec3::splat(CELL), made_from);
        for z in 0..size.z {
            for y in 0..size.y {
                for x in 0..size.x {
                    let at = UVec3::new(x, y, z);
                    for (side, light) in baked[index(size, at)].iter().enumerate() {
                        let texel = volume.index(at, side);
                        volume.texels[texel] = rgb9e5(*light / balance());
                    }
                }
            }
        }
        let path = file(&out, id);
        volume.write(&path).expect("the volume writes");
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let brightest = baked
            .iter()
            .flat_map(|sides| sides.iter())
            .map(|light| light.max_element() / balance())
            .fold(0.0, f32::max);
        println!(
            "ship_light: {id}: {} lamps, {}x{}x{} cells, brightest {brightest:.1} kept, {bytes} bytes in {:.1} s",
            lamps.len(),
            size.x,
            size.y,
            size.z,
            started.elapsed().as_secs_f32()
        );
    }
}
