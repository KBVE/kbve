// A searchlight's beam (`haze.rs`), swept about the sky.

import bevy_pbr::{
    render::mesh_functions,
    render::forward_io::{Vertex, VertexOutput, decompress_vertex},
    render::view_transformations::position_world_to_clip,
    render::mesh_view_bindings::{view, globals},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> night: vec4<f32>;

const FOOT: f32 = 1.4;
const SPREAD: f32 = 0.035;
const BRIGHT: f32 = 0.11;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let foot = (world_from_local * vec4(vertex.position, 1.0)).xyz;
    let which = vertex.uv_b.x;
    let far = vertex.uv_b.y;
    let t = globals.time;
    let round = t * (0.09 + 0.02 * which) * select(1.0, -1.0, fract(which * 0.5) > 0.25) + which * 2.1;
    let lean = 0.38 + 0.2 * sin(t * 0.13 + which * 1.7);
    let way = normalize(vec3(cos(round) * lean, 1.0, sin(round) * lean));
    let side = normalize(cross(way, vec3(0.0, 0.0, 1.0)));
    let over = cross(side, way);
    let turn = vertex.uv.x * 6.2831853;
    let out_way = side * cos(turn) + over * sin(turn);
    let along = vertex.uv.y * far;
    let world = foot + way * along + out_way * (FOOT + along * SPREAD);

    var out: VertexOutput;
    out.world_position = vec4(world, 1.0);
    out.position = position_world_to_clip(world);
    out.world_normal = out_way;
    out.uv = vertex.uv;
    out.uv_b = vertex.uv_b;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let toward = normalize(view.world_position - in.world_position.xyz);
    let across = abs(dot(normalize(in.world_normal), toward));
    let soft = across * across * across;
    let fade = pow(1.0 - in.uv.y, 2.2);
    let near = saturate(distance(view.world_position, in.world_position.xyz) / 30.0);
    let light = vec3(0.75, 0.88, 1.0) * soft * fade * near * BRIGHT * night.x;
    return vec4(light, 0.0);
}
