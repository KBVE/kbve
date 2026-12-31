// What grows on the land and the stones lying on it, in every pass: plants
// swaying on their stems, far trees as cards turned to the eye, grass laid
// on the ground's own slope, and mossed stone.

import bevy_pbr::{
    render::pbr_fragment::pbr_input_from_standard_material,
    render::pbr_functions::alpha_discard,
    render::mesh_functions,
    render::mesh_view_bindings::view,
    render::view_transformations::position_world_to_clip,
    render::pbr_bindings::{base_color_texture, base_color_sampler},
};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
import bevy_pbr::{
    prepass::io::FragmentOutput,
    deferred::functions::deferred_output,
};
@if(!PREPASS_PIPELINE)
import bevy_pbr::{
    render::forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    render::mesh_view_bindings::globals,
};


// The prepass binds the frame's globals at its own place and declares no
// name for them.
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

fn then() -> f32 {
@if(PREPASS_PIPELINE)
    return prepass_globals.time - prepass_globals.delta_time;
@if(!PREPASS_PIPELINE)
    return globals.time - globals.delta_time;
}

// Slots, as `flora::Flora` fills them:
//   0  kind (0 plant, 1 card, 2 grass, 3 stone, 4 bird, 5 butterfly, 6 mote,
//      7 beast, 8 far grass), metres it is drawn from and
//      to, and how soft its stem is, or how rusted a stone
//   1  the wind (`wind::Wind::slots`): heading x, heading z, veer, ground speed
//   2  the wind: gust, veer period, gust period, swell period
//   3  the world's origin on the patterns, and on the gusts' fronts
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> slots: array<vec4<f32>, 4>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage, read> tread: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<storage, read> sun: vec4<f32>;
// A stone's grain, or the cards' normals.
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var detail: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var detail_sampler: sampler;

const TAU: f32 = 6.2831853;
// Metres after which every pattern here repeats (`planet::TILE`).
const TILE: f32 = 4096.0;

fn is(kind: f32) -> bool {
    return abs(slots[0].x - kind) < 0.5;
}

// ---- the wind, as `surface.wesl` has it -------------------------------

fn wind_heading(t: f32) -> vec3<f32> {
    let mean = slots[1].xy;
    let across = vec2(-mean.y, mean.x);
    let way = normalize(mean + across * slots[1].z * cos(TAU * t / slots[2].y));
    return vec3(way.x, 0.0, way.y);
}

fn wind_gust(p: vec2<f32>, t: f32) -> f32 {
    let spacing = max(slots[1].w, 0.1) * slots[2].z;
    let along = dot(p, slots[1].xy) + slots[3].z;
    let front = 0.5 + 0.5 * sin(TAU * (along / spacing - t / slots[2].z));
    let swell = 0.5 + 0.5 * sin(TAU * (along / (spacing * 5.0) - t / slots[2].w));
    return front * front * swell;
}

fn wind_strength() -> f32 {
    return slots[1].w / 6.0;
}

fn patterned(p: vec2<f32>, waves: vec2<f32>) -> f32 {
    return sin(dot(p + slots[3].xy, waves * (TAU / TILE)));
}

// Pushed aside and down by whoever walks through it.
fn trodden(world: vec3<f32>, height: f32) -> vec3<f32> {
    let off = world.xz - tread.xz;
    let away = length(off);
    if tread.w <= 0.0 || away >= tread.w || abs(world.y - tread.y) > 2.0 {
        return vec3(0.0);
    }
    let close = 1.0 - away / tread.w;
    let out = off / max(away, 1e-3);
    return vec3(out.x, 0.0, out.y) * close * close * height * 1.4 - vec3(0.0, close * height * 0.5, 0.0);
}

// ---- where a vertex stands --------------------------------------------

