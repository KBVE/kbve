// Falling leaves as one mesh with per-vertex colour; sprites carry colour per
// entity and break the batch per leaf. Motion lives in `drift::borne`, and the
// corners are already in the scene, stood up and snapped, when they get here.

import bevy_pbr::render::view_transformations::position_world_to_clip;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var shapes: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var shapes_sampler: sampler;

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // Linear-light leaf colour (see `Leaf::tone`), its alpha the fade.
    @location(5) tone: vec4<f32>,
};

struct Blown {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tone: vec4<f32>,
};

@vertex
fn vertex(vertex: Vertex) -> Blown {
    var out: Blown;
    out.uv = vertex.uv;
    out.tone = vertex.tone;
    out.position = position_world_to_clip(vertex.position);
    return out;
}

@fragment
fn fragment(in: Blown) -> @location(0) vec4<f32> {
    // The texture is only a mask; all colour comes from the vertex.
    let mask = textureSampleLevel(shapes, shapes_sampler, in.uv, 0.0);
    if mask.a < 0.5 {
        discard;
    }
    // A cut-out has no half measures, so a fading leaf loses pixels instead,
    // in an order fixed to the screen so it does not crawl.
    let cell = vec2<u32>(in.position.xy) % vec2<u32>(4u);
    let order = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    if in.tone.a * 16.0 <= order[cell.y * 4u + cell.x] {
        discard;
    }
    return vec4<f32>(in.tone.rgb, 1.0);
}
