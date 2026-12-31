// One of the crowd drawn from baked bones (`people::baked`): no skeleton and
// no animation player, each vertex skinned from a texture of its
// skeleton's poses. The texture has a row a frame and three texels a bone,
// the rows of the bone's matrix. A vertex has its three bones in its colour
// and the first two's weights in its second UV set, the third's being the
// rest. What an instance plays, since when and in what shades is its
// `MeshTag`:
//
//   bits 0-5    the sequence (a row of `clips`)
//   bits 6-9    its speed, tenths over a half
//   bits 10-17  its tint: skin in three bits, cloth in three, hair in two
//   bits 18-31  when it began, sixteenths of a second into the `SPAN`
//
// The tint is handed on as the vertex's colour, which the fragment stage
// multiplies its own by.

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

// Each sequence: its first frame, how many, frames a second, whether it loops.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> clips: array<vec4<f32>, 64>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var bones: texture_2d<f32>;
struct Shades {
    // Where in a tint its shade is, and the bits of it.
    at: vec4<u32>,
    dyes: array<vec4<f32>, 8>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<uniform> shades: Shades;

// The shade a part takes from an instance's tint (`garb`).
fn shade(tag: u32) -> vec4<f32> {
    let tint = (tag >> 10u) & 255u;
    return shades.dyes[(tint >> shades.at.x) & shades.at.y];
}

// Seconds a start is kept within; the hour the time wraps at is four.
const SPAN: f32 = 900.0;

struct Posed {
    position: vec3<f32>,
    normal: vec3<f32>,
}

// A bone's matrix at a frame, a point's row vector times it.
fn bone(index: u32, frame: u32) -> mat4x4<f32> {
    let x = i32(index * 3u);
    let y = i32(frame);
    return mat4x4<f32>(
        textureLoad(bones, vec2(x, y), 0),
        textureLoad(bones, vec2(x + 1, y), 0),
        textureLoad(bones, vec2(x + 2, y), 0),
        vec4(0.0, 0.0, 0.0, 1.0),
    );
}

// The vertex's bones at a frame, blended by its weights: read once for its
// place and its normal both, and not at all where it hangs on fewer.
fn blended(which: vec3<u32>, weight: vec3<f32>, frame: u32) -> mat4x4<f32> {
    var m = bone(which.x, frame) * weight.x;
    if weight.y > 0.0 {
        m = m + bone(which.y, frame) * weight.y;
    }
    if weight.z > 0.0 {
        m = m + bone(which.z, frame) * weight.z;
    }
    return m;
}

// The frame an instance is at, `back` seconds before `t` but no sooner than
// it began: what it played before that is not known.
fn frame_of(tag: u32, t: f32, back: f32) -> u32 {
    let clip = clips[tag & 63u];
    let speed = 0.5 + f32((tag >> 6u) & 15u) * 0.1;
    let began = f32(tag >> 18u) / 16.0;
    var since = t - floor(t / SPAN) * SPAN - began;
    if since < 0.0 {
        since = since + SPAN;
    }
    since = max(since - back, 0.0);
    let frames = max(clip.y, 1.0);
    var f = since * speed * clip.z;
    if clip.w > 0.5 {
        f = f - floor(f / frames) * frames;
    } else {
        f = min(f, frames - 1.0);
    }
    // The frame nearest: a crowd is far off, and two frames blended is
    // every bone read twice.
    var frame = u32(floor(f + 0.5));
    if clip.w > 0.5 {
        frame = frame % u32(frames);
    } else {
        frame = min(frame, u32(frames) - 1u);
    }
    return frame + u32(clip.x);
}

fn posed(place: vec3<f32>, normal: vec3<f32>, colour: vec4<f32>, uv_b: vec2<f32>, frame: u32) -> Posed {
    let which = vec3<u32>(colour.xyz + 0.5);
    let weight = vec3(uv_b.x, uv_b.y, max(1.0 - uv_b.x - uv_b.y, 0.0));
    var out: Posed;
    let m = blended(which, weight, frame);
    out.position = (vec4(place, 1.0) * m).xyz;
    out.normal = normalize((vec4(normal, 0.0) * m).xyz);
    return out;
}

@if(!PREPASS_PIPELINE)
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let tag = mesh_functions::get_tag(vertex_in.instance_index);
    var out: VertexOutput;
@if(VERTEX_UVS_B && VERTEX_COLORS) {
    let pose = posed(vertex.position, vertex.normal, vertex.color, vertex.uv_b, frame_of(tag, now(), 0.0));
    let world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(pose.position, 1.0));
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    out.world_normal = mesh_functions::mesh_normal_local_to_world(pose.normal, vertex_in.instance_index);
    out.uv_b = vertex.uv;
    // Its bones were in its colour: what is handed on is its shade.
    out.color = shade(tag);
}
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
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
@if(VERTEX_UVS_B && VERTEX_COLORS) {
    var normal = vec3(0.0, 1.0, 0.0);
@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS)
    normal = vertex.normal;
    let frame = frame_of(tag, now(), 0.0);
    let pose = posed(vertex.position, normal, vertex.color, vertex.uv_b, frame);
    let world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(pose.position, 1.0));
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(pose.normal, vertex_in.instance_index);
    out.uv_b = vertex.uv_b;
    out.color = shade(tag);
// Where it was a frame ago, so TAA does not smear it: its bones read again
// only where the bake has moved on a frame since.
@if(MOTION_VECTOR_PREPASS) {
    let prev_model = mesh_functions::get_previous_world_from_local(vertex_in.instance_index);
    let frame_then = frame_of(tag, now(), prepass_globals.delta_time);
    var was = pose.position;
    if frame_then != frame {
        was = posed(vertex.position, normal, vertex.color, vertex.uv_b, frame_then).position;
    }
    out.previous_world_position = mesh_functions::mesh_position_local_to_world(prev_model, vec4(was, 1.0));
}
}
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index, world_from_local[3]);
    return out;
}
