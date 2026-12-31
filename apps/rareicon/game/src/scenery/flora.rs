//! Flora as sprites rather than a tilemap layer, since a plant needs more than
//! a 16px tile. Cost is kept down by one atlas, one parent entity per chunk,
//! batched spawns, no per-frame systems, and a tighter stream radius than the
//! ground. Placement is a pure function of world position, so server and
//! client agree without sending it.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::Image;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;

use crate::GameSet;
use crate::actor::player::Player;
use crate::world::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
use crate::world::forge::Pending;
use crate::world::scatter::{Restream, Scatter, Spread, viewed_from, widen};
use crate::world::terrain::{hash, lerp, unit};

/// Canvas in pixels: a tile and a half wide, two tiles tall.
pub const SPRITE_WIDTH: u32 = 24;
pub const SPRITE_HEIGHT: u32 = 32;

/// Not the bottom row: a leaf sweeping down from the base needs room.
const FOOT: i32 = 3;

/// Chebyshev radius in chunks. Tighter than the ground's: plants only have to
/// exist where they can be seen.
const FLORA_RADIUS: i32 = 1;

/// Above the footprints. The sort key wraps every [`SORT_PERIOD`] tiles
/// instead of following the camera, which would need a per-frame system; at
/// the wrap two things sort the wrong way round.
pub const FLORA_Z: f32 = 2.0;
pub const FLORA_SORT: f32 = 0.001;

/// Tiles before the draw order wraps. The band `SORT_PERIOD * FLORA_SORT` must
/// stay between the ground and the overlay (2.0..10.0), and the period must
/// beat the tallest sorted thing (a tree) or seams show often.
pub const SORT_PERIOD: i32 = 4096;

/// Keeps the seam away from tile zero, where the player spawns.
const SEAM_OFFSET: i32 = SORT_PERIOD / 2;

/// Same scheme as [`sort_z`], so characters and plants interleave. Wraps as
/// described at [`SEAM_OFFSET`].
pub fn sort_z_at(world_y: f32) -> f32 {
    let tile = (world_y / TILE_SIZE as f32).floor() as i32;
    let origin = (tile + SEAM_OFFSET).div_euclid(SORT_PERIOD) * SORT_PERIOD - SEAM_OFFSET;
    let row = world_y / TILE_SIZE as f32 - origin as f32;
    FLORA_Z + (SORT_PERIOD as f32 - row) * FLORA_SORT
}

/// Darker than any grass green, or a stalk vanishes over dark ground.
pub const STEM: [u8; 3] = [58, 88, 56];
pub const STEM_LIT: [u8; 3] = [82, 120, 68];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ink {
    Petal,
    Shade,
    /// Always up and to the left.
    Glint,
    Heart,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Head {
    Bloom,
    Bud,
    Star,
    Spike,
    Bell,
}

/// Lit and shaded sides derive from the petal via [`glint`] and [`shade`], so
/// every kind is lit the same way.
#[derive(Clone, Copy, Debug)]
pub struct Flower {
    /// Row in `docs/itemdb`, which names the flower.
    pub key: rareicon_world::items::ItemKey,
    /// Node name in `docs/mapdb`: what stands there to be picked, as opposed to
    /// [`Flower::key`], what picking it produces.
    pub node: &'static str,
    pub petal: [u8; 3],
    pub heart: [u8; 3],
    pub head: Head,
    /// Pixels, before the variant nudges it.
    pub stem: i32,
}

impl Flower {
    pub fn name(self) -> &'static str {
        rareicon_world::items::get(self.key).name.as_str()
    }

    pub fn ink(self, ink: Ink) -> [u8; 3] {
        match ink {
            Ink::Petal => self.petal,
            Ink::Shade => shade(self.petal),
            Ink::Glint => glint(self.petal),
            Ink::Heart => self.heart,
        }
    }
}

/// Five because kinds come from a slow banded field, and each band must be
/// wide enough to walk across.
pub const FLOWERS: [Flower; 5] = [
    // Off-white: a petal at the top of the range leaves no room for a highlight.
    Flower {
        node: "flower-daisy",
        key: kbve_registry::item::DAISY,
        petal: [214, 218, 205],
        heart: [214, 176, 72],
        head: Head::Star,
        stem: 12,
    },
    Flower {
        node: "flower-buttercup",
        key: kbve_registry::item::BUTTERCUP,
        petal: [226, 190, 68],
        heart: [198, 154, 50],
        head: Head::Bud,
        stem: 10,
    },
    Flower {
        node: "flower-poppy",
        key: kbve_registry::item::FIELD_POPPY,
        petal: [184, 66, 58],
        heart: [92, 48, 48],
        head: Head::Bloom,
        stem: 14,
    },
    Flower {
        node: "flower-cornflower",
        key: kbve_registry::item::CORNFLOWER,
        petal: [96, 110, 178],
        heart: [140, 152, 206],
        head: Head::Spike,
        stem: 13,
    },
    Flower {
        node: "flower-clover",
        key: kbve_registry::item::RED_CLOVER,
        petal: [206, 146, 170],
        heart: [244, 232, 236],
        head: Head::Bell,
        stem: 8,
    },
];

/// Enough that shape traits (lean, height, leaves, bud, shoots) do not lock
/// together. Sprites are not array layers, so the 256 tileset cap does not
/// apply.
pub const VARIANTS: u32 = 16;

pub const DRAWINGS: u32 = FLOWERS.len() as u32 * VARIANTS;

/// Shade and glint pull towards a cool and a warm colour rather than black and
/// white; scaling channels reads as dimmed light, not shadow.
const SHADE_TOWARDS: [u8; 3] = [38, 28, 44];
const GLINT_TOWARDS: [u8; 3] = [255, 250, 236];
const SHADE_PULL: f32 = 0.42;
const GLINT_PULL: f32 = 0.42;

pub fn shade(rgb: [u8; 3]) -> [u8; 3] {
    mix(rgb, SHADE_TOWARDS, SHADE_PULL)
}

pub fn glint(rgb: [u8; 3]) -> [u8; 3] {
    mix(rgb, GLINT_TOWARDS, GLINT_PULL)
}

/// Mixed in sRGB on purpose: this mimics picking palette swatches, not blending
/// light.
fn mix(from: [u8; 3], to: [u8; 3], t: f32) -> [u8; 3] {
    let mut out = [0u8; 3];
    for (channel, value) in out.iter_mut().enumerate() {
        *value = lerp(from[channel] as f32, to[channel] as f32, t).round() as u8;
    }
    out
}

// -- where plants grow ------------------------------------------------------

/// Separate salts per decision; one hash would tie them (every poppy leaning
/// the same way).
const VARIANT_SALT: IVec2 = IVec2::new(-1657, 2749);
const PLACE_SALT: IVec2 = IVec2::new(3301, 8527);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Plant {
    pub drawing: u32,
    /// World units.
    pub at: Vec2,
}

/// The tile is a plot, not a position: centred plants show the 16px grid as
/// rows.
pub fn plant_at(tile: IVec2) -> Option<Plant> {
    if !rareicon_world::props::has_plant(tile) {
        return None;
    }

    let species = species_at(tile);
    let variant = hash(tile + VARIANT_SALT) % VARIANTS;

    // Plants are drawn with margin, so even one at the tile edge clears its
    // neighbour.
    let place = hash(tile + PLACE_SALT);
    let offset = Vec2::new(
        unit(place) * TILE_SIZE as f32,
        unit(place.rotate_left(16)) * TILE_SIZE as f32,
    );

    Some(Plant {
        drawing: species * VARIANTS + variant,
        at: tile.as_vec2() * TILE_SIZE as f32 + offset,
    })
}

/// The world crate's, so the server names the flower it pays for.
fn species_at(tile: IVec2) -> u32 {
    rareicon_world::yields::flower_species_at(tile) as u32
}

// -- what a plant looks like ------------------------------------------------

/// A head is overlapping petals, not an outline: an outline reads as a shaded
/// ball.
#[derive(Clone, Copy)]
struct Petal {
    at: Vec2,
    radius: f32,
}

