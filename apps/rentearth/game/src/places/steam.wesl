// Steam off a grate (`haze.rs`): puffs rising, spreading and thinning, each
// turned to the eye and fading into what it meets.

import bevy_pbr::{
    render::mesh_functions,
    render::forward_io::{Vertex, VertexOutput, decompress_vertex},
    render::view_transformations::{position_world_to_clip, depth_ndc_to_view_z},
    render::mesh_view_bindings::{view, globals},
    prepass::utils::prepass_depth,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> night: vec4<f32>;

const TAKES: f32 = 5.0;
const RISE: f32 = 6.5;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let vent = (world_from_local * vec4(vertex.position, 1.0)).xyz;
    let seed = vertex.uv_b.y;
    let age = fract(globals.time / TAKES + vertex.uv_b.x);
    let turn = seed * 6.2832;
    let drift = vec3(cos(turn) * 0.5 + 0.9, 0.0, sin(turn) * 0.5 + 0.3) * age * age * 1.6;
    let at = vent + vec3(0.0, RISE * (1.0 - pow(1.0 - age, 1.6)), 0.0) + drift;
    let size = 0.35 + 1.7 * age;
    let spin = turn + age * (seed - 0.5) * 3.0;
    let c = vec2(cos(spin), sin(spin));
    let corner = vec2(vertex.uv.x * c.x - vertex.uv.y * c.y, vertex.uv.x * c.y + vertex.uv.y * c.x);
    let world = at + (view.world_from_view[0].xyz * corner.x + view.world_from_view[1].xyz * corner.y) * size;

    var out: VertexOutput;
    out.world_position = vec4(world, 1.0);
    out.position = position_world_to_clip(world);
    out.world_normal = vec3(0.0, 1.0, 0.0);
    out.uv = vertex.uv;
    out.uv_b = vec2(age, seed);
    return out;
}

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2(0.1031, 0.11369));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
        mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x),
        u.y,
    );
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let age = in.uv_b.x;
    let seed = in.uv_b.y;
    let p = in.uv * 1.7 + seed * 40.0;
    let wisp = noise(p) * 0.6 + noise(p * 2.3 + 9.0) * 0.4;
    let body = smoothstep(1.0, 0.1, length(in.uv) + (wisp - 0.5) * 0.9);
    let life = smoothstep(0.0, 0.12, age) * (1.0 - age) * (1.0 - age);
    let behind = depth_ndc_to_view_z(prepass_depth(in.position, 0u));
    let here = depth_ndc_to_view_z(in.position.z);
    let clear = saturate((here - behind) / 0.8);
    let a = body * life * clear * 0.42;
    let light = mix(vec3(0.62, 0.66, 0.72), vec3(0.11, 0.1, 0.1), night.x);
    return vec4(light * a, a);
}