// A stem bends by its height, a bough bobs, and its leaves flutter: `loose`
// is how free of the wood a vertex is.
fn plant(local: vec3<f32>, world: vec3<f32>, foot: vec3<f32>, loose: f32, t: f32) -> vec3<f32> {
    let height = clamp(world.y - foot.y, 0.0, 20.0);
    let gust = wind_gust(foot.xz, t);
    let own = patterned(foot.xz, vec2(683.0, 1171.0)) * 3.0;
    let blows = wind_strength();
    let soft = slots[0].w;
    let bend = blows * (0.25 + 0.6 * gust + 0.12 * sin(t * 1.1 + own))
        * mix(0.0011 * height * height, 0.28 * height, soft);
    let bob = loose * blows * (0.35 + gust) * sin(t * 1.9 + own + dot(local, vec3(0.9, 0.5, 0.7)));
    let flutter = loose * blows * (0.4 + 0.6 * gust) * sin(t * 6.7 + dot(local, vec3(5.1, 3.7, 4.3)));
    let reach = mix(1.0, 0.25, soft);
    var moved = wind_heading(t) * (bend + (0.05 * bob + 0.02 * flutter) * reach)
        + vec3(0.0, (0.035 * bob + 0.02 * flutter) * reach, 0.0);
    if soft > 0.5 {
        moved += trodden(world, height);
    }
    return world + moved;
}

// How far over its range a thing `hash` of the way through its kind is at
// `d` metres: grown in over the first tenth, sunk away over the last sixth.
fn grown(d: f32, hash: f32) -> f32 {
    let near = slots[0].y;
    let far = slots[0].z;
    let into = smoothstep(near, near * 1.1 + 0.01, d);
    let off = mix(far * 0.84, far * 0.95, hash);
    return into * (1.0 - smoothstep(off, off + far * 0.05, d));
}

// Which way a card by `root` faces, and its upright, leant back for an eye
// looking down on it.
struct Facing {
    right: vec3<f32>,
    up: vec3<f32>,
    to: vec3<f32>,
}

fn facing(root: vec3<f32>) -> Facing {
    var out: Facing;
    let to = normalize(view.lod_view_world_position - root);
    let flat = normalize(vec3(to.x, 0.0, to.z) + vec3(1e-5, 0.0, 0.0));
    out.right = vec3(flat.z, 0.0, -flat.x);
    let leant = cross(to, out.right);
    out.up = normalize(mix(vec3(0.0, 1.0, 0.0), leant, 0.8 * clamp(to.y, 0.0, 1.0)));
    out.to = cross(out.right, out.up);
    return out;
}

// The corner's offset from its root rides in the second uv, and is in its
// place already (`scatter::Cards`).
fn card(world: vec3<f32>, corner: vec2<f32>, hash: f32, t: f32) -> vec3<f32> {
    let root = world - vec3(corner.x, corner.y, corner.x);
    let size = grown(distance(view.lod_view_world_position, root), hash);
    let face = facing(root);
    let bend = wind_strength() * (0.25 + 0.6 * wind_gust(root.xz, t)) * 0.0011 * corner.y * corner.y;
    return root + (face.right * corner.x + face.up * corner.y) * size + wind_heading(t) * bend * size;
}

