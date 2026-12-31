// A creature drawn from its vertex animation textures (`vat::Vat`): no
// skeleton, each vertex put where the bake sampled it at its sequence's
// moment, the two frames either side blended. Every creature of a kind and
// level is one mesh and one material, so a crowd is one instanced draw; what
// each plays and since when is its `MeshTag`:
//
//   bits 0-4    the sequence (a row of `clips`)
//   bits 5-9    its speed, in tenths
//   bits 10-31  when it began, milliseconds into the hour the time wraps at
//
// The vertex's place in the textures is its second UV set, as the bake left
// it: (column, row of its frame's block), V turned as glTF turns it. Positions and normals are in the
// creature's own space. The same file is every pass's vertex shader, so a
// shadow and a G-buffer are of the creature as drawn; its fragment is the
// StandardMaterial's.

import bevy_pbr::{
    render::mesh_functions,
    render::view_transformations::position_world_to_clip,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@if(!PREPASS_PIPELINE)
import bevy_pbr::{
    render::forward_io::{Vertex, VertexOutput, decompress_vertex},
    render::mesh_view_bindings::globals,
};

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

// Each sequence: its first frame, how many, frames a second, whether it
// loops; and the textures' layout: texels across, rows a frame.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> clips: array<vec4<f32>, 32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> grid: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var positions: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var normals: texture_2d<f32>;

const HOUR: f32 = 3600.0;

struct Posed {
    position: vec3<f32>,
    normal: vec3<f32>,
}

// The frame `frame` of the vertex at `cell`.
fn texel(cell: vec2<u32>, frame: u32) -> vec2<i32> {
    let rows = u32(grid.y);
    return vec2<i32>(i32(cell.x), i32(frame * rows + cell.y));
}

// The vertex as its instance's sequence has it `back` seconds before `t`, but
// no sooner than it began: what it played before that is not known.
fn posed(cell: vec2<u32>, tag: u32, t: f32, back: f32) -> Posed {
    let clip = clips[tag & 31u];
    let speed = f32((tag >> 5u) & 31u) * 0.1;
    let began = f32(tag >> 10u) * 0.001;
    var since = t - began;
    if since < 0.0 {
        since = since + HOUR;
    }
    since = max(since - back, 0.0);
    let frames = max(clip.y, 1.0);
    var f = since * speed * clip.z;
    if clip.w > 0.5 {
        f = f - floor(f / frames) * frames;
    } else {
        f = min(f, frames - 1.0);
    }
    let i0 = u32(floor(f));
    var i1 = i0 + 1u;
    if clip.w > 0.5 {
        i1 = i1 % u32(frames);
    } else {
        i1 = min(i1, u32(frames) - 1u);
    }
    let a = fract(f);
    let first = u32(clip.x);
    let p0 = textureLoad(positions, texel(cell, first + i0), 0).xyz;
    let p1 = textureLoad(positions, texel(cell, first + i1), 0).xyz;
    let n0 = textureLoad(normals, texel(cell, first + i0), 0).xyz;
    let n1 = textureLoad(normals, texel(cell, first + i1), 0).xyz;
    var out: Posed;
    out.position = mix(p0, p1, a);
    out.normal = normalize(mix(n0, n1, a));
    return out;
}

// glTF's V runs the other way from Blender's, and the exporter turns it:
// the bake's row r + 0.5 arrives as 0.5 - r.
fn cell_of(uv_b: vec2<f32>) -> vec2<u32> {
    return vec2<u32>(u32(floor(uv_b.x)), u32(floor(1.0 - uv_b.y)));
}

@if(!PREPASS_PIPELINE)
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let tag = mesh_functions::get_tag(vertex_in.instance_index);
    var out: VertexOutput;
@if(VERTEX_UVS_B) {
    let pose = posed(cell_of(vertex.uv_b), tag, now(), 0.0);
    let world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(pose.position, 1.0));
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
@if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(pose.normal, vertex_in.instance_index);
    out.uv_b = vertex.uv_b;
}
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_in.instance_index);
@if(VERTEX_COLORS)
    out.color = vertex.color;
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
    let tag = mesh_functions::get_tag(vertex_in.instance_index);
    var out: VertexOutput;
@if(VERTEX_UVS_B) {
    let cell = cell_of(vertex.uv_b);
    let pose = posed(cell, tag, now(), 0.0);
    let world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(pose.position, 1.0));
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(pose.normal, vertex_in.instance_index);
    out.uv_b = vertex.uv_b;
// Where the vertex was a frame ago, so TAA does not smear it.
@if(MOTION_VECTOR_PREPASS) {
    let prev_model = mesh_functions::get_previous_world_from_local(vertex_in.instance_index);
    let was = posed(cell, tag, now(), prepass_globals.delta_time);
    out.previous_world_position = mesh_functions::mesh_position_local_to_world(prev_model, vec4(was.position, 1.0));
}
}
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_in.instance_index);
@if(VERTEX_COLORS)
    out.color = vertex.color;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index, world_from_local[3]);
    return out;
}
