// A StandardMaterial with effects on top, each its own function, switched on
// by the data (`surface::Surface`, from a scene's surfaces.json):
//
//   glow       emitted light; an unlit surface's colour
//   scanlines  opacity from a still base, a sliding band and sliding noise
//   uv_scroll  the surface's textures slide over it
//   sway       vertices moved: "flutter" (Unreal's cloth) or "grass"
//
// A surface with none of them draws exactly as its StandardMaterial would.
// The same file is every pass's shader: the main pass, the prepass (and so
// shadows and the deferred G-buffer), so a swaying vertex is where it is
// drawn in all of them. City pieces are neither skinned nor morphed, and
// this shader does neither.

import bevy_pbr::{
    render::pbr_fragment::pbr_input_from_standard_material,
    render::pbr_functions::alpha_discard,
    render::mesh_functions,
    render::view_transformations::position_world_to_clip,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
// A prepass with no fragment stage (a shadow's, say) declares no fragment
// output: the fragment stage below is only there when one is drawn.
@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
import bevy_pbr::{
    prepass::io::FragmentOutput,
    deferred::functions::deferred_output,
};
@if(!PREPASS_PIPELINE)
import bevy_pbr::{
    render::forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    render::pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
    render::mesh_view_bindings::globals,
};

@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

// The prepass binds the frame's globals at its own place and declares no
// name for them (as `terrain.wesl` finds).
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

// Slots, as `surface::Slots` fills them:
//   0  which effects: glow, scanlines, uv_scroll, sway kind (0, 1 flutter, 2 grass)
//   1  glow: linear colour times strength
//   2  scanlines' band: tile, speed u, speed v, UV set
//   3  scanlines' noise: tile, speed u, speed v, UV set
//   4  scanlines: mix, exp, the base's UV set
//   5  uv_scroll: speed u, speed v
//   6  sway: wind (flutter) x, y, z; exp (flutter) or strength (grass)
//   7  the wind (`wind::Wind::slots`): heading x, heading z, veer, ground speed
//   8  the wind: gust, veer period, gust period, swell period
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> slots: array<vec4<f32>, 11>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var base_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var tiled: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var band_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var noise_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var<storage, read> tread: vec4<f32>;

fn on(slot: f32) -> bool {
    return slot > 0.5;
}

// ---- the wind ---------------------------------------------------------
// The same functions as `wind::Wind`'s, of the same parameters and the
// frame's time: the CPU and the GPU agree on the wind without it being
// sent every frame. Every period divides the hour the time wraps at.

const TAU: f32 = 6.2831853;
// Metres after which every pattern here repeats (`planet::TILE`); the world's
// origin is told within it (`slots[10]`).
const TILE: f32 = 4096.0;

fn wind_heading(t: f32) -> vec2<f32> {
    let mean = slots[7].xy;
    let across = vec2(-mean.y, mean.x);
    return normalize(mean + across * slots[7].z * cos(TAU * t / slots[8].y));
}

// 0 to 1: fronts a gust period apart moving downwind at the ground speed,
// rising and falling over the swell period.
fn wind_gust(p: vec2<f32>, t: f32) -> f32 {
    let spacing = max(slots[7].w, 0.1) * slots[8].z;
    let along = dot(p, slots[7].xy) + slots[10].z;
    let front = 0.5 + 0.5 * sin(TAU * (along / spacing - t / slots[8].z));
    let swell = 0.5 + 0.5 * sin(TAU * (along / (spacing * 5.0) - t / slots[8].w));
    return front * front * swell;
}

// The ground wind's strength against what the city's surfaces were tuned at
// (`wind::REFERENCE_GROUND`).
fn wind_strength() -> f32 {
    return slots[7].w / 6.0;
}

// ---- sway -------------------------------------------------------------

// Unreal's cloth: each vertex moved along its wind by its height (cm, the
// mesh's own up) times sin(2 pi (height - time)) ^ exp; harder as the wind
// blows and gusts over it.
fn flutter(local: vec3<f32>, foot: vec3<f32>, t: f32) -> vec3<f32> {
    let height = local.y * 100.0;
    let s = sin(TAU * (height - t));
    let wave = sign(s) * pow(abs(s), slots[6].w);
    let blowing = wind_strength() * (0.6 + 0.8 * wind_gust(foot.xz, t));
    return slots[6].xyz * wave * height / 100.0 * blowing;
}

// Grass leans downwind by its height over the piece's foot, as far as the
// wind blows, further as each gust front passes over it, with a flicker of
// its own so tufts side by side are not one sheet.
fn grass(world: vec3<f32>, foot: vec3<f32>, t: f32) -> vec3<f32> {
    let height = max(world.y - foot.y, 0.0);
    let gust = wind_gust(world.xz, t);
    let flicker = 0.08 * sin(t * 2.3 + dot(world.xz + slots[10].xy, vec2(1108.0, 847.0) * (TAU / TILE)));
    let lean = slots[6].w * wind_strength() * height * (0.35 + 0.65 * gust + flicker);
    let heading = wind_heading(t);
    return vec3(heading.x, 0.0, heading.y) * lean + trodden(world, height);
}

// Pushed aside and down by whoever walks through it: `tread` is where they
// stand and, in w, how far about them; nothing where w is nought.
fn trodden(world: vec3<f32>, height: f32) -> vec3<f32> {
    let by = tread;
    let off = world.xz - by.xz;
    let away = length(off);
    if by.w <= 0.0 || away >= by.w || abs(world.y - by.y) > 2.0 {
        return vec3(0.0);
    }
    let close = 1.0 - away / by.w;
    let out = off / max(away, 1e-3);
    return vec3(out.x, 0.0, out.y) * close * close * height * 1.6 - vec3(0.0, close * height * 0.45, 0.0);
}

// Grass drier in some places and lusher in others, in patches some metres
// across: every tile of it is the same mesh.
fn patched(world: vec3<f32>) -> vec4<f32> {
    if slots[0].w < 1.5 || slots[0].w > 2.5 {
        return vec4(1.0);
    }
    let p = world.xz + slots[10].xy;
    let dry = 0.5 + 0.25 * (sin(dot(p, vec2(137.0, 85.0) * (TAU / TILE))) + sin(dot(p, vec2(59.0, -150.0) * (TAU / TILE)) + 1.7));
    let light = 0.5 + 0.5 * sin(dot(p, vec2(202.0, -111.0) * (TAU / TILE)) + 4.1);
    let tone = mix(vec3(0.9, 1.05, 0.9), vec3(1.25, 1.1, 0.68), dry * dry);
    return vec4(tone * (0.85 + 0.3 * light), 1.0);
}

// A banner hung from its mount: pushed across its own face (`across`, the
// mesh's z) by the wind blowing through it, with a wave running down it,
// both growing with the depth under the mount; banners side by side out of
// step by where they hang.
fn banner(world: vec3<f32>, foot: vec3<f32>, across: vec3<f32>, t: f32) -> vec3<f32> {
    let depth = max(foot.y - world.y, 0.0);
    let heading = wind_heading(t);
    let through = dot(vec3(heading.x, 0.0, heading.y), across);
    let blowing = wind_strength() * (0.5 + 0.8 * wind_gust(foot.xz, t));
    let phase = dot(foot.xz + slots[10].xy, vec2(241.0, 463.0) * (TAU / TILE));
    let wave = sin(TAU * (depth / 4.5 - t * 0.6) + phase);
    let ripple = 0.35 * sin(TAU * (depth / 3.0 - t * 1.1) + phase * 2.0);
    let swing = slots[6].w * depth * blowing * (0.6 * through + wave + ripple);
    return across * swing;
}

fn sway(local: vec3<f32>, world: vec3<f32>, foot: vec3<f32>, across: vec3<f32>, t: f32) -> vec3<f32> {
    let kind = slots[0].w;
    if kind > 2.5 {
        return banner(world, foot, across, t);
    }
    if kind > 1.5 {
        return grass(world, foot, t);
    }
    if kind > 0.5 {
        return flutter(local, foot, t);
    }
    return vec3(0.0);
}

// ---- vertex -----------------------------------------------------------

@if(!PREPASS_PIPELINE)
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var out: VertexOutput;
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(vertex.position, 1.0));
    world = vec4(world.xyz + sway(vertex.position, world.xyz, world_from_local[3].xyz, normalize(world_from_local[2].xyz), now()), 1.0);
    let tone = patched(world.xyz);
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
@if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_in.instance_index);
@if(VERTEX_COLORS)
    out.color = vertex.color * tone;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index, world_from_local[3]);
    return out;
}