// A tile of grass lies on the plane its transform leans it to, and on the
// saddle its four corners leave over that, by its tag: each corner's share
// grown, six bits, and the saddle in half centimetres, eight.
fn grass(local: vec3<f32>, root: vec2<f32>, hash: f32, model: mat4x4<f32>, tag: u32, t: f32) -> vec3<f32> {
    let middle = model[3].xyz;
    let up = normalize(model[1].xyz);
    let flip = vec2(
        select(-1.0, 1.0, patterned(middle.xz, vec2(911.0, 353.0)) > 0.0),
        select(-1.0, 1.0, patterned(middle.xz, vec2(-577.0, 797.0)) > 0.0),
    );
    let on = root * flip;
    let f = clamp(on / 4.0 + 0.5, vec2(0.0), vec2(1.0));
    let corners = vec4<f32>(vec4(tag, tag >> 6u, tag >> 12u, tag >> 18u) & vec4(63u)) / 63.0;
    let share = mix(mix(corners.x, corners.y, f.x), mix(corners.z, corners.w, f.x), f.y);
    let saddle = (f32(tag >> 24u) - 128.0) * 0.005;
    let lift = saddle * (2.0 * f.x - 1.0) * (2.0 * f.y - 1.0);
    let foot = middle + vec3(on.x, lift - (up.x * on.x + up.z * on.y) / up.y - 0.03, on.y);
    let d = distance(view.lod_view_world_position, foot);
    let tall = 0.72 + 0.28 * patterned(foot.xz, vec2(149.0, -97.0)) * patterned(foot.xz, vec2(61.0, 173.0));
    let size = grown(d, hash) * smoothstep(hash * 0.9, hash * 0.9 + 0.12, share) * mix(0.55, 1.0, share) * tall;
    let off = vec3((local.xz - root) * flip, 0.0);
    // Broader further off, as fewer of them are more than a pixel across.
    let broad = 1.0 + d * 0.022;
    let blade = vec3(off.x * broad, local.y, off.y * broad) * size;
    let height = blade.y;
    let gust = wind_gust(foot.xz, t);
    let flicker = 0.1 * sin(t * 2.3 + hash * TAU + dot(foot.xz, vec2(0.9, 0.6)));
    let lean = 0.6 * wind_strength() * height * (0.3 + 0.75 * gust + flicker);
    let blown = wind_heading(t) * lean - vec3(0.0, 0.35 * lean * lean / max(height, 0.05), 0.0);
    return foot + blade + blown + trodden(foot + blade, height);
}

// `wings` is one on a wing: spread by `lift` radians over the level.
fn winged(off: vec3<f32>, wings: f32, lift: f32) -> vec3<f32> {
    let open = vec3(off.x * cos(lift), off.y + abs(off.x) * sin(lift), off.z);
    return mix(off, open, wings);
}

fn turned(off: vec3<f32>, heading: f32) -> vec3<f32> {
    let s = sin(heading);
    let c = cos(heading);
    return vec3(off.x * c + off.z * s, off.y, off.z * c - off.x * s);
}

// A bird pecks about its root until its flock's tag says when it lifted and
// which way (`wild::lifted`).
fn bird(local: vec3<f32>, uv: vec2<f32>, root: vec2<f32>, own: f32, model: mat4x4<f32>, tag: u32, t: f32) -> vec3<f32> {
    let foot = (model * vec4(root.x, 0.0, root.y, 1.0)).xyz;
    let off = vec3(local.x - root.x, local.y, local.z - root.y);
    var gone = t - f32(tag & 0xffffu) / 16.0;
    gone = select(gone, gone + 3600.0, gone < -1800.0) - own * 0.7;
    if tag == 0u || gone <= 0.0 {
        let folded = vec3(off.x * 0.2, off.y - abs(off.x) * 0.08, off.z - abs(off.x) * 0.4);
        var at = mix(off, folded, uv.y);
        let peck = smoothstep(0.3, 0.7, sin(t * 0.8 + own * 40.0)) * (0.5 + 0.5 * sin(t * 8.0 + own * 9.0));
        at.y -= at.z * peck * 0.8;
        return foot + turned(at, own * 43.0 + 0.4 * sin(t * 0.5 + own * 20.0));
    }
    let heading = f32((tag >> 16u) & 255u) / 256.0 * TAU + (own - 0.5) * 1.2;
    let climbs = exp(-0.25 * gone);
    let out = 10.0 * (gone - 0.5 * (1.0 - exp(-2.0 * gone)));
    let up = 16.0 * (1.0 - climbs);
    let aside = (1.0 - exp(-gone)) * 1.6 * sin(gone * 1.2 + own * TAU);
    let beats = sin(gone * TAU * (5.0 + 2.5 * own)) * 0.9 + 0.15;
    var at = winged(off, uv.y, beats);
    at.y += at.z * 0.45 * climbs;
    let size = 1.0 - smoothstep(9.0, 11.0, gone);
    return foot + turned(at * size + vec3(aside, up, out), heading);
}

