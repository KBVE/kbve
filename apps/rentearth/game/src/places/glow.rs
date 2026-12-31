//! What glows lights what is near it: each lit strip, sign and lamp face of a
//! piece, found from its glTF's emissive, lent one of a few shadowless lights
//! while it is among the nearest to the eye by night.

use std::path::{Path, PathBuf};

use bevy::camera::Exposure;
use bevy::light::RectLight;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use serde_json::Value;

use super::lend::{Hand, Wish};
use super::night::Night;
use super::scene::pieces::Placed;
use crate::actors::camera::Eye;

pub struct GlowPlugin;

impl Plugin for GlowPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Glows>()
            .init_resource::<Lending>()
            .add_systems(Startup, pool)
            .add_systems(Update, (ask, gather, lend.in_set(Lends)).chain())
            .add_systems(Update, kindle.run_if(resource_changed::<Night>));
    }
}

/// Lights lent out at once, of each shape.
const STRIPS: usize = 24;
const BULBS: usize = 16;
/// Metres from the eye a glow is lent a light within.
const NEAR: f32 = 70.0;
/// Seconds between choosing which glows have the lights, which fade over
/// `lend::FADE`.
const EVERY: f32 = 0.25;
/// Emitted luminance, of the material's linear units, below which a face is
/// trim and not a light.
pub const LIT: f32 = 0.9;
/// The illuminance on screen, after exposure, at which a light's reach ends.
const FAINT: f32 = 0.01;
/// The most glows one piece lends.
const PER_PIECE: usize = 12;
/// Of what a glow would throw as bright as it is drawn, the share lent: the
/// whole washed its street gold.
pub const SHARE: f32 = 0.3;
/// Of a glow's faces, how alike their facings must be for one rect.
const FLAT: f32 = 0.6;

/// One glowing patch of a piece, in its frame.
#[derive(Clone, Copy, Debug)]
pub struct Glow {
    pub at: Vec3,
    /// Its facing, unit, or zero where it faces every way.
    pub face: Vec3,
    /// Its long way, unit, and how long and wide it is.
    pub along: Vec3,
    pub long: f32,
    pub wide: f32,
    pub colour: Vec3,
    /// Area times luminance: lumens over pi, before exposure.
    pub power: f32,
}

#[derive(Resource, Default)]
struct Glows {
    of: HashMap<String, Vec<Glow>>,
    asked: HashMap<String, Task<Vec<Glow>>>,
    catalog: Option<HashMap<String, PathBuf>>,
}

#[derive(Component)]
struct Lent;

