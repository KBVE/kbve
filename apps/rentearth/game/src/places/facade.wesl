// A city wall by night (`facade.rs`): its StandardMaterial, with lit panes or
// slots over it and its own lights turned up. Its textures' tiles are four
// metres square, u along the wall and v up it.

import bevy_pbr::{
    render::pbr_fragment::pbr_input_from_standard_material,
    render::pbr_functions::alpha_discard,
};

@if(MESHLET_MESH_MATERIAL_PASS)
import bevy_pbr::meshlet::visibility_buffer_resolve::resolve_vertex_output;
@if(!MESHLET_MESH_MATERIAL_PASS)
import bevy_pbr::render::mesh_bindings::mesh;

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@if(!PREPASS_PIPELINE)
import bevy_pbr::{
    render::forward_io::{VertexOutput, FragmentOutput},
    render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    render::pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};

@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

// x the wall's kind, y how far on the night is.
@if(BINDLESS) {
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage> wall_indices: array<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage> walls: array<vec4<f32>>;
}
@else {
@group(constants::MATERIAL_BIND_GROUP) @binding(50) var<uniform> wall: vec4<f32>;
}

var<private> kind: f32;
var<private> night: f32;

fn read_wall(slot: u32) {
@if(BINDLESS)
    let wall = walls[wall_indices[slot]];
    kind = wall.x;
    night = wall.y;
}

const WARM: vec3<f32> = vec3(1.0, 0.62, 0.28);
const COOL: vec3<f32> = vec3(0.62, 0.85, 1.0);

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2(0.1031, 0.11369));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

// How far inside a box's edges a point is, its edges softened by a pixel.
fn boxed(f: vec2<f32>, low: vec2<f32>, high: vec2<f32>, soft: vec2<f32>) -> f32 {
    let a = smoothstep(low - soft, low + soft, f);
    let b = 1.0 - smoothstep(high - soft, high + soft, f);
    return a.x * a.y * b.x * b.y;
}

// A room's light, behind the pane at `id`: whole floors of offices at once,
// the rest one by one, each coming on in its own time.
fn room(id: vec2<f32>, share: f32) -> vec3<f32> {
    let office = step(0.86, hash(vec2(id.y, 19.0)));
    let chance = hash(id + 3.7);
    let lit = step(chance, mix(share, 0.92, office));
    let on = saturate((night - hash(id + 41.0) * 0.85) * 12.0);
    let cool = max(office, step(0.84, hash(id + 71.0)));
    var tint = mix(WARM, COOL, cool);
    let odd = hash(id + 113.0);
    tint = select(tint, vec3(1.0, 0.16, 0.5), odd > 0.982);
    tint = select(tint, vec3(0.1, 0.9, 0.85), odd < 0.016);
    return tint * lit * on * (0.25 + 0.75 * hash(id + 157.0));
}

fn panes(uv: vec2<f32>, wide: vec2<f32>) -> vec3<f32> {
    let id = floor(uv);
    let f = fract(uv);
    let glass = boxed(f, vec2(0.07, 0.07), vec2(0.96, 0.96), wide * 0.7);
    // A blind part of the way down, and the light falling off from it.
    let blind = smoothstep(0.0, 0.03, f.y - 0.5 * hash(id + 211.0) + 0.2);
    let near = room(id, 0.36) * glass * mix(0.35, 1.0, blind) * (1.25 - 0.5 * abs(f.x - 0.5));
    let mean = mix(WARM, COOL, 0.3) * 0.2 * night;
    return mix(near, mean, smoothstep(0.5, 1.6, max(wide.x, wide.y))) * 1.7;
}

fn slots(uv: vec2<f32>, wide: vec2<f32>) -> vec3<f32> {
    let id = floor(uv);
    let f = fract(uv);
    let band = step(0.6, hash(vec2(id.y, 5.0)));
    let slot = boxed(f, vec2(0.14, 0.4), vec2(0.86, 0.6), wide * 0.7);
    let near = room(id + 503.0, 0.5) * slot * band;
    return near * (1.0 - smoothstep(0.5, 1.6, max(wide.x, wide.y))) * 2.2;
}

@fragment
fn fragment(
@if(MESHLET_MESH_MATERIAL_PASS)
    @builtin(position) frag_coord: vec4<f32>,
@if(!MESHLET_MESH_MATERIAL_PASS)
    vertex_output: VertexOutput,
@if(!MESHLET_MESH_MATERIAL_PASS)
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
@if(MESHLET_MESH_MATERIAL_PASS)
    let vertex_output = resolve_vertex_output(frag_coord);
@if(MESHLET_MESH_MATERIAL_PASS)
    let is_front = true;
    var in = vertex_output;
@if(MESHLET_MESH_MATERIAL_PASS)
    read_wall(in.material_bind_group_slot);
@if(!MESHLET_MESH_MATERIAL_PASS)
    read_wall(mesh[in.instance_index].material_and_lightmap_bind_group_slot & 0xffffu);
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);

    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );

    var glow = pbr_input.material.emissive.rgb * mix(0.7, 2.6, night);
@if(VERTEX_UVS_A) {
@if(MESHLET_MESH_MATERIAL_PASS)
    let wide = abs(in.ddx_uv) + abs(in.ddy_uv);
@if(!MESHLET_MESH_MATERIAL_PASS)
    let wide = fwidth(in.uv);
    let upright = 1.0 - smoothstep(0.2, 0.4, abs(pbr_input.world_normal.y));
    if kind > 1.5 {
        glow += slots(in.uv, wide) * upright;
    } else if kind > 0.5 {
        glow += panes(in.uv, wide) * upright;
    }
}
    pbr_input.material.emissive = vec4(glow, pbr_input.material.emissive.a);

@if(PREPASS_PIPELINE)
    let out = deferred_output(in, pbr_input);
@if(!PREPASS_PIPELINE)
    var out: FragmentOutput;
@if(!PREPASS_PIPELINE) {
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