fn fluttered(foot: vec3<f32>, own: f32, t: f32) -> vec3<f32> {
    let o = own * 60.0;
    return foot + vec3(
        1.5 * sin(t * 0.53 + o) + 0.4 * sin(t * 1.7 + o * 3.0),
        0.75 + 0.25 * sin(t * 0.9 + o * 2.0) + 0.07 * sin(t * 8.0 + o),
        1.5 * cos(t * 0.47 + o * 1.3) + 0.4 * sin(t * 1.9 + o),
    );
}

fn butterfly(local: vec3<f32>, uv: vec2<f32>, root: vec2<f32>, own: f32, model: mat4x4<f32>, t: f32) -> vec3<f32> {
    let foot = (model * vec4(root.x, 0.0, root.y, 1.0)).xyz;
    let at = fluttered(foot, own, t);
    let way = fluttered(foot, own, t + 0.1) - at;
    let off = vec3(local.x - root.x, local.y, local.z - root.y);
    let size = grown(distance(view.lod_view_world_position, at), own);
    return at + turned(winged(off, uv.y, 0.35 + 1.0 * abs(sin(t * 10.0 + own * TAU))), atan2(way.x, way.z)) * size;
}

// Metres a side of the box about the eye the motes drift through.
const BOX: f32 = 16.0;

fn mote(seed: vec3<f32>, uv: vec2<f32>, own: f32, t: f32) -> vec3<f32> {
    let eye = view.lod_view_world_position;
    let drift = vec3(slots[1].x, 0.0, slots[1].y) * t * 0.25
        + vec3(sin(t * 0.37 + own * 50.0), 0.7 * sin(t * 0.29 + own * 80.0), cos(t * 0.41 + own * 30.0)) * 0.5;
    let off = (fract((seed * BOX + drift - eye) / BOX + 0.5) - 0.5) * BOX;
    let d = length(off);
    let to = -off / max(d, 1e-3);
    let right = normalize(vec3(to.z, 0.0, -to.x) + vec3(1e-5, 0.0, 0.0));
    let up = cross(to, right);
    let size = 0.0065 * (0.6 + 0.8 * own) * smoothstep(0.8, 2.0, d) * (1.0 - smoothstep(6.0, 7.8, d));
    return eye + off + (right * uv.x + up * uv.y) * size;
}

fn sward(world: vec3<f32>, local: vec3<f32>, uv: vec2<f32>, root: vec2<f32>, own: f32, t: f32) -> vec3<f32> {
    let off = vec3(local.x - root.x, uv.x, local.z - root.y);
    let foot = world - off;
    let d = distance(view.lod_view_world_position, foot);
    // Seen from over it, it would be specks on bare ground.
    let over = (view.lod_view_world_position.y - foot.y) / max(d, 1.0);
    let size = grown(d, own) * (1.0 - smoothstep(0.1, 0.25, over));
    let lean = 0.5 * wind_strength() * uv.x * (0.3 + 0.75 * wind_gust(foot.xz, t));
    return foot + off * size + wind_heading(t) * lean * size;
}

fn stood(vertex_position: vec3<f32>, uv: vec2<f32>, uv_b: vec2<f32>, loose: f32, model: mat4x4<f32>, tag: u32, t: f32) -> vec3<f32> {
    let world = mesh_functions::mesh_position_local_to_world(model, vec4(vertex_position, 1.0)).xyz;
    if is(1.0) {
        return card(world, uv_b, loose, t);
    }
    if is(2.0) {
        return grass(vertex_position, uv_b, loose, model, tag, t);
    }
    if is(3.0) || is(7.0) {
        return world;
    }
    if is(4.0) {
        return bird(vertex_position, uv, uv_b, loose, model, tag, t);
    }
    if is(8.0) {
        return sward(world, vertex_position, uv, uv_b, loose, t);
    }
    if is(5.0) {
        return butterfly(vertex_position, uv, uv_b, loose, model, t);
    }
    if is(6.0) {
        return mote(vertex_position, uv, loose, t);
    }
    return plant(vertex_position, world, model[3].xyz, loose, t);
}