fn pool(mut commands: Commands) {
    for _ in 0..STRIPS {
        commands.spawn((
            Lent,
            RectLight {
                intensity: 0.0,
                ..default()
            },
            Visibility::Hidden,
        ));
    }
    for _ in 0..BULBS {
        commands.spawn((
            Lent,
            PointLight {
                intensity: 0.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Visibility::Hidden,
        ));
    }
}

/// Every piece's glTF, by its name, from each kit's catalog.
fn catalog() -> HashMap<String, PathBuf> {
    let mut all = HashMap::default();
    let assets = crate::assets_dir();
    let Ok(groups) = std::fs::read_dir(&assets) else {
        return all;
    };
    for kit in groups
        .flatten()
        .filter_map(|group| std::fs::read_dir(group.path()).ok())
        .flatten()
        .flatten()
    {
        let Ok(text) = std::fs::read_to_string(kit.path().join("city.json")) else {
            continue;
        };
        let Ok(file) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        for (name, piece) in file["pieces"].as_object().into_iter().flatten() {
            if let Some(gltf) = piece["gltf"].as_str() {
                all.entry(name.clone()).or_insert(kit.path().join(gltf));
            }
        }
    }
    all
}

fn ask(placed: Query<&Placed, Added<Placed>>, mut glows: ResMut<Glows>) {
    if placed.is_empty() {
        return;
    }
    let Glows {
        of,
        asked,
        catalog: known,
    } = &mut *glows;
    let known = known.get_or_insert_with(catalog);
    for piece in &placed {
        if of.contains_key(&piece.piece) || asked.contains_key(&piece.piece) {
            continue;
        }
        let Some(path) = known.get(&piece.piece).cloned() else {
            of.insert(piece.piece.clone(), Vec::new());
            continue;
        };
        let task = AsyncComputeTaskPool::get().spawn(async move {
            read(&path).unwrap_or_else(|error| {
                warn!("glow: {}: {error}", path.display());
                Vec::new()
            })
        });
        asked.insert(piece.piece.clone(), task);
    }
}

fn gather(mut glows: ResMut<Glows>) {
    let Glows { of, asked, .. } = &mut *glows;
    asked.retain(|piece, task| match block_on(poll_once(task)) {
        Some(found) => {
            of.insert(piece.clone(), found);
            false
        }
        None => true,
    });
}

/// Where the lights are handed to glows each frame.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Lends;

/// A glow by the piece it is on and which of the piece's it is.
pub type GlowKey = (Entity, u16);

/// Which glows have the lights, and how far on each is.
#[derive(Resource)]
pub struct Lending {
    pub strips: Hand<GlowKey, Glow>,
    pub bulbs: Hand<GlowKey, Glow>,
    /// Lumens a light is given per unit of a glow's power.
    pub lumens: f32,
}

impl Default for Lending {
    fn default() -> Self {
        Self {
            strips: Hand::new(STRIPS),
            bulbs: Hand::new(BULBS),
            lumens: 0.0,
        }
    }
}

/// Radians off the eye's heading within which a light's reach is on screen.
const SIGHT: f32 = 0.95;

/// Whether anything a light at `at` reaches is on screen.
pub fn in_sight(eye: &GlobalTransform, at: Vec3, reach: f32) -> bool {
    let off = at - eye.translation();
    let far = off.length();
    if far <= reach {
        return true;
    }
    let off_heading = eye.forward().dot(off / far).clamp(-1.0, 1.0).acos();
    off_heading < SIGHT + (reach / far).asin()
}

fn reach(power: f32, lumens: f32, seen: f32) -> f32 {
    (power * lumens * seen / (4.0 * std::f32::consts::PI * FAINT))
        .sqrt()
        .clamp(1.0, 12.0)
}

/// The glows nearest the eye chosen for the lights every [`EVERY`], and each
/// light brought on or out toward its own every frame.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn lend(
    time: Res<Time>,
    glows: Res<Glows>,
    night: Res<Night>,
    mut lending: ResMut<Lending>,
    casting: Res<super::cast::Casting>,
    eye: Query<(&GlobalTransform, &Exposure), With<Eye>>,
    placed: Query<(
        Entity,
        &Placed,
        &GlobalTransform,
        &InheritedVisibility,
        Option<&ChildOf>,
    )>,
    (city, baked): (
        Query<(Entity, &GlobalTransform), With<super::scene::CityRoot>>,
        Option<Res<super::baked::Bounds>>,
    ),
    mut strips: Query<
        (&mut RectLight, &mut Transform, &mut Visibility),
        (With<Lent>, Without<PointLight>),
    >,
    mut bulbs: Query<
        (&mut PointLight, &mut Transform, &mut Visibility),
        (With<Lent>, Without<RectLight>),
    >,
    mut since: Local<f32>,
) {
    let Ok((eye, exposure)) = eye.single() else {
        return;
    };
    let from = eye.translation();
    // A light of this many lumens lights as a glow of this power is seen.
    let seen = 1.0 / (1.2 * 2f32.powf(exposure.ev100));
    let lumens = std::f32::consts::PI / seen * night.0 * SHARE;
    lending.lumens = lumens;
    *since += time.delta_secs();
    if *since >= EVERY {
        *since = 0.0;
        // The city's own glows in the baked volume are lit by it, not lent.
        let city = city.single().ok();
        let to_city = city.map(|(_, root)| root.affine().inverse());
        let in_baked = |on: Option<&ChildOf>, place: Vec3| {
            let (Some((root, _)), Some(to_city), Some(baked)) = (city, to_city, baked.as_ref())
            else {
                return false;
            };
            let (low, high) = baked.0;
            let local = to_city.transform_point3(place);
            on.is_some_and(|on| on.parent() == root)
                && local.cmpge(low).all()
                && local.cmple(high).all()
        };
        let (mut flat, mut round) = (Vec::new(), Vec::new());
        if lumens > 0.0 {
            for (entity, piece, at, shown, on) in &placed {
                if !shown.get() {
                    continue;
                }
                let Some(found) = glows.of.get(&piece.piece) else {
                    continue;
                };
                if found.is_empty() || at.translation().distance(from) > NEAR + 200.0 {
                    continue;
                }
                let (scale, turn, _) = at.to_scale_rotation_translation();
                for (n, glow) in found.iter().enumerate() {
                    let place = at.transform_point(glow.at);
                    let off = place.distance(from);
                    if off > NEAR || in_baked(on, place) {
                        continue;
                    }
                    let grown = scale.abs().max_element();
                    let mut world = *glow;
                    world.at = place;
                    world.face = (turn * glow.face).normalize_or_zero();
                    world.along = (turn * glow.along).normalize_or(Vec3::X);
                    world.long *= grown;
                    world.wide *= grown;
                    world.power *= grown * grown;
                    let wish = Wish {
                        key: (entity, n as u16),
                        value: world,
                        score: world.power / off.max(2.0).powi(2),
                        seen: in_sight(eye, place, reach(world.power, lumens, seen)),
                        far: off,
                    };
                    match world.face == Vec3::ZERO {
                        true => round.push(wish),
                        false => flat.push(wish),
                    }
                }
            }
        }
        lending.strips.choose(&flat);
        lending.bulbs.choose(&round);
    }
    let step = time.delta_secs();
    lending.strips.step(step);
    lending.bulbs.step(step);

    let colour = |glow: &Glow| Color::linear_rgb(glow.colour.x, glow.colour.y, glow.colour.z);
    for ((mut light, mut placed, mut shown), lit) in strips.iter_mut().zip(lending.strips.lights())
    {
        let Some((_, glow, weight)) = lit else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        *placed = Transform::from_translation(glow.at + glow.face * 0.02)
            .looking_to(glow.face, glow.face.cross(glow.along).normalize_or(Vec3::Y));
        *light = RectLight {
            color: colour(&glow),
            intensity: glow.power * lumens * weight,
            range: reach(glow.power, lumens, seen),
            width: glow.long.max(0.05),
            height: glow.wide.max(0.05),
        };
        shown.set_if_neq(Visibility::Visible);
    }
    for ((mut light, mut placed, mut shown), lit) in bulbs.iter_mut().zip(lending.bulbs.lights()) {
        let Some((key, glow, weight)) = lit else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        placed.translation = glow.at;
        light.color = colour(&glow);
        let kept = 1.0 - casting.taken(super::cast::Source::Glow(key));
        light.intensity = glow.power * lumens * weight * kept;
        light.range = reach(glow.power, lumens, seen);
        shown.set_if_neq(Visibility::Visible);
    }
}

