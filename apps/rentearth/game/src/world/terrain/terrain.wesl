// The ground: every biome's layer in three texture arrays, mixed by the
// weights `terrain::biome` gave each vertex (beach, forest, snow, rock in the
// vertex colour; the meadow is the rest), then lit as any StandardMaterial is.
//
// Layers lie flat on the ground by their world x and z; rock alone is
// projected from all three axes, since it is what covers the steep faces a
// flat projection would stretch. A layer with no weight here is not sampled,
// so a fragment pays for the two or three biomes it sits between, not all.
//
// By the sea, each wave that comes in rushes a sheet of water up the beach,
// laced with foam along its edge, and slides back, leaving the sand dark and
// glossy where it reached. It is timed by the shore field the sea's own waves
// follow (`terrain::shore`), so the swash runs up as a breaker lands.
//
// The same shader writes the deferred G-buffer and, forward, the lit colour.

import bevy_pbr::{
    render::pbr_fragment::pbr_input_from_standard_material,
    render::mesh_view_bindings::view,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::{
    render::forward_io::{VertexOutput, FragmentOutput},
    render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    render::mesh_view_bindings::globals,
};

// The prepass, which writes the deferred G-buffer, binds the frame's globals
// at its own place and declares no name for them.
@if(PREPASS_PIPELINE)
import bevy_render::globals::Globals;
@if(PREPASS_PIPELINE)
@group(0) @binding(1) var<uniform> prepass_globals: Globals;

fn now() -> f32 {
@if(PREPASS_PIPELINE)
    return prepass_globals.time;
@if(!PREPASS_PIPELINE)
    return globals.time;
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> tiles: array<vec4<f32>, 2>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var colour: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var surface: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var normal: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var arm: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var<uniform> tints: array<vec4<f32>, 8>;
// The shore field, as the sea has it: first sample (x, z), side in metres,
// the shore swell's angular frequency; per texel seabed height, distance to
// the shoreline and the swell's phase.
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var<uniform> field: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var seabed: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var seabed_sampler: sampler;
// Where the eye stands and the planet's radius (`rounded.wesl`): the ground
// drawn is dropped over the planet, and the shore reads its true height.
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var<storage, read> about: vec4<f32>;
// The world's origin on the patterns that repeat every TILE metres, and on
// home's plane, where the shore field lies (`planet::Globe`).
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<uniform> origin: vec4<f32>;

fn undropped(p: vec3<f32>) -> f32 {
    let half = sin(length(p.xz - about.xy) / about.z * 0.5);
    return p.y + 2.0 * about.z * half * half;
}

const TAU: f32 = 6.283185307;
// Metres up the beach, in height, the biggest wave's swash reaches.
const RUNUP: f32 = 0.6;
// The still sea's height, `terrain::SEA`.
const SEA_LEVEL: f32 = 0.0;
// Seconds the glossy film lasts once the water has left the sand.
const FILM: f32 = 4.0;

const LAYERS: u32 = 8u;
const ROCK: u32 = 3u;
// A layer's share doubles for each 1/RELIEF its occlusion stands above its
// tile's mean, so sand fills the cracks between rocks before it covers them.
const RELIEF: f32 = 8.0;

struct Mix {
    colour: vec3<f32>,
    normal: vec3<f32>,
    arm: vec3<f32>,
}

struct Taken {
    colour: vec3<f32>,
    // Tangent-space normal, its v flipped to the texture's own up.
    normal: vec3<f32>,
    arm: vec3<f32>,
}

// Gradients are taken once, outside every branch, and handed in: sampling
// only the layers present is a branch the GPU's own derivatives cannot cross.
fn sample(layer: u32, uv: vec2<f32>, gx: vec2<f32>, gy: vec2<f32>) -> Taken {
    var t: Taken;
    // A tile's own broad light and shade are taken out of it as it loads
    // (`terrain::evened`), so none is divided out here.
    t.colour = textureSampleGrad(colour, surface, uv, layer, gx, gy).rgb;
    let n = textureSampleGrad(normal, surface, uv, layer, gx, gy).xyz * 2.0 - 1.0;
    t.normal = vec3(n.x, -n.y, n.z);
    t.arm = textureSampleGrad(arm, surface, uv, layer, gx, gy).rgb;
    return t;
}

// Metres after which every pattern here repeats (`planet::TILE`), so the
// world's origin is told within it (`origin.xy`) and nothing jumps.
const TILE: f32 = 4096.0;
// Hex-tiling's blend (Mikkelsen, JCGT 2022): the weights' exponent, and how
// far the brighter copy wins where copies meet.
const SHARP: f32 = 7.0;
const BRIGHTER: f32 = 0.6;

fn pcg2d(seed: vec2<u32>) -> vec2<u32> {
    var v = seed * 1664525u + 1013904223u;
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    v = v ^ (v >> vec2(16u));
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    return v ^ (v >> vec2(16u));
}

// The layer turned and shifted about corner `id` of the skewed grid `hexed`
// lays, by a hash of the corner taken within TILE so it repeats with it.
fn corner(layer: u32, uv: vec2<f32>, gx: vec2<f32>, gy: vec2<f32>, id: vec2<f32>, cols: f32, across: f32) -> Taken {
    let rows = 4.0 * across;
    let wrap = floor(id.y / rows);
    var k = vec2(id.x + 2.0 * across * wrap, id.y - rows * wrap);
    k.x -= cols * floor(k.x / cols);
    let r = pcg2d(vec2<u32>(k));
    let turn = f32(r.x) * (TAU / 4294967296.0);
    let shift = vec2(f32(r.y & 0xffffu), f32(r.y >> 16u)) / 65536.0;
    let spin = mat2x2<f32>(cos(turn), sin(turn), -sin(turn), cos(turn));
    let centre = vec2((id.x + 0.5 * id.y) * across / cols, 0.25 * id.y);
    var t = sample(layer, spin * (uv - centre) + shift, spin * gx, spin * gy);
    t.normal = vec3(transpose(spin) * t.normal.xy, t.normal.z);
    return t;
}

// Three copies about the corners of a triangle grid, blended, so no repeat
// lines up. The grid is Mikkelsen's, stretched to whole cells across TILE.
fn hexed(layer: u32, uv: vec2<f32>, gx: vec2<f32>, gy: vec2<f32>) -> Taken {
    let across = round(TILE / tiles[layer / 4u][layer % 4u]);
    let cols = round(2.0 * sqrt(3.0) * across);
    let skewed = vec2(uv.x * cols / across - 2.0 * uv.y, 4.0 * uv.y);
    let base = floor(skewed);
    let f = skewed - base;
    let z = 1.0 - f.x - f.y;
    let s = step(0.0, -z);
    let s2 = 2.0 * s - 1.0;
    let t1 = corner(layer, uv, gx, gy, base + vec2(s, s), cols, across);
    let t2 = corner(layer, uv, gx, gy, base + vec2(s, 1.0 - s), cols, across);
    let t3 = corner(layer, uv, gx, gy, base + vec2(1.0 - s, s), cols, across);
    let luma = vec3(0.299, 0.587, 0.114);
    let bright = mix(vec3(1.0), vec3(dot(t1.colour, luma), dot(t2.colour, luma), dot(t3.colour, luma)), BRIGHTER);
    var w = bright * pow(vec3(-z * s2, s - f.y * s2, s - f.x * s2), vec3(SHARP));
    w /= w.x + w.y + w.z;
    var t: Taken;
    t.colour = t1.colour * w.x + t2.colour * w.y + t3.colour * w.z;
    t.normal = t1.normal * w.x + t2.normal * w.y + t3.normal * w.z;
    t.arm = t1.arm * w.x + t2.arm * w.y + t3.arm * w.z;
    return t;
}

// A layer mixed toward its hex-tiled draw by `wide`, which noise and distance
// set: near, one sample; far, three whose repeat does not line up.
fn take(layer: u32, uv: vec2<f32>, gx: vec2<f32>, gy: vec2<f32>, wide: f32) -> Taken {
    if wide < 0.02 {
        return sample(layer, uv, gx, gy);
    }
    let far = hexed(layer, uv, gx, gy);
    if wide > 0.98 {
        return far;
    }
    var near = sample(layer, uv, gx, gy);
    near.colour = mix(near.colour, far.colour, wide);
    near.normal = mix(near.normal, far.normal, wide);
    near.arm = mix(near.arm, far.arm, wide);
    return near;
}

// Metres from the eye over which each layer gives way to its mean.
const PLAIN_FROM: f32 = 2000.0;
const PLAIN_AT: f32 = 4000.0;

// A layer as its last mip, one texel of its mean, and flat: far off, no
// repeat to see and no detail to pay for.
fn plain(layer: u32) -> Taken {
    let top = f32(textureNumLevels(colour) - 1u);
    var t: Taken;
    t.colour = textureSampleLevel(colour, surface, vec2(0.5), layer, top).rgb;
    t.normal = vec3(0.0, 0.0, 1.0);
    t.arm = textureSampleLevel(arm, surface, vec2(0.5), layer, top).rgb;
    return t;
}

// Whiteout blending of a projection's normal onto the surface's, per axis
// (Golus, "Normal Mapping for a Triplanar Shader").
fn on_x(t: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let b = vec3(t.xy + n.zy, abs(t.z) * abs(n.x));
    return vec3(b.z * sign(n.x), b.y, b.x);
}
fn on_y(t: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let b = vec3(t.xy + n.xz, abs(t.z) * abs(n.y));
    return vec3(b.x, b.z * sign(n.y), b.y);
}
fn on_z(t: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let b = vec3(t.xy + n.xy, abs(t.z) * abs(n.z));
    return vec3(b.x, b.y, b.z * sign(n.z));
}

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.547);
}