/// Rings are spun per variant so silhouettes differ, not just positions.
fn petals(head: Head, variant: u32) -> (Vec<Petal>, f32) {
    let spin = choice(variant, 30) * std::f32::consts::TAU;

    // A ring of `count` petals, `squash` flattening it vertically.
    let ring = |count: u32, reach: f32, radius: f32, squash: f32| {
        (0..count)
            .map(|i| {
                let angle = spin + i as f32 / count as f32 * std::f32::consts::TAU;
                Petal {
                    at: Vec2::new(angle.cos() * reach, angle.sin() * reach * squash),
                    radius,
                }
            })
            .collect::<Vec<_>>()
    };

    match head {
        Head::Star => (ring(7, 3.0, 1.7, 0.85), 2.5),
        // One petal fills the middle so the centre does not read as a hole.
        Head::Bloom => {
            let mut petals = ring(5, 2.1, 2.7, 0.95);
            petals.push(Petal {
                at: Vec2::ZERO,
                radius: 2.2,
            });
            (petals, 2.5)
        }
        Head::Bell => (ring(9, 2.5, 1.5, 0.55), 1.5),
        // A bud has no ring to spin, so its tilt and floret sizes come from the
        // variant instead, or every bud of a kind is identical.
        Head::Bud => {
            let tilt = (choice(variant, 32) - 0.5) * 1.4;
            (
                vec![
                    Petal {
                        at: Vec2::new(tilt * 0.4, 0.0),
                        radius: 1.5 + choice(variant, 33) * 0.6,
                    },
                    Petal {
                        at: Vec2::new(tilt, 1.7 + choice(variant, 34) * 0.9),
                        radius: 1.2 + choice(variant, 35) * 0.6,
                    },
                ],
                1.0,
            )
        }
        // The stagger is the character; a straight column reads as a dash.
        Head::Spike => (
            (0..5)
                .map(|i| Petal {
                    at: Vec2::new((choice(variant, 31 + i) - 0.5) * 2.6, i as f32 * 1.7),
                    radius: 1.8 - i as f32 * 0.14,
                })
                .collect(),
            1.0,
        ),
    }
}

/// Applied per petal, not per head, so a ring gets a ring of highlights.
const LIGHT_BIAS: f32 = 0.34;

/// Seams are drawn in the shade colour so overlapping petals do not merge.
const SEAM: f32 = 0.16;

/// Built bottom-up from the ground, emitted top-down as a texture.
fn draw(flower: Flower, variant: u32) -> Vec<[u8; 4]> {
    // Transparent black, not a transparent colour: filtering blends colour
    // regardless of alpha and would halo every stem.
    let (w, h) = (SPRITE_WIDTH as usize, SPRITE_HEIGHT as usize);
    let mut canvas = vec![[0u8; 4]; w * h];
    let mut put = |x: i32, y: i32, rgb: [u8; 3]| {
        if (0..w as i32).contains(&x) && (0..h as i32).contains(&y) {
            canvas[y as usize * w + x as usize] = [rgb[0], rgb[1], rgb[2], 255];
        }
    };

    let stalk = Stalk::grow(flower, variant);

    // Order matters: each layer draws over the one before.
    draw_stem(&mut put, &stalk);
    draw_leaves(&mut put, &stalk, variant);
    draw_branches(&mut put, &stalk, flower, variant);

    let head = if choice(variant, 3) > 0.74 {
        Head::Bud
    } else {
        flower.head
    };

    let top = stalk.top();
    draw_sepals(&mut put, top, sepal_reach(head));
    draw_head(&mut put, flower, head, variant, top.0, top.1);

    // Bottom-up buffer, top-down texture. Getting this wrong still passes every
    // colour and coverage test.
    canvas
        .chunks(SPRITE_WIDTH as usize)
        .rev()
        .flatten()
        .copied()
        .collect()
}

/// The head reaches about five pixels past the stalk top, and a sprite is
/// clipped at its border.
const LEAN_LIMIT: f32 = 5.0;

/// A step can move more than one pixel on an axis; plotting points alone
/// leaves gaps.
fn stroke(
    put: &mut impl FnMut(i32, i32, [u8; 3]),
    from: (i32, i32),
    to: (i32, i32),
    colour: [u8; 3],
) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let steps = dx.abs().max(dy.abs()).max(1);
    for step in 0..=steps {
        put(
            from.0 + dx * step / steps,
            from.1 + dy * step / steps,
            colour,
        );
    }
}

/// Leaves, branches and head all read the stalk's pixel from here so they meet
/// it exactly.
struct Stalk {
    height: i32,
    /// Scaled curve coefficients: a linear lean and a quadratic bend.
    lean: f32,
    bend: f32,
}

impl Stalk {
    fn grow(flower: Flower, variant: u32) -> Self {
        let height = flower.stem + (choice(variant, 1) * 7.0) as i32 - 3;
        let lean = choice(variant, 0) * 2.0 - 1.0;
        let bend = choice(variant, 2) * 2.4 - 1.2;

        // Scaled rather than clamped: clamping the position kinks a hard-leaning stalk
        // straight up near the top.
        let mut stalk = Stalk {
            height,
            lean: lean * 3.0,
            bend: bend * 3.0,
        };
        let wander = (0..=height)
            .map(|step| stalk.offset(step).abs())
            .fold(0.0, f32::max);
        if wander > LEAN_LIMIT {
            let rein = LEAN_LIMIT / wander;
            stalk.lean *= rein;
            stalk.bend *= rein;
        }
        stalk
    }

    fn offset(&self, step: i32) -> f32 {
        let t = step as f32 / self.height.max(1) as f32;
        self.lean * t + self.bend * t * t
    }

    fn at(&self, step: i32) -> (i32, i32) {
        (
            SPRITE_WIDTH as i32 / 2 + self.offset(step).round() as i32,
            FOOT + step,
        )
    }

    fn top(&self) -> (i32, i32) {
        self.at(self.height)
    }
}

/// Two pixels at the foot so it survives against fringed grass and can be
/// shaded across; tapers to one near the top.
const STEM_WIDTH: i32 = 2;
const TAPER: f32 = 0.72;

/// Lit left, shaded right, matching the heads.
fn draw_stem(put: &mut impl FnMut(i32, i32, [u8; 3]), stalk: &Stalk) {
    let mut lit = stalk.at(0);
    let mut dark = (lit.0 + 1, lit.1);

    for step in 0..=stalk.height {
        let at = stalk.at(step);
        stroke(put, lit, at, STEM_LIT);
        lit = at;

        // The shaded side stops early so the stalk tapers into the sepals.
        if (step as f32) < stalk.height as f32 * TAPER {
            let side = (at.0 + STEM_WIDTH - 1, at.1);
            stroke(put, dark, side, STEM);
            dark = side;
        }
    }

    for step in 0..(stalk.height / 4).clamp(1, 3) {
        let at = stalk.at(step);
        put(at.0 - 1, at.1, STEM);
    }
}

/// None, one or two, at different heights on opposite sides; level and matched
/// reads as a candelabra.
fn draw_branches(
    put: &mut impl FnMut(i32, i32, [u8; 3]),
    stalk: &Stalk,
    flower: Flower,
    variant: u32,
) {
    let shoots = match choice(variant, 4) {
        pick if pick > 0.70 => 2,
        pick if pick > 0.32 => 1,
        _ => 0,
    };
    let first = if choice(variant, 5) < 0.5 { 1 } else { -1 };

    for shoot in 0..shoots {
        let side = if shoot == 0 { first } else { -first };
        let fork = (stalk.height * 2 / 5 + shoot * 3).clamp(1, (stalk.height - 2).max(1));
        let reach = 2 + (choice(variant, 6 + shoot as u32) * 3.0) as i32;
        let root = stalk.at(fork);

        let mut tip = root;
        for step in 1..=reach {
            let next = (root.0 + side * step, root.1 + step);
            stroke(put, tip, next, if step == reach { STEM_LIT } else { STEM });
            tip = next;
        }
        draw_sepals(put, tip, 1);
        draw_head(
            put,
            flower,
            Head::Bud,
            variant ^ (7 * shoot as u32),
            tip.0,
            tip.1,
        );
    }
}

