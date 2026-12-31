// The ground's vertex stage, every pass's: each vertex morphed toward its
// parent tile's grid as the eye draws away, so a tile that gives way to its
// parent is already its shape, and dropped to where it lies on the planet's
// sphere about the eye, as the far sea is.

import bevy_pbr::{
    render::mesh_functions,
    render::view_transformations::position_world_to_clip,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};

// Where the eye stands over the ground (x, z), the planet's radius, and the
// eye's height over the ground under it: the eye's own, not the view's,
// which in a shadow's pass is the light's.
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var<storage, read> round: vec4<f32>;

// Dropped by a half-angle's sine squared: one less a cosine this near one is
// nothing at all.
fn rounded(world: vec3<f32>) -> vec3<f32> {
    let over = length(world.xz - round.xy);
    let half = sin(over / round.z * 0.5);
    return world - vec3(0.0, 2.0 * round.z * half * half, 0.0);
}

// How far along a vertex is to its parent's grid at `off` from the eye,
// for a parent that takes the tile's place at `reach`: from half of it, and
// there by 0.85, short of the swap by more than the eye moves between
// choosing tiles and showing them.
fn slid(off: f32, reach: f32) -> f32 {
    return clamp((off - 0.5 * reach) / (0.35 * reach), 0.0, 1.0);
}

// The first uv carries how far the vertex moves to lie on its parent's
// grid and how far off the parent takes its place; the second, the same of
// the parent toward its own.
fn placed(world: vec3<f32>, morph: vec4<f32>) -> vec3<f32> {
    let off = length(vec2(length(world.xz - round.xy), round.w));
    let lift = morph.x * slid(off, morph.y) + morph.z * slid(off, morph.w);
    return rounded(world + vec3(0.0, lift, 0.0));
}

fn morph_of(vertex: Vertex) -> vec4<f32> {
    var morph = vec4(0.0, 1.0, 0.0, 1.0);
@if(VERTEX_UVS_A)
    morph = vec4(vertex.uv, morph.zw);
@if(VERTEX_UVS_B)
    morph = vec4(morph.xy, vertex.uv_b);
    return morph;
}

@if(!PREPASS_PIPELINE)
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var out: VertexOutput;
    let world = placed(mesh_functions::mesh_position_local_to_world(world_from_local, vec4(vertex.position, 1.0)).xyz, morph_of(vertex_in));
    out.world_position = vec4(world, 1.0);
    out.position = position_world_to_clip(world);
@if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(VERTEX_COLORS)
    out.color = vertex.color;
// Not a tangent: the climate's layers' weights, passed as they are.
@if(VERTEX_TANGENTS)
    out.world_tangent = vertex.tangent;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

@if(PREPASS_PIPELINE)
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var out: VertexOutput;
    let world = placed(mesh_functions::mesh_position_local_to_world(world_from_local, vec4(vertex.position, 1.0)).xyz, morph_of(vertex_in));
    out.world_position = vec4(world, 1.0);
    out.position = position_world_to_clip(world);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(VERTEX_COLORS)
    out.color = vertex.color;
@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_TANGENTS)
    out.world_tangent = vertex.tangent;
@if(MOTION_VECTOR_PREPASS) {
    let prev_model = mesh_functions::get_previous_world_from_local(vertex_in.instance_index);
    out.previous_world_position = vec4(placed(mesh_functions::mesh_position_local_to_world(prev_model, vec4(vertex.position, 1.0)).xyz, morph_of(vertex_in)), 1.0);
}
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}