// Foam's own lumps: a lace of three octaves, which sets how much of the foam
// shows where there is little, and its bumps and hollows where there is a lot.
fn lace(q: vec2<f32>) -> f32 {
    // Bent by a broader noise and each octave turned onto axes of its own,
    // or its blots keep the square lattice's shape.
    let bend = vec2(noise(q * 0.55 + vec2(3.1, 7.7)), noise(q * 0.55 + vec2(11.3, 2.9))) - 0.5;
    let w = q + bend * 0.7;
    let a = vec2(0.878 * w.x - 0.479 * w.y, 0.479 * w.x + 0.878 * w.y);
    let b = vec2(0.622 * w.x + 0.783 * w.y, -0.783 * w.x + 0.622 * w.y);
    let c = vec2(-0.129 * w.x - 0.992 * w.y, 0.992 * w.x - 0.129 * w.y);
    return noise(a * 1.3) * 0.5 + noise(b * 4.1 + vec2(5.2, 1.7)) * 0.3 + noise(c * 11.0 + vec2(9.4, 3.3)) * 0.2;
}

// Sunlight the moving surface focuses onto the sand under shallow water:
// bright, wandering lines where two drifting, warped sheets of cell borders
// cross. Let go where the lines grow finer than a pixel, which only shimmers:
// `grain` is how much of the ground a pixel covers.
fn borders(q: vec2<f32>) -> f32 {
    let c = floor(q);
    var f1 = 9.0;
    var f2 = 9.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let cell = c + vec2(f32(i), f32(j));
            let d = length(cell + vec2(hash(cell), hash(cell + vec2(17.3, 41.9))) - q);
            if d < f1 {
                f2 = f1;
                f1 = d;
            } else if d < f2 {
                f2 = d;
            }
        }
    }
    return f2 - f1;
}