/// Wider heads need a wider cup, or the head looks balanced on a point.
fn sepal_reach(head: Head) -> i32 {
    match head {
        Head::Bloom | Head::Star => 2,
        Head::Bell | Head::Spike => 2,
        Head::Bud => 1,
    }
}

fn draw_sepals(put: &mut impl FnMut(i32, i32, [u8; 3]), top: (i32, i32), reach: i32) {
    put(top.0, top.1, STEM_LIT);

    for side in [-1, 1] {
        for step in 1..=reach {
            put(
                top.0 + side * step,
                top.1 + step - 1,
                if side < 0 { STEM_LIT } else { STEM },
            );
        }
    }
}

fn draw_leaves(put: &mut impl FnMut(i32, i32, [u8; 3]), stalk: &Stalk, variant: u32) {
    let stem = stalk.height;
    let leaves = match choice(variant, 8) {
        pick if pick > 0.80 => 0,
        pick if pick > 0.42 => 1,
        _ => 2,
    };
    let sweep = if choice(variant, 9) < 0.5 { 1 } else { -1 };

    for leaf in 0..leaves {
        let side = if leaf == 0 { sweep } else { -sweep };
        let from = 1 + (choice(variant, 10 + leaf) * (stem / 2).max(1) as f32) as i32;
        let length = 4 + (choice(variant, 12 + leaf) * 4.0) as i32;
        let (root, foot_y) = stalk.at(from);
        // From the shaded right edge, so a leaf meets the two-pixel stalk rather than
        // starting inside it.
        let root = if side > 0 {
            root + STEM_WIDTH - 1
        } else {
            root
        };

        // Connected stroke: y can jump two rows per step and detach the tip.
        let mut previous = (root, foot_y);
        for step in 1..=length {
            let t = step as f32 / length as f32;
            let at = (
                root + side * step,
                foot_y + (t * t * length as f32 * 0.7).round() as i32,
            );
            // The dark tip is what tapers the blade.
            let colour = if step == length { STEM } else { STEM_LIT };
            stroke(put, previous, at, colour);
            if step * 3 < length * 2 {
                put(at.0, at.1 - 1, STEM);
            }
            previous = at;
        }
    }
}

/// Each pixel goes to its nearest petal in that petal's radii, giving notched
/// silhouettes, seams and per-petal shading in one pass. Light is always from
/// the upper left.
fn draw_head(
    put: &mut impl FnMut(i32, i32, [u8; 3]),
    flower: Flower,
    head: Head,
    variant: u32,
    cx: i32,
    cy: i32,
) {
    let (petals, lift) = petals(head, variant);
    let cy = cy + lift.round() as i32;

    let reach = petals
        .iter()
        .map(|petal| petal.at.length() + petal.radius)
        .fold(0.0, f32::max)
        .ceil() as i32;

    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let point = Vec2::new(dx as f32, dy as f32);

            // In radii.
            let (mut best, mut second, mut which) = (f32::MAX, f32::MAX, 0);
            for (index, petal) in petals.iter().enumerate() {
                let distance = point.distance(petal.at) / petal.radius;
                if distance < best {
                    second = best;
                    best = distance;
                    which = index;
                } else if distance < second {
                    second = distance;
                }
            }

            if best > 1.0 {
                continue;
            }

            let petal = petals[which];
            let local = point - petal.at;
            // Normalised so the bias means the same on any petal size.
            let facing = (local.y - local.x) / (petal.radius * std::f32::consts::SQRT_2);

            let ink = if second - best < SEAM {
                Ink::Shade
            } else if facing > LIGHT_BIAS {
                Ink::Glint
            } else if facing < -LIGHT_BIAS {
                Ink::Shade
            } else {
                Ink::Petal
            };
            put(cx + dx, cy + dy, flower.ink(ink));
        }
    }

    draw_center(put, flower, head, cx, cy);
}

/// Zero for heads made of florets or closed; a disk there reads as an eye.
fn center_radius(head: Head) -> f32 {
    match head {
        Head::Star => 1.6,
        Head::Bloom => 1.3,
        Head::Spike | Head::Bell | Head::Bud => 0.0,
    }
}

/// Drawn after the petals so it keeps its own colour.
fn draw_center(
    put: &mut impl FnMut(i32, i32, [u8; 3]),
    flower: Flower,
    head: Head,
    cx: i32,
    cy: i32,
) {
    let radius = center_radius(head);
    if radius <= 0.0 {
        return;
    }

    let reach = radius.ceil() as i32;
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            if (dx * dx + dy * dy) as f32 > radius * radius {
                continue;
            }
            let ink = if dy - dx > 1 { Ink::Glint } else { Ink::Heart };
            put(cx + dx, cy + dy, flower.ink(ink));
        }
    }
}

/// Independent per `n`, or traits tie together (every left-leaning plant
/// short).
fn choice(variant: u32, n: u32) -> f32 {
    unit(hash(IVec2::new(
        variant as i32 + 977 * n as i32,
        613 * n as i32 - 41,
    )))
}

/// One material for every plant so they batch; sway is computed in the vertex
/// shader, so there is no per-instance data or per-frame system.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct WindMaterial {
    /// Sway in world units, wave speed, wavelength across the world, and gust
    /// strength.
    #[uniform(0)]
    pub wind: Vec4,
    #[texture(1)]
    #[sampler(2)]
    pub atlas: Handle<Image>,
    /// Screen texels to a tile across the screen, in `x`, which a plant's foot
    /// is snapped to; it moves with the zoom. How much of the contact shadow
    /// the light leaves, in `y`.
    #[uniform(3)]
    pub grid: Vec4,
}

impl Material for WindMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        // Blended only for the shadow, which must darken whatever ground it lands on.
        AlphaMode::Blend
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

/// Put together at startup: the view's constants go in front of the source.
const SHADER: Handle<Shader> = uuid_handle!("8d2e6f14-3a5b-4c7d-9e01-6b4f2a8c5d37");

/// In the order the shader reads them, sway and gust at full strength; the
/// shader scales both by [`crate::scenery::wind::strength_at`]. Small: large
/// sway reads as a gale and softens the resampled sprite.
const WIND: Vec4 = Vec4::new(1.6, 1.4, 0.018, 0.55);

/// Near-black: pure black reads as a hole in the screen.
pub const OUTLINE: [u8; 3] = [14, 12, 18];

/// A contact shadow, not a cast one (the world has no sun direction). Drawn
/// part-transparent so one colour works over every ground tile.
const SHADOW: [u8; 3] = [24, 34, 26];
const SHADOW_ALPHA: u8 = 70;

/// Pool width against the plant, flatness, and push away from the light.
/// Sized from the plant so it does not read as a decal; pushed lower-right,
/// away from the upper-left light.
const SHADOW_SPREAD: f32 = 0.62;
const SHADOW_FLATTEN: f32 = 0.42;
const SHADOW_NUDGE: i32 = 1;

/// Pixels. Only `FOOT` rows sit below the foot before the cell border.
const SHADOW_MAX_DEPTH: f32 = 2.0;

/// Edge wander off a true ellipse (two harmonics), and drift towards the lean.
const SHADOW_WANDER: f32 = 0.20;
const SHADOW_DRIFT: f32 = 0.45;

/// Both keep the pool inside its atlas cell; cells are packed edge to edge.
const SHADOW_MAX_RADIUS: f32 = 6.0;
const SHADOW_MAX_DRIFT: i32 = 2;

pub struct Drawing {
    /// The plain mesh, and the same drawing ringed in [`OUTLINE`].
    pub plain: Handle<Mesh>,
    pub outlined: Handle<Mesh>,
    /// World units, per drawing rather than per canvas: plants vary from eight to
    /// twenty-six pixels on a fixed canvas.
    pub top: f32,
}