/// The least a glowing map's brightest texel is drawn at by night: a strip
/// drawn at its daytime one or two was lost against the dark, with no halo.
pub const KINDLED: f32 = 8.0;

/// Each glowing map turned up by night to at least [`KINDLED`], and back down
/// by day. The neon the facade lights is its own (`facade.wesl`).
fn kindle(
    night: Res<Night>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut by_day: Local<HashMap<AssetId<StandardMaterial>, LinearRgba>>,
) {
    let found: Vec<_> = materials
        .iter()
        .filter(|(id, m)| {
            m.emissive_texture.is_some()
                && !by_day.contains_key(id)
                && m.emissive.to_vec3().max_element() > 0.0
        })
        .map(|(id, m)| (id, m.emissive))
        .collect();
    by_day.extend(found);
    for (id, day) in by_day.iter() {
        let top = day.to_vec3().max_element();
        let gain = 1.0 + (kindled(top) - 1.0) * night.0;
        let wanted = day.to_vec3() * gain;
        if let Some(material) = materials.get(*id)
            && material.emissive.to_vec3().distance(wanted) > top * 0.01
            && let Some(mut material) = materials.get_mut(*id)
        {
            material.emissive = LinearRgba::from_vec3(wanted);
        }
    }
}

/// A material's glow by night over its glTF's: the facade's gain, else [`kindle`]'s.
fn by_night(piece: &str, material: &str, top: f32) -> f32 {
    match super::facade::faced(piece, material) {
        true => super::facade::BY_NIGHT,
        false => kindled(top),
    }
}