fn caustics(p: vec2<f32>, t: f32, grain: f32) -> f32 {
    let resolved = 1.0 - smoothstep(0.04, 0.12, grain);
    if resolved <= 0.0 {
        return 0.0;
    }
    let warp = vec2(noise(p * 0.7 + vec2(t * 0.3, 0.0)), noise(p * 0.7 + vec2(0.0, t * 0.27))) - 0.5;
    let a = pow(1.0 - smoothstep(0.0, 0.3, borders(p * 1.5 + warp * 1.2 + vec2(t * 0.11, t * 0.07))), 2.0);
    let b = pow(1.0 - smoothstep(0.0, 0.3, borders(p * 2.1 - warp * 0.9 - vec2(t * 0.09, -t * 0.05))), 2.0);
    return (a * 0.6 + b * 0.4 + a * b) * resolved;
}

fn noise(p: vec2<f32>) -> f32 {
    let c = floor(p);
    let f = p - c;
    let s = f * f * (3.0 - 2.0 * f);
    let a = mix(hash(c), hash(c + vec2(1.0, 0.0)), s.x);
    let b = mix(hash(c + vec2(0.0, 1.0)), hash(c + vec2(1.0, 1.0)), s.x);
    return mix(a, b, s.y);
}

// [`noise`] whose lattice repeats every `m` cells.
fn tiled(p: vec2<f32>, m: f32) -> f32 {
    let c = floor(p);
    let f = p - c;
    let s = f * f * (3.0 - 2.0 * f);
    let a0 = c - m * floor(c / m);
    let b = a0 + 1.0;
    let a1 = b - m * floor(b / m);
    let lo = mix(hash(a0), hash(vec2(a1.x, a0.y)), s.x);
    let hi = mix(hash(vec2(a0.x, a1.y)), hash(a1), s.x);
    return mix(lo, hi, s.y);
}