/// Every drawing appears twice, plain and ringed, so selection is a mesh-handle
/// swap and the batch holds.
pub fn build_atlas(
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
) -> (Handle<Image>, Vec<Drawing>) {
    let (cols, rows) = (VARIANTS as usize * 2, FLOWERS.len());
    let (w, h) = (cols * SPRITE_WIDTH as usize, rows * SPRITE_HEIGHT as usize);
    let mut atlas = vec![[0u8; 4]; w * h];
    let mut drawings = Vec::with_capacity(DRAWINGS as usize);

    let cell = |column: usize, row: usize| {
        let min = Vec2::new(
            (column * SPRITE_WIDTH as usize) as f32 / w as f32,
            (row * SPRITE_HEIGHT as usize) as f32 / h as f32,
        );
        (
            min,
            min + Vec2::new(
                SPRITE_WIDTH as f32 / w as f32,
                SPRITE_HEIGHT as f32 / h as f32,
            ),
        )
    };

    for (species, flower) in FLOWERS.iter().enumerate() {
        for variant in 0..VARIANTS as usize {
            let plant = draw(*flower, variant as u32);
            // Ringed from the plant alone, so the shadow is not outlined too.
            let ringed = outline(&plant);
            let shade = shadow(&plant, (species * VARIANTS as usize + variant) as u32);
            let (plain, ringed) = (over(&shade, &plant), over(&shade, &ringed));

            // Plain on the left half of the row, ringed on the right.
            for (half, pixels) in [(0, &plain), (VARIANTS as usize, &ringed)] {
                for y in 0..SPRITE_HEIGHT as usize {
                    for x in 0..SPRITE_WIDTH as usize {
                        let into = (species * SPRITE_HEIGHT as usize + y) * w
                            + (half + variant) * SPRITE_WIDTH as usize
                            + x;
                        atlas[into] = pixels[y * SPRITE_WIDTH as usize + x];
                    }
                }
            }

            let top = drawn_height(*flower, variant as u32);

            let (plain_min, plain_max) = cell(variant, species);
            let (ring_min, ring_max) = cell(VARIANTS as usize + variant, species);
            drawings.push(Drawing {
                plain: meshes.add(quad(plain_min, plain_max, top)),
                outlined: meshes.add(quad(ring_min, ring_max, top)),
                top,
            });
        }
    }

    let image = Image::new(
        Extent3d {
            width: w as u32,
            height: h as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        atlas.into_iter().flatten().collect(),
        // The palette is sRGB bytes, and this format makes the shader read them so.
        TextureFormat::Rgba8UnormSrgb,
        // Never read back, so the CPU copy can go after upload.
        RenderAssetUsages::RENDER_WORLD,
    );

    (images.add(image), drawings)
}

pub fn drawn_height(flower: Flower, variant: u32) -> f32 {
    let plant = draw(flower, variant);
    let highest = plant
        .iter()
        .position(|pixel| pixel[3] == 255)
        .map_or(0, |index| index / SPRITE_WIDTH as usize);
    (SPRITE_HEIGHT as usize - highest) as f32 - FOOT as f32
}

/// Sits below the foot, where sway weight is nil, so it stays planted without
/// a second entity.
fn shadow(plant: &[[u8; 4]], drawing: u32) -> Vec<[u8; 4]> {
    let (w, h) = (SPRITE_WIDTH as i32, SPRITE_HEIGHT as i32);
    let foot = w / 2;

    let drawn: Vec<i32> = plant
        .iter()
        .enumerate()
        .filter(|(_, pixel)| pixel[3] == 255)
        .map(|(index, _)| index as i32 % w)
        .collect();
    let Some((&left, &right)) = drawn.iter().min().zip(drawn.iter().max()) else {
        return vec![[0u8; 4]; (w * h) as usize];
    };

    let radius_x =
        (((right - left + 1) as f32 * 0.5 + 1.0) * SHADOW_SPREAD).clamp(2.0, SHADOW_MAX_RADIUS);
    let radius_y = (radius_x * SHADOW_FLATTEN).clamp(1.0, SHADOW_MAX_DEPTH);

    let middle = (left + right) as f32 * 0.5;
    let drift = ((middle - foot as f32) * SHADOW_DRIFT).round() as i32;
    let cx = foot + drift.clamp(-SHADOW_MAX_DRIFT, SHADOW_MAX_DRIFT) + SHADOW_NUDGE;
    // Canvas rows run down. Nudged horizontally only: there is no room below the
    // foot.
    let cy = h - 1 - FOOT;

    // Seeded by drawing, not variant, or same-width flowers cast identical pools.
    let (first, second) = (
        choice(drawing, 40) * std::f32::consts::TAU,
        choice(drawing, 41) * std::f32::consts::TAU,
    );

    let mut pool = vec![[0u8; 4]; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = ((x - cx) as f32, (y - cy) as f32);
            let angle = dy.atan2(dx);
            let wander = 1.0
                + SHADOW_WANDER
                    * (((angle * 2.0 + first).sin() * 0.6) + ((angle * 3.0 + second).sin() * 0.4));

            let reach = (dx / radius_x).powi(2) + (dy / radius_y).powi(2);
            if reach <= wander * wander {
                pool[(y * w + x) as usize] = [SHADOW[0], SHADOW[1], SHADOW[2], SHADOW_ALPHA];
            }
        }
    }
    pool
}

/// Picks per pixel rather than blending, so no off-palette colours appear.
fn over(under: &[[u8; 4]], above: &[[u8; 4]]) -> Vec<[u8; 4]> {
    under
        .iter()
        .zip(above)
        .map(|(below, top)| if top[3] > 0 { *top } else { *below })
        .collect()
}

/// Diagonals included, or the ring breaks at every corner of a stem. Plants
/// keep one pixel clear of their border, so the ring never leaves the cell.
fn outline(plant: &[[u8; 4]]) -> Vec<[u8; 4]> {
    let (w, h) = (SPRITE_WIDTH as i32, SPRITE_HEIGHT as i32);
    let drawn = |x: i32, y: i32| {
        (0..w).contains(&x) && (0..h).contains(&y) && plant[(y * w + x) as usize][3] == 255
    };

    let mut ringed = plant.to_vec();
    for y in 0..h {
        for x in 0..w {
            if drawn(x, y) {
                continue;
            }
            let touching = (-1..=1)
                .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
                .any(|(dx, dy)| drawn(x + dx, y + dy));
            if touching {
                ringed[(y * w + x) as usize] = [OUTLINE[0], OUTLINE[1], OUTLINE[2], 255];
            }
        }
    }
    ringed
}

/// Rows let the quad bend rather than shear; eight is invisible at this size.
const SEGMENTS: usize = 8;

/// Cubed so the base is planted; squared makes the whole plant lean.
fn sway_weight(t: f32) -> f32 {
    t * t * t
}

/// Origin at the plant's foot, so local y is height above ground. `height` is
/// the plant's, not the canvas's, or short plants barely sway.
fn quad(uv_min: Vec2, uv_max: Vec2, height: f32) -> Mesh {
    let (w, h) = (SPRITE_WIDTH as f32, SPRITE_HEIGHT as f32);
    let (half, foot) = (w / 2.0, FOOT as f32);

    let mut positions = Vec::with_capacity((SEGMENTS + 1) * 2);
    let mut uvs = Vec::with_capacity((SEGMENTS + 1) * 2);
    let mut weights = Vec::with_capacity((SEGMENTS + 1) * 2);
    let mut indices = Vec::with_capacity(SEGMENTS * 6);

    // A row on the foot itself, where what stands up meets what lies down.
    let mut rows: Vec<f32> = (0..=SEGMENTS)
        .map(|row| -foot + row as f32 / SEGMENTS as f32 * h)
        .chain([0.0])
        .collect();
    rows.sort_by(f32::total_cmp);
    rows.dedup();
    for &y in &rows {
        let up = (y + foot) / h;

        // Fraction up the plant, not the canvas; pixels above the top travel with the
        // head.
        let t = (y / height.max(1.0)).clamp(0.0, 1.0);
        let weight = sway_weight(t);

        // Texture rows run down, so climbing the quad walks the cell backwards.
        let v = uv_max.y - up * (uv_max.y - uv_min.y);
        positions.push([-half, y, 0.0]);
        positions.push([half, y, 0.0]);
        uvs.push([uv_min.x, v]);
        uvs.push([uv_max.x, v]);
        // Carried as a colour because mesh2d has a per-vertex slot for it; only the
        // first component is used.
        weights.push([weight, 0.0, 0.0, 1.0]);
        weights.push([weight, 0.0, 0.0, 1.0]);
    }

    for row in 0..rows.len() - 1 {
        let base = (row * 2) as u32;
        indices.extend_from_slice(&[base, base + 1, base + 3, base, base + 3, base + 2]);
    }

    crate::scenery::canopy::sorted_with_the_trees(
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, weights)
        .with_inserted_indices(Indices::U32(indices)),
    )
}

