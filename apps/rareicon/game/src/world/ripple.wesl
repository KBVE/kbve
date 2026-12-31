// What disturbs a pond, laid on its surface: a closed ring where something
// dropped in, and a warped arc trailing whoever is wading through. The view's
// constants, `TABLE_WIDE`, `MASK_SCALE`, `CLOCK_WRAP` and the shape of either kind
// are put in front of this; see `iso::shader_constants`.

import bevy_pbr::{
    render::mesh_functions,
    render::mesh_view_bindings::globals,
    render::view_transformations::position_world_to_clip,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var mask: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var mask_sampler: sampler;

// The ripple's row of `iso::table`, found by its `MeshTag`. First when it was
// made, how long it lasts, how fast it opens in world pixels a second, and how
// strongly it is drawn. Then which way the walker was going, zero for something
// that fell in, and where its mask's lower left corner is in world.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var table: texture_2d<u32>;

const FOAM: vec3<f32> = vec3<f32>(0.780, 0.880, 0.890);

// A second ring inside the first, at this much of its radius and this much of
// its strength: one circle alone reads as a drawn outline rather than water
// moving.
const INNER: f32 = 0.52;
const INNER_STRENGTH: f32 = 0.55;

// How coarse the warp on a wake's crest is, and how fast that field crawls: a
// still field is a fixed squiggle, and a fast one boils.
const WARP_GRAIN: f32 = 0.085;
const WARP_CRAWL: f32 = 0.9;

fn hash(p: vec2<f32>) -> f32 {
    // Not sin-based: sin hashes differ between drivers.
    let i = vec2<u32>(bitcast<u32>(p.x + 4096.0), bitcast<u32>(p.y + 4096.0));
    var h = (i.x * 0x9E3779B9u) ^ (i.y * 0x85EBCA6Bu);
    h ^= h >> 15u;
    h = h * 0x2545F491u;
    h ^= h >> 13u;
    return f32(h >> 8u) / 16777216.0;
}

fn value_noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let frac = p - cell;
    let w = frac * frac * (3.0 - 2.0 * frac);
    let bottom = mix(hash(cell), hash(cell + vec2(1.0, 0.0)), w.x);
    let top = mix(hash(cell + vec2(0.0, 1.0)), hash(cell + vec2(1.0, 1.0)), w.x);
    return mix(bottom, top, w.y);
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // Screen pixels of art across and up from the middle, which is on a whole
    // texel.
    @location(0) art: vec2<f32>,
    // The middle, in world pixels, north up.
    @location(1) middle: vec2<f32>,
    // The row, as `table` has it.
    @location(2) @interpolate(flat) ring: vec4<f32>,
    @location(3) @interpolate(flat) wake: vec4<f32>,
};

@vertex
fn vertex(
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
) -> VertexOutput {
    let slot = mesh_functions::get_tag(instance_index) * 2u;
    let x = i32(slot % TABLE_WIDE);
    let y = i32(slot / TABLE_WIDE);
    var out: VertexOutput;
    out.ring = bitcast<vec4<f32>>(textureLoad(table, vec2<i32>(x, y), 0));
    out.wake = bitcast<vec4<f32>>(textureLoad(table, vec2<i32>(x + 1, y), 0));
    let at = mesh_functions::get_world_from_local(instance_index)[3].xyz;
    out.middle = vec2<f32>(at.x, -at.z) * ISO_TILE;
    out.art = vec2<f32>(dot(position, ACROSS), dot(position, UPWARD)) * ISO_K;
    out.position = position_world_to_clip(at + position);
    return out;
}

// From the middle of a pixel of art back down onto the water, in world pixels,
// north up: every pixel takes one value, as the surface under it does.
fn on_the_water(art: vec2<f32>) -> vec2<f32> {
    let snapped = (floor(art) + 0.5) / ISO_K;
    let det = ACROSS.x * UPWARD.z - ACROSS.z * UPWARD.x;
    let x = (snapped.x * UPWARD.z - snapped.y * ACROSS.z) / det;
    let z = (ACROSS.x * snapped.y - UPWARD.x * snapped.x) / det;
    return vec2<f32>(x, -z) * ISO_TILE;
}

// `globals.time` starts over every `CLOCK_WRAP` seconds, under a live ripple too.
fn age_at(clock: f32, start: f32) -> f32 {
    let age = clock - start;
    return select(age, age + CLOCK_WRAP, age < 0.0);
}

fn ring_at(distance: f32, radius: f32, width: f32) -> f32 {
    let edge = abs(distance - radius);
    if edge > width {
        return 0.0;
    }
    return 1.0 - edge / width;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let age = age_at(globals.time, in.ring.x);
    if age > in.ring.y {
        discard;
    }

    let flat = on_the_water(in.art);
    let p = floor(in.middle + flat);

    // Flipped in y: the mask's rows run top-down and world y runs up.
    let uv = vec2<f32>(
        (p.x - in.wake.z) * MASK_SCALE,
        1.0 - (p.y - in.wake.w) * MASK_SCALE,
    );
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 {
        discard;
    }

    // Only on water, read from the mask the surface was cut from. Blue is
    // signed: half at the waterline, more in the water.
    // `textureSampleLevel` and not `textureSample`, here and below: every read
    // in this shader happens after a `discard` or inside a branch, and WGSL
    // allows an implicit level of detail only in uniform control flow -- the
    // gradient it picks a mip from is not defined once neighbouring pixels have
    // taken different paths. Dawn enforces it and rejects the whole module, so
    // WebGPU quit on a validation error while WebGL2, whose translation does
    // not enforce it, ran fine. The mask has no mips, so level zero is the
    // level the implicit read was already taking.
    let here = textureSampleLevel(mask, mask_sampler, uv, 0.0);
    if here.a < 0.5 || here.b < 0.5 {
        discard;
    }

    let distance = length(flat);
    let heading = length(in.wake.xy);
    let walked = heading > 0.0;
    let width = select(SPLASH_WIDTH, WAKE_WIDTH, walked);
    let warp = select(SPLASH_WARP, WAKE_WARP, walked);

    // Warped off a circle by the surface it is running over, so the crest
    // wanders the way the water does rather than reading as struck geometry.
    let crawl = vec2<f32>(0.0, -age * WARP_CRAWL);
    let wobble = (value_noise(p * WARP_GRAIN + crawl) - 0.5) * 2.0 * warp;

    let radius = age * in.ring.z;
    var strength = ring_at(distance + wobble, radius, width);

    if walked {
        // Behind a walker only, and dying off towards the sides: what is in
        // front of them has not been pushed aside yet.
        let toward = select(vec2<f32>(0.0, 1.0), flat / distance, distance > 0.0);
        let behind = dot(toward, -in.wake.xy / heading);
        strength *= smoothstep(WAKE_ARC, 1.0, behind);
    } else {
        // A closed ring reads as a drawn outline unless something follows it in.
        strength += ring_at(distance + wobble * INNER, radius * INNER, width) * INNER_STRENGTH;
    }

    if strength <= 0.0 {
        discard;
    }

    // Fading as it opens: the further it has run, the less of it is left.
    let left = 1.0 - age / in.ring.y;
    return vec4<f32>(FOAM, strength * left * left * in.ring.w);
}
