// Lights seen from far off (`lights.rs`): a quad turned to the eye for each,
// never less than so many pixels wide, steady, flashing, or running along a
// lane, and drawn as near as a planet that far off would be.

import bevy_pbr::{
    render::mesh_functions,
    render::forward_io::{Vertex, VertexOutput, decompress_vertex},
    render::view_transformations::position_world_to_clip,
    render::mesh_view_bindings::{view, globals},
};

// Its radius in metres and the fewest pixels that is drawn as; metres off
// nearer than which it is gone, and past which.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> shape: vec4<f32>;

// As `space::squeezed`.
const FAR: f32 = 14000000.0;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let rate = vertex.uv_b.x;
    var lit = vertex.color.a;
    var at = vertex.position;
    if rate < 0.0 {
        let t = fract(globals.time * -rate + vertex.uv_b.y);
        at += vertex.normal * t;
        lit *= smoothstep(0.0, 0.12, t) * (1.0 - smoothstep(0.8, 1.0, t));
    } else if rate > 0.0 {
        let t = fract(globals.time * rate + vertex.uv_b.y);
        lit *= exp(-t * 9.0) + 0.04;
    }
    let to = (world_from_local * vec4(at, 1.0)).xyz - view.world_position;
    let away = max(length(to), 1e-3);
    let focal = view.clip_from_view[1][1] * view.viewport.w * 0.5;
    let truly = shape.x / away * focal;
    let wide = max(truly, shape.y);
    // Smaller than it is drawn, it dims, but not by nearly as much.
    lit *= pow(min(truly / wide, 1.0), 0.2);
    lit *= smoothstep(shape.z * 0.5, shape.z, away) * (1.0 - smoothstep(shape.w * 0.5, shape.w, away));
    let drawn = select(away, FAR * (1.0 + log(max(away / FAR, 1.0))), away > FAR);
    let half = select(0.0, wide / focal * drawn, lit > 0.001);
    let corner = view.world_from_view[0].xyz * vertex.uv.x + view.world_from_view[1].xyz * vertex.uv.y;
    let world = view.world_position + to / away * drawn + corner * half;
    var out: VertexOutput;
    out.position = position_world_to_clip(world);
    out.world_position = vec4(world, 1.0);
    out.world_normal = view.world_from_view[2].xyz;
    out.uv = vertex.uv;
    out.uv_b = vertex.uv_b;
    out.color = vec4(vertex.color.rgb, lit);
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let d = length(in.uv);
    let glow = (exp(-d * d * 22.0) * 1.6 + exp(-d * 4.5) * 0.35) * (1.0 - smoothstep(0.7, 1.0, d));
    return vec4(in.color.rgb * in.color.a * glow, 0.0);
}