/// A copy of the vertex shader's sway, and must stay one: the CPU cannot read
/// back vertex positions. Shared constants live in [`WIND`].
pub fn sway(world_x: f32, time: f32, weight: f32) -> f32 {
    let strength = crate::scenery::wind::strength_at(time);
    let phase = time * WIND.y + world_x * WIND.z;
    let gust = (time * WIND.y * 0.23 + world_x * WIND.z * 0.31).sin() * (WIND.w * strength);
    // Rounded as the shader rounds it, or the marker drifts half a pixel.
    ((phase.sin() + gust) * (WIND.x * strength) * weight).round()
}

// -- streaming --------------------------------------------------------------

#[derive(Resource)]
pub struct Flora {
    pub(crate) material: Handle<WindMaterial>,
    /// Published for picked plants flying to the bag as plain sprites (see
    /// `scenery::pocket`).
    pub atlas: Handle<Image>,
    pub drawings: Vec<Drawing>,
}

/// Pixels. The plain copy: a picked plant is no longer under the cursor.
pub fn cell_of(drawing: usize) -> Rect {
    // Plain copies are the left `VARIANTS` columns, ringed the right; see
    // [`build_atlas`].
    let column = drawing % VARIANTS as usize;
    let row = drawing / VARIANTS as usize;
    let at = Vec2::new(
        (column as u32 * SPRITE_WIDTH) as f32,
        (row as u32 * SPRITE_HEIGHT) as f32,
    );
    Rect::from_corners(
        at,
        at + Vec2::new(SPRITE_WIDTH as f32, SPRITE_HEIGHT as f32),
    )
}

/// Tiles whose plant has been picked, and the day each was. Held apart from the
/// terrain, which stays a pure function of position, so a server can own and
/// send this set.
#[derive(Resource, Default)]
pub struct Harvested(pub HashMap<IVec2, u32>);

/// Despawning it takes the chunk's plants with it in one command.
#[derive(Component, Default)]
struct Planted;

impl Scatter for Planted {
    const RADIUS: i32 = FLORA_RADIUS;
}

/// The tile identifies it: the harvest is recorded against it, and it survives
/// despawn and restreaming.
#[derive(Component, Clone, Copy)]
pub struct Growing {
    pub tile: IVec2,
    pub species: usize,
    /// Lets a selection swap to the ringed copy and back.
    pub drawing: usize,
    /// World units.
    pub top: f32,
}

impl Growing {
    pub fn flower(self) -> Flower {
        FLOWERS[self.species]
    }
}

/// Where a plant whose transform stands at `foot` in the scene grows, in
/// world pixels.
pub fn grows_at(foot: Vec3) -> Vec2 {
    Vec2::new(foot.x, -foot.z) * TILE_SIZE as f32
}

pub struct FloraPlugin;

impl Plugin for FloraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Spread<Planted>>()
            .init_resource::<Pending<Bed>>()
            .init_resource::<Harvested>()
            .add_message::<Restream>()
            .add_plugins(MaterialPlugin::<WindMaterial>::default())
            .add_systems(Startup, build)
            .add_systems(Update, (follow_the_zoom, follow_the_light))
            .add_systems(
                Update,
                (pick_elsewhere, widen::<Planted>, stream_flora)
                    .chain()
                    .in_set(GameSet::Streaming)
                    .run_if(not(crate::museum::open)),
            );
    }
}

fn build(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<WindMaterial>>,
    mut shaders: ResMut<Assets<Shader>>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(
            format!(
                "{}{}",
                crate::iso::shader_constants(),
                include_str!("wind.wesl")
            ),
            "rareicon/scenery/wind.wesl",
        ),
    );
    let (atlas, drawings) = build_atlas(&mut images, &mut meshes);
    let material = materials.add(WindMaterial {
        wind: WIND,
        atlas: atlas.clone(),
        grid: Vec4::new(crate::iso::K, 1.0, 0.0, 0.0),
    });
    // Drawn once under the cover: spawned where no plant stood in sight, its
    // pipeline compiled on the frame the first one came into it.
    crate::rehearse::stage(
        &mut commands,
        rehearsing.as_deref(),
        meshes.add(quad(Vec2::ZERO, Vec2::ONE, 1.0)),
        material.clone(),
    );
    commands.insert_resource(Flora {
        material,
        atlas,
        drawings,
    });
}

/// The contact shadow under a plant thins with the light as a figure's pool
/// does, rather than lying as dark at midnight as at noon. Written only when it
/// moves by a step the eye could see: each write uploads the material again.
fn follow_the_light(
    flora: Option<Res<Flora>>,
    clock: Res<crate::world::daylight::TimeOfDay>,
    mut materials: ResMut<Assets<WindMaterial>>,
) {
    let Some(flora) = flora else { return };
    let sun = crate::world::daylight::sun_stepped(clock.clock);
    let wanted = crate::actor::shadow::occlusion(crate::actor::shadow::shade(sun)).alpha();
    if materials
        .get(&flora.material)
        .is_some_and(|m| m.grid.y == wanted)
    {
        return;
    }
    if let Some(mut material) = materials.get_mut(&flora.material) {
        material.grid.y = wanted;
    }
}

/// The snap is to screen texels, and how many of those a tile is moves with
/// the zoom.
fn follow_the_zoom(
    flora: Option<Res<Flora>>,
    mut materials: ResMut<Assets<WindMaterial>>,
    mut was: Local<f32>,
) {
    let Some(flora) = flora else { return };
    let wanted = crate::iso::K * crate::iso::fine();
    if *was == wanted {
        return;
    }
    if let Some(mut material) = materials.get_mut(&flora.material) {
        material.grid.x = wanted;
        *was = wanted;
    }
}

fn pick_elsewhere(
    mut commands: Commands,
    harvested: Res<Harvested>,
    growing: Query<(Entity, &Growing)>,
) {
    if !harvested.is_changed() {
        return;
    }
    for (entity, plant) in &growing {
        if harvested.0.contains_key(&plant.tile) {
            commands.entity(entity).try_despawn();
        }
    }
}

fn stream_flora(
    mut commands: Commands,
    flora: Res<Flora>,
    harvested: Res<Harvested>,
    mut spread: ResMut<Spread<Planted>>,
    mut planning: ResMut<Pending<Bed>>,
    mut restream: MessageReader<Restream>,
    player: Query<&Transform, With<Player>>,
    pan: Res<crate::actor::camera::Pan>,
) {
    spread.forget_planned(&mut commands, &mut restream, &mut planning);
    let Some(centre) = viewed_from(&player, &pan) else {
        return;
    };

    let plan = |coord| move || Bed(plants_in(coord).collect());
    spread.around_planned(
        &mut commands,
        centre,
        &mut planning,
        plan,
        |commands, _, parent, bed| {
            let plants: Vec<_> = bed
                .0
                .into_iter()
                .filter(|(tile, _)| !harvested.0.contains_key(tile))
                .map(|(tile, plant)| {
                    let drawing = plant.drawing as usize;
                    (
                        ChildOf(parent),
                        Growing {
                            tile,
                            species: (plant.drawing / VARIANTS) as usize,
                            drawing,
                            top: flora.drawings[drawing].top,
                        },
                        Mesh3d(flora.drawings[drawing].plain.clone()),
                        MeshMaterial3d(flora.material.clone()),
                        // Its foot in the scene, as a tree's is: bevy sorts
                        // what is blended by where it stands.
                        Transform::from_translation(crate::iso::standing(plant.at)),
                        // Its box is in its art's pixels, not the scene's.
                        NoFrustumCulling,
                    )
                })
                .collect();

            commands.spawn_batch(plants);
        },
    );
}

/// A chunk's plants, worked out on a worker: whether a tile grows one asks the
/// world what stands on it, which a frame cannot afford a chunk of.
pub struct Bed(Vec<(IVec2, Plant)>);