// Each plant's own tone, by its tag; the grass's and the far trees' by place.
fn toned(colour: vec4<f32>, world: vec3<f32>, tag: u32) -> vec4<f32> {
    if is(3.0) {
        return vec4(colour.rgb, f32(tag & 255u) / 255.0);
    }
    if is(2.0) || is(8.0) {
        let dry = 0.5 + 0.25 * (patterned(world.xz, vec2(137.0, 85.0)) + patterned(world.xz, vec2(59.0, -150.0)));
        let light = 0.5 + 0.5 * patterned(world.xz, vec2(202.0, -111.0));
        let tone = mix(vec3(0.88, 1.04, 0.9), vec3(1.3, 1.08, 0.72), dry * dry);
        return vec4(colour.rgb * tone * (0.85 + 0.3 * light), 1.0);
    }
    if is(1.0) || slots[0].x > 3.5 {
        return vec4(colour.rgb, 1.0);
    }
    let tone = f32(tag & 255u) / 255.0;
    return vec4(colour.rgb * mix(vec3(0.82, 0.92, 0.84), vec3(1.2, 1.08, 0.86), tone), 1.0);
}

// ---- vertex -----------------------------------------------------------

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let model = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let tag = mesh_functions::get_tag(vertex_in.instance_index);
    var out: VertexOutput;
    let world = stood(vertex.position, vertex.uv, vertex.uv_b, vertex.color.a, model, tag, now());
    out.world_position = vec4(world, 1.0);
    out.position = position_world_to_clip(world);
    out.uv = vertex.uv;
    out.uv_b = vertex.uv_b;
    out.color = toned(vertex.color, world, tag);
@if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
    var normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
    // Grass is lit for the most part as the ground it covers is.
    if is(2.0) {
        normal = normalize(normal * 0.45 + normalize(model[1].xyz));
    }
    out.world_normal = normal;
}
@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
    let was = mesh_functions::get_previous_world_from_local(vertex_in.instance_index);
    out.previous_world_position = vec4(stood(vertex.position, vertex.uv, vertex.uv_b, vertex.color.a, was, tag, then()), 1.0);
}
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index, model[3]);
    return out;
}

// ---- fragment ---------------------------------------------------------

// One mesh's place in its range to another's: a share of pixels that falls
// elsewhere each frame, for the antialiasing to blend; still in shadows.
@if(VISIBILITY_RANGE_DITHER)
fn crossfaded(at: vec2<f32>, dither: i32) {
    if dither == 0 {
        return;
    }
    var frame = 0u;
@if(PREPASS_PIPELINE && DEFERRED_PREPASS) {
    frame = prepass_globals.frame_count % 64u;
}
    let on = floor(at) + 5.588238 * f32(frame);
    let grain = fract(52.9829189 * fract(dot(on, vec2(0.06711056, 0.00583715)))) * 16.0;
    let gone = f32(select(dither, dither + 16, dither < 0));
    if (grain < gone) == (dither > 0) {
        discard;
    }
}

// A stone's grain from its own three axes, and moss on what faces up.
@if(!PREPASS_PIPELINE || PREPASS_FRAGMENT)
fn stone(p: vec3<f32>, n: vec3<f32>, mossy: f32) -> vec4<f32> {
    var axes = pow(abs(n), vec3(4.0));
    axes /= axes.x + axes.y + axes.z;
    let grain = textureSample(detail, detail_sampler, p.zy * 0.6).rgb * axes.x
        + textureSample(detail, detail_sampler, p.xz * 0.6).rgb * axes.y
        + textureSample(detail, detail_sampler, p.xy * 0.6).rgb * axes.z;
    let broad = textureSample(detail, detail_sampler, p.xz * 0.13 + p.y * 0.07).r;
    let moss = smoothstep(0.5, 0.75, n.y * 0.75 + broad * 0.5 - grain.r * 0.25 + (mossy - 0.65) * 0.8);
    return vec4(grain, moss);
}