fn kindled(top: f32) -> f32 {
    match top > 0.0 {
        true => (KINDLED / top).max(1.0),
        false => 1.0,
    }
}

/// A piece's brightest glows, as many as one piece lends lights to.
fn read(path: &Path) -> Result<Vec<Glow>, String> {
    let mut found = every(path)?;
    found.truncate(PER_PIECE);
    Ok(found)
}

/// A piece's glows, brightest first: its emissive faces, joined where they
/// touch.
pub fn every(path: &Path) -> Result<Vec<Glow>, String> {
    glows(path, false)
}

/// [`every`] as bright as each is drawn by night.
pub fn by_night_every(path: &Path) -> Result<Vec<Glow>, String> {
    glows(path, true)
}

fn glows(path: &Path, night: bool) -> Result<Vec<Glow>, String> {
    let piece = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let gltf: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut buffers = Vec::new();
    for buffer in gltf["buffers"].as_array().into_iter().flatten() {
        let uri = buffer["uri"].as_str().ok_or("a buffer without a file")?;
        buffers.push(std::fs::read(dir.join(uri)).map_err(|e| e.to_string())?);
    }
    let mut images: HashMap<usize, Option<Texels>> = HashMap::default();
    let mut faces = Vec::new();
    for node in gltf["nodes"].as_array().into_iter().flatten() {
        let Some(mesh) = node["mesh"].as_u64() else {
            continue;
        };
        let frame = node_frame(node);
        for primitive in gltf["meshes"][mesh as usize]["primitives"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let Some(material) = primitive["material"].as_u64() else {
                continue;
            };
            let material = &gltf["materials"][material as usize];
            let factor = floats(&material["emissiveFactor"]).unwrap_or_default();
            let strength =
                material["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"]
                    .as_f64()
                    .unwrap_or(1.0) as f32;
            let named = material["name"].as_str().unwrap_or_default();
            let emits = Vec3::from_slice(factor.get(..3).unwrap_or(&[0.0; 3])) * strength;
            let emits = match night {
                true => emits * by_night(piece, named, emits.max_element()),
                false => emits,
            };
            if emits.max_element() < LIT {
                continue;
            }
            let texture = material["emissiveTexture"]["index"].as_u64().and_then(|t| {
                let image = gltf["textures"][t as usize]["source"].as_u64()? as usize;
                images
                    .entry(image)
                    .or_insert_with(|| {
                        let uri = gltf["images"][image]["uri"].as_str()?;
                        Texels::read(&dir.join(uri))
                    })
                    .clone()
            });
            let positions = accessor(&gltf, &buffers, &primitive["attributes"]["POSITION"])?;
            let uvs = match texture {
                Some(_) => Some(accessor(
                    &gltf,
                    &buffers,
                    &primitive["attributes"]["TEXCOORD_0"],
                )?),
                None => None,
            };
            let order: Vec<usize> = match primitive["indices"].as_u64() {
                Some(_) => indices(&gltf, &buffers, &primitive["indices"])?,
                None => (0..positions.len()).collect(),
            };
            for tri in order.as_chunks::<3>().0 {
                let tri = *tri;
                let corners = tri.map(|k| frame.transform_point3(Vec3::from_slice(&positions[k])));
                let colour = match (&texture, &uvs) {
                    (Some(texels), Some(uvs)) => {
                        let uv = tri.iter().map(|&k| Vec2::from_slice(&uvs[k])).sum::<Vec2>() / 3.0;
                        emits * texels.at(uv)
                    }
                    _ => emits,
                };
                if colour.max_element() < LIT {
                    continue;
                }
                faces.push((corners, colour));
            }
        }
    }
    Ok(join(&faces))
}

