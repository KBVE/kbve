// A glow turned to the eye (`lamps.rs`): a lamp, a beacon or a craft's light.
// The mesh's normal is the way it shines, uv its corner, uv_b its radius and
// blink, and its colour's alpha where in the blink it is.

import bevy_pbr::{
    render::mesh_functions,
    render::forward_io::{Vertex, VertexOutput, decompress_vertex},
    render::view_transformations::position_world_to_clip,
    render::mesh_view_bindings::{view, globals},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> night: vec4<f32>;

// Of the distance, the least a glow is across; and of its brightness, the
// least it keeps when drawn wider than it is.
const LEAST: f32 = 0.0022;
const DIMMEST: f32 = 0.22;
// Of its brightness, what is seen by day of a light that is on by day.
const BY_DAY: f32 = 0.3;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let at = (world_from_local * vec4(vertex.position, 1.0)).xyz;
    let to_eye = view.world_position - at;
    let far = max(length(to_eye), 1e-3);
    let toward = to_eye / far;

    var bright = 1.0;
    if dot(vertex.normal, vertex.normal) > 0.01 {
        let face = normalize((world_from_local * vec4(vertex.normal, 0.0)).xyz);
        bright = smoothstep(-0.15, 0.7, dot(face, toward));
    }
    let blink = vertex.uv_b.y;
    var lit = night.x;
    if blink > 0.0 {
        let t = fract(globals.time / blink + vertex.color.a);
        let flash = smoothstep(0.0, 0.06, t) * (1.0 - smoothstep(0.2, 0.5, t));
        lit = mix(BY_DAY, 1.0, night.x) * (0.06 + 0.94 * flash);
    } else if blink < 0.0 {
        lit = mix(BY_DAY, 1.0, night.x);
    }
    let radius = max(vertex.uv_b.x, 1e-3);
    let size = max(radius, far * LEAST);
    let share = radius / size;
    bright *= lit * max(share * share, DIMMEST);
    // Off its post, toward the eye.
    let world = at + toward * min(radius * 0.5, far * 0.4)
        + (view.world_from_view[0].xyz * vertex.uv.x + view.world_from_view[1].xyz * vertex.uv.y)
            * size * step(0.002, bright);

    var out: VertexOutput;
    out.world_position = vec4(world, 1.0);
    out.position = position_world_to_clip(world);
    out.world_normal = toward;
    out.uv = vertex.uv;
    out.uv_b = vertex.uv_b;
    out.color = vec4(vertex.color.rgb * bright, 1.0);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let r = length(in.uv);
    let edge = saturate(1.0 - r);
    let core = exp(-r * r * 60.0) * 2.0;
    let halo = edge * edge * edge * 0.35;
    return vec4(in.color.rgb * (core + halo), 0.0);
}