struct Swash {
    // Water over the sand now, the foam at its edge, how wet the sand is
    // (nought dry, one soaked), and the glossy film the water leaves just
    // above itself as it slides back.
    sheet: f32,
    edge: f32,
    wet: f32,
    gloss: f32,
    // How far the water has carried its foam since the top of the rush,
    // landward and back, so the lace is seen to ride it.
    drift: vec2<f32>,
    // Foam left on the sand the water has drained from, and how spent the
    // foam is, nought fresh from the rush to one by the next wave.
    stranded: f32,
    age: f32,
}

// How much of its film sand still holds, a share of a wave's period after
// the water left it: fading, and gone before two waves have passed, as only
// the last wave's film is kept track of.
fn dried(age: f32) -> f32 {
    return exp(-age * TAU / field.w / FILM) * (1.0 - smoothstep(0.9, 1.25, age));
}

// The swash at `p`, `up` metres over the sea. The sets and the phase are the
// sea's own (`ocean.wesl`'s shore swell), so the two agree on when a wave
// lands.
fn swash(p: vec2<f32>, up: f32, t: f32) -> Swash {
    var out: Swash;
    if up < -0.6 || up > 2.5 {
        // Far under the sea the sand is simply wet; far up the beach, dry.
        out.wet = select(0.0, 1.0, up < 0.0);
        return out;
    }
    let uv = (p - field.xy + vec2(0.5)) / field.z;
    let here = textureSampleLevel(seabed, seabed_sampler, uv, 0.0);
    // The shore's uneven clock, as `ocean.wesl`'s `clock`.
    let f = -(field.w * t + 0.8 * sin(0.23 * t) + 0.5 * sin(0.091 * t + 1.0)
        + 0.6 * sin(0.05 * p.y + 0.031 * p.x + 1.7) + 0.35 * sin(0.117 * p.y - 0.043 * p.x)
        + 0.016 * p.y);
    let sets = 0.55 + 0.45 * sin(0.2 * f + 0.021 * p.x + 0.017 * p.y);
    // Fingers: the swash runs further up some stretches than others, each
    // wave its own, as the sea's `surge`.
    let wave = floor((1.5707963 - f) / TAU + 0.08);
    let own = vec2(fract(wave * 0.618) * 64.0, fract(wave * 0.414) * 64.0);
    let fingers = 1.0 + 0.9 * (noise(p * 0.22 + own) - 0.5) + 0.4 * (noise(p * 0.9 + own) - 0.5);
    let reach = RUNUP * sets * fingers;
    // The run-up is the bore's own, as the sea's `surge`: thrown up the sand
    // over a third of the wave's period, draining back the rest, and begun
    // a little before the crest with the white water that runs ahead of it.
    let u = fract((1.5707963 - f) / TAU + 0.08);
    let rising = 1.0 - (1.0 - u / 0.3) * (1.0 - u / 0.3);
    let falling = (u - 0.3) / 0.7;
    let rush = select(1.0 - falling * falling, rising, u < 0.3);
    let level = reach * rush;
    // Below the still sea the sea itself is drawn over the sand; the sheet
    // and the wet are only what lies above it.
    let above = smoothstep(-0.12, 0.0, up);
    out.sheet = (1.0 - smoothstep(level - 0.1, level, up)) * above;
    // The crash lands as a surge that runs up the sand white with foam: a
    // heavy front, a carpet of foam behind it, which thins to lace as it
    // slides back and is gone before the next.
    let rushing = 1.0 - smoothstep(0.22, 0.5, u);
    // The front is broken foam, not a stroke: it is never more than about
    // half covered, and the carpet behind it carries the white.
    let front = 1.0 - smoothstep(0.0, mix(0.05, 0.14, rushing), abs(up - level));
    // The surge's foam is the crash's, come up the sand: the whole sheet as
    // dense as the white water that arrived, thinning only as it drains.
    let thinning = 1.0 - smoothstep(0.25, 0.95, u);
    let carpet = (1.0 - smoothstep(level - 0.02, level + 0.02, up)) * mix(0.85, 0.9, rushing) * thinning;
    let receding = 0.35 * thinning;
    out.edge = max(front * mix(receding, 0.6, rushing), carpet) * above;
    // Seaward is up the shore field's distance; the foam is carried by as
    // much as the water's edge has moved, about four times its fall in
    // height on a beach this steep.
    let e = 1.0 / field.z;
    let seaward = normalize(vec2(
        textureSampleLevel(seabed, seabed_sampler, uv + vec2(e, 0.0), 0.0).y
            - textureSampleLevel(seabed, seabed_sampler, uv - vec2(e, 0.0), 0.0).y,
        textureSampleLevel(seabed, seabed_sampler, uv + vec2(0.0, e), 0.0).y
            - textureSampleLevel(seabed, seabed_sampler, uv - vec2(0.0, e), 0.0).y,
    ) + vec2(1e-5));
    out.drift = seaward * (reach - level) * 4.0;
    // The water leaves foam on the sand it reached, which goes flat in
    // patches and fades, rather than going back with it.
    out.age = smoothstep(0.2, 1.0, u);
    out.stranded = (1.0 - smoothstep(reach - 0.05, reach + 0.04, up))
        * (1.0 - smoothstep(0.5, 1.0, u)) * smoothstep(0.15, 0.35, u) * above;
    // The wet is ragged at its edge, not a contour line.
    let ragged = up + (noise(p * 2.3) - 0.5) * 0.07 + (noise(p * 8.1) - 0.5) * 0.03;
    // Graded across the beach by distance from the water, not by height,
    // which a grazing look at a steep beach closes to a line: soaked by the
    // water, damp for some metres up. Sand under the sea is the wettest.
    let inland = -here.y + (noise(p * 0.9) - 0.5) * 1.2 + (noise(p * 3.1) - 0.5) * 0.4;
    let soaked = 1.0 - smoothstep(0.0, 2.5, inland);
    let damp = 1.0 - smoothstep(2.0, 6.5, inland);
    out.wet = 0.5 * damp + 0.5 * soaked;
    // The film is the water's own, gone a few seconds after it leaves: when
    // this point was uncovered is found by running the backwash curve back
    // to where the sliding edge passed it. This wave's film lies only where
    // this wave's water has been and gone; until then what film there is was
    // left by the wave before.
    let uncovered = 0.3 + 0.7 * sqrt(clamp(1.0 - ragged / max(reach, 1e-3), 0.0, 1.0));
    let left = (1.0 - smoothstep(reach - 0.15, reach, ragged)) * step(uncovered, u)
        * dried(u - uncovered);
    let before = vec2(fract((wave - 1.0) * 0.618) * 64.0, fract((wave - 1.0) * 0.414) * 64.0);
    // How far the wave before reached is what it was as that wave ended,
    // and stays so.
    let ended = 1.5707963 - (wave - 0.08) * TAU;
    let reach_before = RUNUP * (0.55 + 0.45 * sin(0.2 * ended + 0.021 * p.x + 0.017 * p.y))
        * (1.0 + 0.9 * (noise(p * 0.22 + before) - 0.5) + 0.4 * (noise(p * 0.9 + before) - 0.5));
    let uncovered_before = 0.3 + 0.7 * sqrt(clamp(1.0 - ragged / max(reach_before, 1e-3), 0.0, 1.0));
    let left_before = (1.0 - smoothstep(reach_before - 0.15, reach_before, ragged))
        * dried(u + 1.0 - uncovered_before);
    // Sand the sheet lies over now is as wet as sand can be.
    let under_sheet = 1.0 - smoothstep(level - 0.02, level + 0.04, ragged);
    out.gloss = max(max(left, left_before), under_sheet) * above;
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let n = normalize(in.world_normal);
    let p = in.world_position.xyz;
    // On the patterns that repeat every TILE metres; and on home's plane, for
    // what only lies by the island's shore.
    let pat = p.xz + origin.xy;
    let h = p.xz + origin.zw;
    let dx = dpdx(p);
    let dy = dpdy(p);

    let c = clamp(in.color, vec4(0.0), vec4(1.0));
    // Desert, tundra and marsh ride in the tangent (`stream::tile`).
    var clime = vec3(0.0);
@if(VERTEX_TANGENTS)
    clime = clamp(in.world_tangent.xyz, vec3(0.0), vec3(1.0));
    let meadow = max(1.0 - c.r - c.g - c.b - c.a - clime.x - clime.y - clime.z, 0.0);
    var weights = array<f32, LAYERS>(c.r, meadow, c.g, c.a, c.b, clime.x, clime.y, clime.z);
    var total = 0.0;
    for (var i = 0u; i < LAYERS; i++) {
        total += weights[i];
    }

    let away = distance(view.world_position, p);
    let wide = clamp(smoothstep(0.35, 0.75, tiled(pat * (205.0 / TILE), 205.0)) * 0.6 + smoothstep(12.0, 70.0, away), 0.0, 1.0);

    // Rock's three projections, weighted toward the face's own axis.
    var axes = pow(abs(n), vec3(4.0));
    axes /= axes.x + axes.y + axes.z;

    let far = smoothstep(PLAIN_FROM, PLAIN_AT, away);

    var m: Mix;
    var sum = 0.0;
    for (var i = 0u; i < LAYERS; i++) {
        let w = weights[i] / max(total, 1e-4);
        if w < 0.004 {
            continue;
        }
        var t: Taken;
        if far < 1.0 {
            let s = 1.0 / tiles[i / 4u][i % 4u];
            if i == ROCK {
                let tx = take(i, vec2(pat.y, p.y) * s, dx.zy * s, dy.zy * s, wide);
                let ty = take(i, pat * s, dx.xz * s, dy.xz * s, wide);
                let tz = take(i, vec2(pat.x, p.y) * s, dx.xy * s, dy.xy * s, wide);
                t.colour = tx.colour * axes.x + ty.colour * axes.y + tz.colour * axes.z;
                t.arm = tx.arm * axes.x + ty.arm * axes.y + tz.arm * axes.z;
                t.normal = on_x(tx.normal, n) * axes.x + on_y(ty.normal, n) * axes.y + on_z(tz.normal, n) * axes.z;
            } else {
                t = take(i, pat * s, dx.xz * s, dy.xz * s, wide);
                t.normal = on_y(t.normal, n);
            }
        }
        if far > 0.0 {
            let bare = plain(i);
            t.colour = mix(t.colour, bare.colour, far);
            t.arm = mix(t.arm, bare.arm, far);
            // A flat normal, whiteout-blended on any axis, is `n`.
            t.normal = mix(t.normal, n, far);
        }
        // The last mip is the tile's mean.
        let mean = textureSampleLevel(arm, surface, vec2(0.5), i, 16.0).r;
        let b = w * exp2(RELIEF * (t.arm.r - mean));
        m.colour += b * tints[i].rgb * t.colour;
        m.arm += b * t.arm;
        m.normal += b * t.normal;
        sum += b;
    }
    m.colour /= max(sum, 1e-4);
    m.arm /= max(sum, 1e-4);

    // Broad patches lighter and darker, so a layer's tiling does not read as
    // a grid from a distance.
    let patches = 0.86 + 0.24 * (tiled(pat * (184.0 / TILE), 184.0) * 0.65 + tiled(pat * (860.0 / TILE), 860.0) * 0.35);

    var tone = m.colour * patches;
    var rough = clamp(m.arm.g, 0.089, 1.0);
    var bent = normalize(m.normal);
    let up = undropped(p);
    let sw = swash(h, up, now());
    // Wet sand is darker; it shines only where the water has just left it.
    tone *= mix(1.0, 0.6, sw.wet);
    // Under shallow water the sun's light, gathered by the moving surface,
    // wanders over the sand in bright lines; deeper, too little reaches.
    let under = SEA_LEVEL - up;
    let shallows = smoothstep(0.08, 0.35, under) * (1.0 - smoothstep(0.8, 2.6, under));
    if shallows > 0.0 {
        tone *= 1.0 + 0.4 * caustics(h, now(), length(abs(dx.xz) + abs(dy.xz))) * shallows;
    }
    // Fresh wet sand shines in patches where water still stands between
    // the grains, and is never a mirror.
    var pooled = 0.0;
    var film = 0.0;
    if sw.gloss > 0.0 {
        pooled = sw.gloss * smoothstep(0.35, 0.75, noise(h * 1.7) * 0.6 + noise(h * 5.3) * 0.4);
        film = sw.gloss * sw.gloss * mix(0.55, 1.0, noise(h * 0.6));
    }
    rough = mix(rough, mix(0.6, 0.32, pooled), sw.wet);
    // And for a couple of seconds after the sheet slides off it, the sand
    // holds a film of water that mirrors the sky, breaking up as it drains.
    rough = mix(rough, 0.1, film * 0.85);
    // It is darkest where the water has only just left it, lightening as it
    // drains; sand under the sea's edge is darkened the same, so the dark
    // runs on down into the water.
    let drowned = smoothstep(-0.02, 0.1, under);
    tone *= (1.0 - 0.18 * film) * (1.0 - 0.3 * sqrt(max(sw.gloss, drowned)));
    // The sheet of water and the crash's foam on it are the sea's own mesh
    // (`ocean.wesl`); the sand keeps its wet, its shine, and the foam the
    // water leaves stranded, which lies where it was left.
    if sw.stranded > 0.0 {
        let q = h - sw.drift;
        let pattern = lace(q);
        // Foam left on sand is patches of bubbles going flat, not a web: on
        // the ground the web's threads read as cracks.
        let foam = smoothstep(0.72, 0.86, pattern) * sw.stranded * mix(0.75, 0.3, sw.age);
        // Heaped, not painted: lit on its lumps, shaded in its hollows.
        let e = 0.05;
        let bumps = vec2(lace(q + vec2(e, 0.0)) - pattern, lace(q + vec2(0.0, e)) - pattern) / e;
        tone = mix(tone, vec3(mix(0.62, 0.95, smoothstep(0.25, 0.85, pattern))), foam);
        rough = mix(rough, 0.6, foam);
        bent = normalize(bent - vec3(bumps.x, 0.0, bumps.y) * 0.15 * foam);
    }

    pbr_input.material.base_color = vec4(tone, 1.0);
    pbr_input.material.perceptual_roughness = rough;
    pbr_input.material.metallic = m.arm.b;
    pbr_input.diffuse_occlusion *= vec3(m.arm.r);
    pbr_input.N = bent;

@if(PREPASS_PIPELINE)
    let out = deferred_output(in, pbr_input);
@if(!PREPASS_PIPELINE)
    var out: FragmentOutput;
@if(!PREPASS_PIPELINE)
    out.color = apply_pbr_lighting(pbr_input);
@if(!PREPASS_PIPELINE)
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