/// Faces sharing a corner as one glow each.
fn join(faces: &[([Vec3; 3], Vec3)]) -> Vec<Glow> {
    let mut parent: Vec<usize> = (0..faces.len()).collect();
    fn root(parent: &mut [usize], mut k: usize) -> usize {
        while parent[k] != k {
            parent[k] = parent[parent[k]];
            k = parent[k];
        }
        k
    }
    let mut corner: HashMap<[i32; 3], usize> = HashMap::default();
    for (k, (corners, _)) in faces.iter().enumerate() {
        for c in corners {
            let key = (*c * 20.0).round().as_ivec3().to_array();
            match corner.get(&key) {
                Some(&other) => {
                    let (a, b) = (root(&mut parent, k), root(&mut parent, other));
                    parent[a] = b;
                }
                None => {
                    corner.insert(key, k);
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::default();
    for k in 0..faces.len() {
        let r = root(&mut parent, k);
        groups.entry(r).or_default().push(k);
    }
    let mut glows: Vec<Glow> = groups
        .values()
        .filter_map(|members| {
            let (mut area, mut light, mut middle, mut facing, mut tilt) =
                (0.0, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, 0.0);
            for &k in members {
                let ([a, b, c], colour) = faces[k];
                let cross = (b - a).cross(c - a);
                let size = cross.length() * 0.5;
                area += size;
                light += colour * size;
                middle += (a + b + c) / 3.0 * size;
                facing += cross * 0.5;
                tilt += size;
            }
            if area <= 1e-5 {
                return None;
            }
            middle /= area;
            let mut spread = Mat3::ZERO;
            for &k in members {
                for c in faces[k].0 {
                    let d = c - middle;
                    spread += Mat3::from_cols(d * d.x, d * d.y, d * d.z);
                }
            }
            let along = longest(spread);
            let (mut lo, mut hi, mut side) = (f32::MAX, f32::MIN, 0.0f32);
            let across = facing.normalize_or_zero().cross(along).normalize_or_zero();
            for &k in members {
                for c in faces[k].0 {
                    let d = c - middle;
                    lo = lo.min(d.dot(along));
                    hi = hi.max(d.dot(along));
                    side = side.max(d.dot(across).abs());
                }
            }
            let flat = facing.length() / tilt > FLAT;
            Some(Glow {
                at: middle,
                face: match flat {
                    true => facing.normalize(),
                    false => Vec3::ZERO,
                },
                along,
                long: (hi - lo).max(0.05),
                wide: (side * 2.0).max(0.05),
                colour: (light / area / (light / area).max_element()),
                power: (light / area).max_element() * area,
            })
        })
        .collect();
    glows.sort_by(|a, b| b.power.total_cmp(&a.power));
    glows
}

/// The longest way of a spread of points, by a few rounds of power iteration.
fn longest(spread: Mat3) -> Vec3 {
    let mut way = Vec3::new(0.57, 0.58, 0.59);
    for _ in 0..16 {
        way = (spread * way).normalize_or(Vec3::X);
    }
    way
}

fn node_frame(node: &Value) -> Mat4 {
    if let Some(m) = floats(&node["matrix"]).filter(|m| m.len() == 16) {
        return Mat4::from_cols_slice(&m);
    }
    let t = floats(&node["translation"]).map_or(Vec3::ZERO, |v| Vec3::from_slice(&v));
    let r = floats(&node["rotation"]).map_or(Quat::IDENTITY, |v| Quat::from_slice(&v));
    let s = floats(&node["scale"]).map_or(Vec3::ONE, |v| Vec3::from_slice(&v));
    Mat4::from_scale_rotation_translation(s, r, t)
}

fn floats(value: &Value) -> Option<Vec<f32>> {
    value.as_array().map(|all| {
        all.iter()
            .filter_map(Value::as_f64)
            .map(|v| v as f32)
            .collect()
    })
}

/// An accessor's bytes and how they are laid out.
fn view<'a>(
    gltf: &Value,
    buffers: &'a [Vec<u8>],
    at: &Value,
) -> Result<(&'a [u8], usize, usize, u64, usize), String> {
    let accessor = &gltf["accessors"][at.as_u64().ok_or("no accessor")? as usize];
    let view = &gltf["bufferViews"][accessor["bufferView"].as_u64().ok_or("no view")? as usize];
    let buffer = buffers
        .get(view["buffer"].as_u64().unwrap_or(0) as usize)
        .ok_or("no buffer")?;
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize
        + accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
    let kind = accessor["componentType"].as_u64().unwrap_or(5126);
    let parts = match accessor["type"].as_str() {
        Some("VEC2") => 2,
        Some("VEC3") => 3,
        Some("VEC4") => 4,
        _ => 1,
    };
    let size = match kind {
        5121 => 1,
        5123 => 2,
        _ => 4,
    };
    let stride = view["byteStride"]
        .as_u64()
        .map_or(size * parts, |s| s as usize);
    let count = accessor["count"].as_u64().unwrap_or(0) as usize;
    let end = start + stride * count.saturating_sub(1) + size * parts;
    let bytes = buffer
        .get(start..end)
        .ok_or("an accessor past its buffer")?;
    Ok((bytes, stride, count, kind, parts))
}

fn accessor(gltf: &Value, buffers: &[Vec<u8>], at: &Value) -> Result<Vec<Vec<f32>>, String> {
    let (bytes, stride, count, kind, parts) = view(gltf, buffers, at)?;
    if kind != 5126 {
        return Err(format!("component type {kind} read as floats"));
    }
    Ok((0..count)
        .map(|k| {
            (0..parts)
                .map(|p| {
                    let o = k * stride + p * 4;
                    f32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]])
                })
                .collect()
        })
        .collect())
}