@if(PREPASS_PIPELINE)
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var out: VertexOutput;
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(vertex.position, 1.0));
    let still = world.xyz;
    world = vec4(still + sway(vertex.position, still, world_from_local[3].xyz, normalize(world_from_local[2].xyz), now()), 1.0);
    let tone = patched(still);
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_in.instance_index);
@if(VERTEX_COLORS)
    out.color = vertex.color * tone;
// Where the vertex was a frame ago, sway and all, so TAA does not smear it.
@if(MOTION_VECTOR_PREPASS) {
    let prev_model = mesh_functions::get_previous_world_from_local(vertex_in.instance_index);
    let prev = mesh_functions::mesh_position_local_to_world(prev_model, vec4(vertex.position, 1.0));
    out.previous_world_position = vec4(prev.xyz + sway(vertex.position, prev.xyz, prev_model[3].xyz, normalize(prev_model[2].xyz), then()), 1.0);
}
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index, world_from_local[3]);
    return out;
}

// ---- fragment ---------------------------------------------------------

@if(!PREPASS_PIPELINE || PREPASS_FRAGMENT)
fn uv_set(in: VertexOutput, which: f32) -> vec2<f32> {
@if(VERTEX_UVS_B)
    if which > 0.5 {
        return in.uv_b;
    }
@if(VERTEX_UVS_A)
    return in.uv;
@if(!VERTEX_UVS_A)
    return vec2(0.0);
}