// Bark's furrows, from its own picture's lightness.
@if(!PREPASS_PIPELINE || PREPASS_FRAGMENT)
fn furrowed(n: vec3<f32>, uv: vec2<f32>, p: vec3<f32>) -> vec3<f32> {
    let step = 1.5 / 1024.0;
    let here = textureSample(base_color_texture, base_color_sampler, uv).g;
    let aside = textureSample(base_color_texture, base_color_sampler, uv + vec2(step, 0.0)).g;
    let below = textureSample(base_color_texture, base_color_sampler, uv + vec2(0.0, step)).g;
    let px = dpdx(p);
    let py = dpdy(p);
    let ux = dpdx(uv);
    let uy = dpdy(uv);
    let a = cross(py, n);
    let b = cross(n, px);
    let t = a * ux.x + b * uy.x;
    let s = a * ux.y + b * uy.y;
    let long = inverseSqrt(max(max(dot(t, t), dot(s, s)), 1e-20));
    return normalize(n - (t * (aside - here) + s * (below - here)) * long * 4.0);
}

// What a leaf's dark side lets through: its normal turned to the light, so
// far as the leaf is thin, and shadowed as any surface is.
@if(!PREPASS_PIPELINE || PREPASS_FRAGMENT)
fn lit(n: vec3<f32>) -> vec4<f32> {
    let facing = dot(n, sun.xyz);
    if facing >= 0.0 {
        return vec4(n, 0.0);
    }
    return vec4(normalize(n - sun.xyz * facing * 1.45), -facing);
}

@if(!PREPASS_PIPELINE || PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
@if(VISIBILITY_RANGE_DITHER)
    crossfaded(in.position.xy, in.visibility_range_dither);

    var pbr_input = pbr_input_from_standard_material(in, is_front);
    var colour = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );
    var n = normalize(in.world_normal);
    if is(3.0) {
        let look = stone(vec3(in.uv, in.uv_b.x), n, in.color.a);
        let moss = vec3(0.085, 0.12, 0.03) * (0.7 + look.x);
        let bare = in.color.rgb * look.rgb * mix(vec3(1.0), vec3(0.8, 0.45, 0.27), slots[0].w);
        colour = vec4(mix(bare, moss * (0.5 + in.color.g), look.w), 1.0);
        pbr_input.material.perceptual_roughness = mix(0.82, 0.96, look.w);
        n = normalize(n + vec3(look.r - 0.5, 0.0, look.g - 0.5) * 0.5);
    } else if is(1.0) {
        let face = facing(in.world_position.xyz);
        let m = textureSample(detail, detail_sampler, in.uv).xyz * 2.0 - 1.0;
        n = normalize(face.right * m.x + face.up * m.y + face.to * m.z);
    }
    if is(0.0) {
        let bark = furrowed(n, in.uv, in.world_position.xyz);
        n = select(n, bark, in.uv_b.x < 0.5);
    }
    if is(6.0) {
        n = sun.xyz;
    }
    if is(1.0) || is(2.0) || is(8.0) || (is(0.0) && in.uv_b.x > 0.5) {
        let through = lit(n);
        n = through.xyz;
        colour = vec4(colour.rgb * mix(vec3(1.0), vec3(1.15, 1.2, 0.6), through.w), colour.a);
    }
    pbr_input.material.base_color = colour;
    pbr_input.N = n;

@if(PREPASS_PIPELINE)
    let out = deferred_output(in, pbr_input);
@if(!PREPASS_PIPELINE)
    var out: FragmentOutput;
@if(!PREPASS_PIPELINE)
    out.color = main_pass_post_lighting_processing(pbr_input, apply_pbr_lighting(pbr_input));
    return out;
}