fn indices(gltf: &Value, buffers: &[Vec<u8>], at: &Value) -> Result<Vec<usize>, String> {
    let (bytes, stride, count, kind, _) = view(gltf, buffers, at)?;
    Ok((0..count)
        .map(|k| {
            let o = k * stride;
            match kind {
                5121 => bytes[o] as usize,
                5123 => u16::from_le_bytes([bytes[o], bytes[o + 1]]) as usize,
                _ => u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]])
                    as usize,
            }
        })
        .collect())
}

/// An emissive map, small, linear.
#[derive(Clone)]
struct Texels {
    size: UVec2,
    rgb: std::sync::Arc<Vec<Vec3>>,
}

/// The widest of a map's levels read.
const TEXELS: u32 = 256;

impl Texels {
    /// A Basis UASTC KTX2's first level no wider than [`TEXELS`], by way of BC1:
    /// the transcoder's plain pixels crash it.
    fn read(path: &Path) -> Option<Self> {
        use basis_universal::{
            DecodeFlags, LowLevelUastcTranscoder, SliceParametersUastc, TranscoderBlockFormat,
        };
        use std::io::Read;
        let bytes = std::fs::read(path).ok()?;
        let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        let long =
            |at: usize| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?) as usize);
        let (width, height, levels, packed) = (word(20)?, word(24)?, word(40)?.max(1), word(44)?);
        let level = (0..levels)
            .find(|&l| (width >> l).max(1) <= TEXELS)
            .unwrap_or(levels - 1);
        let entry = 80 + level as usize * 24;
        let (start, length) = (long(entry)?, long(entry + 8)?);
        let mut data = bytes.get(start..start + length)?.to_vec();
        if packed == 2 {
            let mut cursor = std::io::Cursor::new(data);
            let mut decoder = ruzstd::decoding::StreamingDecoder::new(&mut cursor).ok()?;
            let mut out = Vec::new();
            decoder.read_to_end(&mut out).ok()?;
            data = out;
        } else if packed != 0 {
            return None;
        }
        let (w, h) = ((width >> level).max(1), (height >> level).max(1));
        let (bx, by) = (w.div_ceil(4), h.div_ceil(4));
        let blocks = LowLevelUastcTranscoder::new()
            .transcode_slice(
                &data,
                SliceParametersUastc {
                    num_blocks_x: bx,
                    num_blocks_y: by,
                    has_alpha: false,
                    original_width: w,
                    original_height: h,
                },
                DecodeFlags::empty(),
                TranscoderBlockFormat::BC1,
            )
            .ok()?;
        let mut rgb = vec![Vec3::ZERO; (w * h) as usize];
        for (n, block) in blocks.as_chunks::<8>().0.iter().enumerate() {
            let (x0, y0) = ((n as u32 % bx) * 4, (n as u32 / bx) * 4);
            let ends = [0, 2].map(|o| {
                let c = u16::from_le_bytes([block[o], block[o + 1]]);
                Vec3::new(
                    ((c >> 11) & 31) as f32 / 31.0,
                    ((c >> 5) & 63) as f32 / 63.0,
                    (c & 31) as f32 / 31.0,
                )
            });
            let picks = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
            for k in 0..16 {
                let (x, y) = (x0 + k % 4, y0 + k / 4);
                if x >= w || y >= h {
                    continue;
                }
                let c = match (picks >> (2 * k)) & 3 {
                    0 => ends[0],
                    1 => ends[1],
                    2 => ends[0].lerp(ends[1], 1.0 / 3.0),
                    _ => ends[0].lerp(ends[1], 2.0 / 3.0),
                };
                rgb[(y * w + x) as usize] = c.powf(2.2);
            }
        }
        (rgb.len() >= (w * h) as usize).then(|| Self {
            size: UVec2::new(w, h),
            rgb: std::sync::Arc::new(rgb),
        })
    }

    fn at(&self, uv: Vec2) -> Vec3 {
        let wrapped = uv - uv.floor();
        let p = (wrapped * self.size.as_vec2())
            .as_uvec2()
            .min(self.size - 1);
        self.rgb[(p.y * self.size.x + p.x) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_faces_sharing_an_edge_are_one_glow_along_its_length() {
        let colour = Vec3::splat(4.0);
        let faces = [
            (
                [
                    Vec3::ZERO,
                    Vec3::new(2.0, 0.0, 0.0),
                    Vec3::new(2.0, 0.1, 0.0),
                ],
                colour,
            ),
            (
                [
                    Vec3::ZERO,
                    Vec3::new(2.0, 0.1, 0.0),
                    Vec3::new(0.0, 0.1, 0.0),
                ],
                colour,
            ),
            (
                [
                    Vec3::splat(9.0),
                    Vec3::new(9.5, 9.0, 9.0),
                    Vec3::new(9.0, 9.5, 9.0),
                ],
                colour,
            ),
        ];
        let glows = join(&faces);
        assert_eq!(glows.len(), 2);
        let strip = glows.iter().find(|g| g.long > 1.0).unwrap();
        assert!((strip.long - 2.0).abs() < 0.01, "{}", strip.long);
        assert!(strip.along.x.abs() > 0.99);
        assert!(strip.face.z.abs() > 0.99);
    }
}