// Unreal's hologram: mix(base, band, mix) * noise ^ exp, each texture's red,
// the band and the noise sliding.
@if(!PREPASS_PIPELINE || PREPASS_FRAGMENT)
fn scanlines(in: VertexOutput) -> f32 {
    let t = now();
    let band_uv = uv_set(in, slots[2].w) * slots[2].x + slots[2].yz * t;
    let noise_uv = uv_set(in, slots[3].w) * slots[3].x + slots[3].yz * t;
    let base = textureSample(base_texture, tiled, uv_set(in, slots[4].z)).r;
    let band = textureSample(band_texture, tiled, band_uv).r;
    let noise = textureSample(noise_texture, tiled, noise_uv).r;
    return clamp(mix(base, band, slots[4].x) * pow(max(noise, 0.0), slots[4].y), 0.0, 1.0);
}

@if(!PREPASS_PIPELINE || PREPASS_FRAGMENT)
@fragment
fn fragment(vertex_output: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var in = vertex_output;
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);

@if(VERTEX_UVS_A)
    if on(slots[0].z) {
        in.uv = in.uv + slots[5].xy * now();
    }

    var pbr_input = pbr_input_from_standard_material(in, is_front);
    if on(slots[0].y) {
        pbr_input.material.base_color.a = scanlines(in);
    }
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );
    if on(slots[0].x) {
        pbr_input.material.emissive = vec4(slots[1].rgb, 1.0);
    }

@if(PREPASS_PIPELINE)
    let out = deferred_output(in, pbr_input);
@if(!PREPASS_PIPELINE)
    var out: FragmentOutput;
@if(!PREPASS_PIPELINE) {
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        // Unlit, a glow is its colour.
        var colour = pbr_input.material.base_color;
        if on(slots[0].x) {
            colour = vec4(slots[1].rgb, colour.a);
        }
        out.color = colour;
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