/// Every plant in a chunk, with the row of the chunk it grew in.
fn plants_in(coord: ChunkCoord) -> impl Iterator<Item = (IVec2, Plant)> {
    let origin = coord.origin_tile();
    (0..CHUNK_TILES as i32).flat_map(move |row| {
        (0..CHUNK_TILES as i32).filter_map(move |column| {
            let tile = origin + IVec2::new(column, row);
            plant_at(tile).map(|plant| (tile, plant))
        })
    })
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::world::terrain::{TILE_CORNERS, is_dirt};

    #[test]
    fn a_flower_is_sorted_from_where_a_tree_is_over_its_foot() {
        use bevy::shape::BoundingVolume;
        let flower = quad(Vec2::ZERO, Vec2::ONE, 12.0);
        let boxed = flower.final_aabb.expect("its box is set");
        assert_eq!(
            Vec3::from(boxed.center()),
            crate::scenery::canopy::sorted_from()
        );
    }

    #[test]
    fn a_plant_stands_in_the_scene_and_is_found_in_the_world() {
        let at = Vec2::new(3405.5, -36.25);
        assert_eq!(grows_at(crate::iso::scene(at / TILE_SIZE as f32, 2.0)), at);
    }

    // Constant assertions on purpose: they fail the build if a band bound moves.
    /// The server pays for a flower by the world crate's keys, which this
    /// table's order has to match.
    #[test]
    fn every_flower_is_paid_for_under_its_own_name() {
        let keys = FLOWERS.map(|flower| flower.key);
        assert_eq!(keys, rareicon_world::yields::FLOWERS);
    }

    #[test]
    fn the_seam_is_nowhere_near_where_the_game_begins() {
        let tall = crate::scenery::tree::CANVAS_HEIGHT as f32;
        let mut y = -tall * 2.0;
        while y < tall * 2.0 {
            let north = y + 1.0;
            assert!(
                sort_z_at(y) > sort_z_at(north),
                "at y {y} the ground a pixel north draws in front"
            );
            y += 0.5;
        }
    }

    #[test]
    fn the_seam_is_half_a_period_out_in_both_directions() {
        let reach =
            (SEAM_OFFSET - crate::scenery::tree::CANVAS_HEIGHT as i32) as f32 * TILE_SIZE as f32;
        for y in [-reach, -reach / 2.0, 0.0, reach / 2.0, reach] {
            assert!(
                sort_z_at(y) > sort_z_at(y + 1.0),
                "the order breaks {y} units from the origin"
            );
        }
    }

    #[allow(clippy::assertions_on_constants)]
    #[test]
    fn a_position_sorts_in_the_same_band_as_the_plants_around_it() {
        let south = sort_z_at(0.0);
        let north = sort_z_at(8.0 * TILE_SIZE as f32);
        assert!(south > north, "further south should draw in front");

        for y in [
            -999.0, -40.0, 0.0, 17.5, 512.0, 4096.0, -65_000.0, 120_000.0,
        ] {
            let z = sort_z_at(y);
            assert!(
                (FLORA_Z..=FLORA_Z + SORT_PERIOD as f32 * FLORA_SORT).contains(&z),
                "y {y} sorted to {z}, outside the plant band"
            );
        }

        // The band must stay clear of the ground below and the overlay above.
        let top = FLORA_Z + SORT_PERIOD as f32 * FLORA_SORT;
        assert!(
            FLORA_Z > crate::world::GROUND_TOP,
            "the band starts too low"
        );
        assert!(
            top < crate::actor::player::OVERLAY_Z,
            "the band reaches the overlay"
        );

        // The wrap must be rarer than the tallest sorted thing (a tree).
        let tree = crate::scenery::tree::CANVAS_HEIGHT as f32;
        let period = SORT_PERIOD as f32 * TILE_SIZE as f32;
        assert!(
            tree / period < 0.005,
            "a tree covers {:.1}% of the sort period",
            tree / period * 100.0
        );
    }

    #[test]
    fn a_walker_behind_a_tree_sorts_behind_it() {
        // Stand a tree's height north of a trunk and the tree draws in front; the
        // old 32-tile wrap broke this near chunk edges.
        let tall = crate::scenery::tree::CANVAS_HEIGHT as f32;
        let mut behind = 0;
        let mut checked = 0;
        for step in 0..4096 {
            let trunk = step as f32 * 7.0;
            checked += 1;
            if sort_z_at(trunk) > sort_z_at(trunk + tall) {
                behind += 1;
            }
        }
        assert!(
            behind as f32 / checked as f32 > 0.99,
            "only {behind} of {checked} spots let you walk behind a tree"
        );
    }

    fn plants_in_range(range: i32) -> Vec<(IVec2, Plant)> {
        let mut found = Vec::new();
        for y in -range..range {
            for x in -range..range {
                let tile = IVec2::new(x, y);
                if let Some(plant) = plant_at(tile) {
                    found.push((tile, plant));
                }
            }
        }
        found
    }

    fn drawing(species: usize, variant: u32) -> Vec<[u8; 4]> {
        draw(FLOWERS[species], variant)
    }

    fn drawing_of(species: usize, variant: u32) -> u32 {
        species as u32 * VARIANTS + variant
    }

    fn every_drawing() -> impl Iterator<Item = (usize, u32, Vec<[u8; 4]>)> {
        (0..FLOWERS.len())
            .flat_map(|species| (0..VARIANTS).map(move |v| (species, v, drawing(species, v))))
    }

    fn palette_of(species: usize) -> [[u8; 3]; 6] {
        let flower = FLOWERS[species];
        [
            STEM,
            STEM_LIT,
            flower.ink(Ink::Petal),
            flower.ink(Ink::Shade),
            flower.ink(Ink::Glint),
            flower.ink(Ink::Heart),
        ]
    }

    #[test]
    fn every_plant_is_in_the_atlas() {
        for (tile, plant) in plants_in_range(300) {
            assert!(plant.drawing < DRAWINGS, "no such drawing at {tile}");
        }
    }

    #[test]
    fn nothing_grows_on_bare_earth() {
        for (tile, _) in plants_in_range(300) {
            for (_, offset) in TILE_CORNERS {
                assert!(!is_dirt(tile + offset), "a plant in the earth at {tile}");
            }
        }
    }

    #[test]
    fn plants_are_scattered_rather_than_covering_the_ground() {
        let range = 300;
        let share = plants_in_range(range).len() as f32 / (4 * range * range) as f32;
        assert!(
            (0.01..0.12).contains(&share),
            "plants cover {share:.4} of the world"
        );
    }

    #[test]
    fn plants_come_in_drifts_rather_than_a_uniform_mix() {
        // A per-tile hash would make neighbours the same kind one time in five:
        // confetti.
        let plants = plants_in_range(200);
        let (mut pairs, mut agree) = (0, 0);
        for (index, (tile, plant)) in plants.iter().enumerate() {
            for (other, next) in &plants[index + 1..] {
                if (*other - *tile).abs().max_element() <= 6 {
                    pairs += 1;
                    agree += usize::from(next.drawing / VARIANTS == plant.drawing / VARIANTS);
                }
            }
        }
        assert!(pairs > 100, "only {pairs} plants near each other");
        let share = agree as f32 / pairs as f32;
        assert!(
            share > 0.6,
            "near neighbours share a kind {share:.3} of the time"
        );
    }

    #[test]
    fn every_kind_of_flower_grows_somewhere() {
        // The kind field clusters at its middle, so the end bands are the ones a bad
        // mapping loses.
        let mut seen = [0usize; FLOWERS.len()];
        for (_, plant) in plants_in_range(400) {
            seen[(plant.drawing / VARIANTS) as usize] += 1;
        }
        for (species, count) in seen.iter().enumerate() {
            assert!(*count > 0, "kind {species} grows nowhere");
        }
        let rarest = *seen.iter().min().unwrap() as f32 / seen.iter().sum::<usize>() as f32;
        assert!(
            rarest > 0.02,
            "the rarest kind is {rarest:.4} of all plants"
        );
    }

    #[test]
    fn plants_stand_anywhere_in_their_plot_rather_than_at_its_centre() {
        // Placed at tile centres, a thick patch shows the grid as faint rows.
        let plants = plants_in_range(200);
        let mut corners = [0usize; 4];
        for (tile, plant) in &plants {
            let local = plant.at - tile.as_vec2() * TILE_SIZE as f32;
            let half = TILE_SIZE as f32 / 2.0;
            corners[usize::from(local.x > half) + 2 * usize::from(local.y > half)] += 1;
        }
        for (corner, count) in corners.iter().enumerate() {
            let share = *count as f32 / plants.len() as f32;
            assert!(
                (0.15..0.35).contains(&share),
                "corner {corner} of the plot takes {share:.3} of the plants"
            );
        }
    }

    #[test]
    fn the_ground_is_the_same_every_time_it_is_asked() {
        // Determinism is what lets server and client agree without sending flora.
        let tile = IVec2::new(-12345, 6789);
        assert_eq!(plant_at(tile), plant_at(tile));
    }

    #[test]
    fn every_drawing_is_a_plant_rather_than_a_blank_or_a_blot() {
        // Empty means the drawing silently failed; near-full means a head or leaf ran
        // away.
        let area = (SPRITE_WIDTH * SPRITE_HEIGHT) as usize;
        for (species, variant, pixels) in every_drawing() {
            let drawn = pixels.iter().filter(|p| p[3] == 255).count();
            assert!(
                (20..area / 2).contains(&drawn),
                "kind {species} drawing {variant} covers {drawn} of {area} pixels"
            );
        }
    }

    #[test]
    fn a_plant_is_drawn_only_in_its_own_colours() {
        // Nothing blends, so every pixel is one of six exact values.
        for (species, variant, pixels) in every_drawing() {
            let palette = palette_of(species);
            for pixel in pixels.iter().filter(|p| p[3] == 255) {
                let rgb = [pixel[0], pixel[1], pixel[2]];
                assert!(
                    palette.contains(&rgb),
                    "kind {species} drawing {variant} uses {rgb:?}"
                );
            }
        }
    }

    #[test]
    fn a_kinds_colours_are_all_different_from_each_other() {
        // Too small a pull collapses the lit and shaded sides into the petal. Greens
        // are compared too: a petal on the stem colour welds the head to the stalk.
        for species in 0..FLOWERS.len() {
            let palette = palette_of(species);
            for (index, colour) in palette.iter().enumerate() {
                for other in &palette[index + 1..] {
                    let apart: i32 = (0..3)
                        .map(|c| (colour[c] as i32 - other[c] as i32).abs())
                        .sum();
                    assert!(
                        apart > 24,
                        "kind {species} draws {colour:?} and {other:?}, {apart} apart"
                    );
                }
            }
        }
    }

    #[test]
    fn a_plant_keeps_to_its_own_canvas() {
        // The border is where a clamp would silently be cutting.
        let (w, h) = (SPRITE_WIDTH as usize, SPRITE_HEIGHT as usize);
        for (species, variant, pixels) in every_drawing() {
            for (index, pixel) in pixels.iter().enumerate() {
                let (row, column) = (index / w, index % w);
                if row == 0 || row == h - 1 || column == 0 || column == w - 1 {
                    assert_eq!(
                        pixel[3], 0,
                        "kind {species} drawing {variant} touches its edge at {row},{column}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_stalk_is_thick_enough_to_see() {
        // Measured low, before the taper, on the widest green run: leaves also draw
        // green on these rows and would pass a one-pixel stem.
        let w = SPRITE_WIDTH as usize;
        for (species, variant, pixels) in every_drawing() {
            let green = |index: usize| {
                let p = pixels[index];
                p[3] == 255 && ([p[0], p[1], p[2]] == STEM || [p[0], p[1], p[2]] == STEM_LIT)
            };
            let foot = (0..pixels.len())
                .rev()
                .find(|index| green(*index))
                .expect("the plant is drawn")
                / w;

            // Two rows up, clear of the flare at the foot.
            let row = foot.saturating_sub(2);
            let (mut run, mut best) = (0, 0);
            for column in 0..w {
                run = if green(row * w + column) { run + 1 } else { 0 };
                best = best.max(run);
            }
            assert!(
                best >= STEM_WIDTH as usize,
                "kind {species} drawing {variant} has a {best}-pixel stalk at row {row}"
            );
        }
    }

    #[test]
    fn the_outline_rings_the_plant_without_touching_it() {
        // The ring must not paint over the plant, and every plant pixel must gain a
        // ring.
        let (w, h) = (SPRITE_WIDTH as i32, SPRITE_HEIGHT as i32);
        for (species, variant, plant) in every_drawing() {
            let ringed = outline(&plant);
            let drawn = |pixels: &[[u8; 4]], x: i32, y: i32| {
                (0..w).contains(&x) && (0..h).contains(&y) && pixels[(y * w + x) as usize][3] == 255
            };

            for y in 0..h {
                for x in 0..w {
                    let index = (y * w + x) as usize;
                    if drawn(&plant, x, y) {
                        assert_eq!(
                            ringed[index], plant[index],
                            "kind {species} drawing {variant} painted over itself at {x},{y}"
                        );
                        continue;
                    }

                    let touching = (-1..=1)
                        .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
                        .any(|(dx, dy)| drawn(&plant, x + dx, y + dy));
                    if touching {
                        assert_eq!(
                            [ringed[index][0], ringed[index][1], ringed[index][2]],
                            OUTLINE,
                            "kind {species} drawing {variant} has a gap in its ring at {x},{y}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_outline_stays_inside_its_own_cell_of_the_atlas() {
        // Atlas cells are packed edge to edge; a ring at the border lands on a
        // different plant.
        let (w, h) = (SPRITE_WIDTH as usize, SPRITE_HEIGHT as usize);
        for (species, variant, plant) in every_drawing() {
            for (index, pixel) in outline(&plant).iter().enumerate() {
                let (row, column) = (index / w, index % w);
                let edge = row == 0 || row == h - 1 || column == 0 || column == w - 1;
                assert!(
                    !edge || pixel[3] == 0,
                    "kind {species} drawing {variant} rings into the next cell at {row},{column}"
                );
            }
        }
    }

    #[test]
    fn the_shadow_stays_inside_its_own_cell_of_the_atlas() {
        // Cells are packed edge to edge, and the shadow sits wide and low.
        let (w, h) = (SPRITE_WIDTH as usize, SPRITE_HEIGHT as usize);
        for (species, variant, plant) in every_drawing() {
            for (index, pixel) in shadow(&plant, drawing_of(species, variant))
                .iter()
                .enumerate()
            {
                let (row, column) = (index / w, index % w);
                let edge = row == 0 || row == h - 1 || column == 0 || column == w - 1;
                assert!(
                    !edge || pixel[3] == 0,
                    "kind {species} drawing {variant} spills shade into the next cell \
                     at {row},{column}"
                );
            }
        }
    }

    #[test]
    fn the_shadow_lies_under_the_plant_rather_than_over_it() {
        // Composited the wrong way round, the shadow cuts the stalk off at the ankle.
        for (species, variant, plant) in every_drawing() {
            let composited = over(&shadow(&plant, drawing_of(species, variant)), &plant);
            for (index, pixel) in plant.iter().enumerate() {
                if pixel[3] == 255 {
                    assert_eq!(
                        composited[index], *pixel,
                        "kind {species} drawing {variant} is shadowed over at {index}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_shadow_pools_at_the_foot_and_nowhere_near_the_head() {
        // Up the canvas it reads as grime on the plant rather than shade under it.
        let w = SPRITE_WIDTH as usize;
        let foot = SPRITE_HEIGHT as usize - 1 - FOOT as usize;
        for (species, variant, plant) in every_drawing() {
            let rows: Vec<usize> = shadow(&plant, drawing_of(species, variant))
                .iter()
                .enumerate()
                .filter(|(_, pixel)| pixel[3] > 0)
                .map(|(index, _)| index / w)
                .collect();

            assert!(
                !rows.is_empty(),
                "kind {species} drawing {variant} casts nothing"
            );
            let highest = *rows.iter().min().unwrap();
            assert!(
                highest + 5 >= foot,
                "kind {species} drawing {variant} shades row {highest}, \
                 well above the foot at {foot}"
            );
        }
    }

    #[test]
    fn no_two_plants_cast_quite_the_same_shade() {
        // A single repeated ellipse gives the shadow away as a decal.
        let mut pools: Vec<Vec<[u8; 4]>> = Vec::new();
        for (species, variant, plant) in every_drawing() {
            pools.push(shadow(&plant, drawing_of(species, variant)));
        }

        let total = pools.len();
        pools.sort();
        pools.dedup();
        assert!(
            pools.len() * 4 > total * 3,
            "only {} of {total} shadows are distinct",
            pools.len()
        );
    }

    #[test]
    fn a_wider_plant_casts_a_wider_shade() {
        let widest = |pixels: &[[u8; 4]]| {
            let w = SPRITE_WIDTH as usize;
            let columns: Vec<usize> = pixels
                .iter()
                .enumerate()
                .filter(|(_, pixel)| pixel[3] > 0)
                .map(|(index, _)| index % w)
                .collect();
            columns.iter().max().copied().unwrap_or(0) - columns.iter().min().copied().unwrap_or(0)
        };

        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for (species, variant, plant) in every_drawing() {
            pairs.push((
                widest(&plant),
                widest(&shadow(&plant, drawing_of(species, variant))),
            ));
        }

        // Compared at the extremes: the clamp makes width not strictly monotonic.
        pairs.sort();
        let narrow = pairs[..pairs.len() / 4]
            .iter()
            .map(|(_, s)| s)
            .sum::<usize>();
        let broad = pairs[pairs.len() * 3 / 4..]
            .iter()
            .map(|(_, s)| s)
            .sum::<usize>();
        assert!(
            broad > narrow,
            "the widest plants cast {broad} of shade and the narrowest {narrow}"
        );
    }

    #[test]
    fn every_plant_knows_how_tall_it_is() {
        // Height must be measured off the plant, not the canvas, or the marker sits
        // inside the flower.
        for (species, flower) in FLOWERS.iter().enumerate() {
            for variant in 0..VARIANTS {
                let top = drawn_height(*flower, variant);
                assert!(
                    (4.0..SPRITE_HEIGHT as f32).contains(&top),
                    "kind {species} drawing {variant} is {top} tall"
                );
            }
        }
    }

    #[test]
    fn a_plant_is_all_one_piece() {
        // Flood-filled from the foot, so any disconnected fragment is found.
        let (w, h) = (SPRITE_WIDTH as usize, SPRITE_HEIGHT as usize);
        for (species, variant, pixels) in every_drawing() {
            let drawn: Vec<bool> = pixels.iter().map(|p| p[3] == 255).collect();
            let start = drawn.iter().rposition(|d| *d).expect("the plant is drawn");

            let mut seen = vec![false; w * h];
            let mut queue = vec![start];
            seen[start] = true;
            while let Some(at) = queue.pop() {
                let (x, y) = ((at % w) as i32, (at / w) as i32);
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let (nx, ny) = (x + dx, y + dy);
                        if !(0..w as i32).contains(&nx) || !(0..h as i32).contains(&ny) {
                            continue;
                        }
                        let next = ny as usize * w + nx as usize;
                        if drawn[next] && !seen[next] {
                            seen[next] = true;
                            queue.push(next);
                        }
                    }
                }
            }

            let loose = drawn
                .iter()
                .zip(&seen)
                .filter(|(d, reached)| **d && !**reached)
                .count();
            assert_eq!(
                loose, 0,
                "kind {species} drawing {variant} has {loose} pixels joined to nothing"
            );
        }
    }

    #[test]
    fn a_plant_stands_on_a_stem() {
        // Getting row order wrong draws the plant upside down and still passes every
        // colour and coverage test.
        let w = SPRITE_WIDTH as usize;
        for (species, variant, pixels) in every_drawing() {
            let lowest = pixels
                .iter()
                .enumerate()
                .filter(|(_, p)| p[3] == 255)
                .map(|(index, _)| index / w)
                .max()
                .expect("the plant is drawn");
            let green = pixels[lowest * w..(lowest + 1) * w]
                .iter()
                .any(|p| p[3] == 255 && [p[0], p[1], p[2]] == STEM);
            assert!(green, "kind {species} drawing {variant} has no foot");
        }
    }

    #[test]
    fn a_kinds_drawings_differ_in_shape_and_not_only_in_place() {
        // Measured by how much is drawn rather than where, so sliding one silhouette
        // around cannot pass.
        for (species, flower) in FLOWERS.iter().enumerate() {
            let mut greens = std::collections::BTreeSet::new();
            let mut petals = std::collections::BTreeSet::new();

            for variant in 0..VARIANTS {
                let pixels = drawing(species, variant);
                let count = |wanted: [u8; 3]| {
                    pixels
                        .iter()
                        .filter(|p| p[3] == 255 && [p[0], p[1], p[2]] == wanted)
                        .count()
                };
                greens.insert(count(STEM) + count(STEM_LIT));
                petals.insert(count(flower.ink(Ink::Petal)));
            }

            assert!(
                greens.len() >= 8,
                "kind {species} draws only {} different amounts of stem and leaf",
                greens.len()
            );
            assert!(
                petals.len() >= 6,
                "kind {species} draws only {} different amounts of petal",
                petals.len()
            );
        }
    }

    /// y counts upward here, as inside [`draw`].
    fn head_only(head: Head, flower: Flower, variant: u32) -> Vec<[u8; 4]> {
        let (w, h) = (SPRITE_WIDTH as usize, SPRITE_HEIGHT as usize);
        let mut canvas = vec![[0u8; 4]; w * h];
        {
            let mut put = |x: i32, y: i32, rgb: [u8; 3]| {
                if (0..w as i32).contains(&x) && (0..h as i32).contains(&y) {
                    canvas[y as usize * w + x as usize] = [rgb[0], rgb[1], rgb[2], 255];
                }
            };
            draw_head(&mut put, flower, head, variant, w as i32 / 2, h as i32 / 2);
        }
        canvas
    }

    #[test]
    fn a_head_is_lit_from_up_and_to_the_left() {
        // Checked on a head alone: side buds carry their own highlights and skew a
        // whole-plant average. Compared with the petal body rather than the shade,
        // because seams are drawn in shade colour too.
        for (species, flower) in FLOWERS.iter().enumerate() {
            for head in [Head::Bloom, Head::Bud, Head::Star, Head::Spike, Head::Bell] {
                for variant in 0..VARIANTS {
                    let pixels = head_only(head, *flower, variant);
                    let w = SPRITE_WIDTH as usize;
                    let centre = |wanted: [u8; 3]| {
                        let found: Vec<_> = pixels
                            .iter()
                            .enumerate()
                            .filter(|(_, p)| p[3] == 255 && [p[0], p[1], p[2]] == wanted)
                            .map(|(index, _)| (index % w, index / w))
                            .collect();
                        (!found.is_empty()).then(|| {
                            let n = found.len() as f32;
                            (
                                found.iter().map(|(x, _)| *x as f32).sum::<f32>() / n,
                                found.iter().map(|(_, y)| *y as f32).sum::<f32>() / n,
                            )
                        })
                    };

                    let Some(lit) = centre(flower.ink(Ink::Glint)) else {
                        panic!("kind {species} {head:?} {variant} has no lit side");
                    };
                    let Some(body) = centre(flower.ink(Ink::Petal)) else {
                        continue;
                    };
                    // Projected onto the light diagonal: on a head this small one axis can
                    // quantise level. What must never happen is the highlight landing down-right.
                    // y counts up in this buffer.
                    let along = (body.0 - lit.0) + (lit.1 - body.1);
                    assert!(
                        along > 0.0,
                        "kind {species} {head:?} {variant} lit at {lit:?} over a body at {body:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_atlas_holds_every_drawing_once() {
        // The index is computed from kind and variant, so the layout must agree.
        const {
            assert!(DRAWINGS == FLOWERS.len() as u32 * VARIANTS);
        }
        for species in 0..FLOWERS.len() {
            for variant in 0..VARIANTS {
                let index = species as u32 * VARIANTS + variant;
                assert!(index < DRAWINGS);
            }
        }
    }
}
