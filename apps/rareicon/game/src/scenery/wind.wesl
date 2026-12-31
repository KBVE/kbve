// Plant sway, entirely in the vertex stage so the plants stay one draw call.
// Phase comes from the plant's place in the world so a gust travels across
// neighbours. The view's constants are put in front of this; see
// `iso::shader_constants`.

import bevy_pbr::{
    render::mesh_functions,
    render::mesh_view_bindings::globals,
    render::view_transformations::position_world_to_clip,
};
import rareicon::scenery::weather;

// x: how far the top of a plant swings in the strongest wind, in world units.
// y: how fast the wave oscillates.
// z: how long the wave is across the world; smaller is a longer wave.
// w: strength of the slow gust riding on top of the main wave, in the
//    strongest wind.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> wind: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var atlas: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var atlas_sampler: sampler;
// x: screen texels to a tile across the screen, which the foot is snapped to.
// y: how much of the contact shadow the light leaves.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> grid: vec4<f32>;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // Sway weight in .x only, in the mesh's colour slot.
    @location(5) weight: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// On a whole screen texel, along the view so nothing moves: a plant between
// two samples drops or doubles rows of its pixels.
fn on_the_grid(at: vec3<f32>) -> vec3<f32> {
    let k = grid.x;
    return ACROSS * (round(dot(at, ACROSS) * k) / k)
        + UPWARD * (round(dot(at, UPWARD) * k) / k)
        + BACK * dot(at, BACK);
}

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    out.uv = vertex.uv;

    let at = mesh_functions::get_world_from_local(vertex.instance_index)[3].xyz;
    let foot = on_the_grid(at);

    // Baked per row, not derived from uv: uv measures the fixed 32px canvas,
    // not the plant's own height.
    let give = vertex.weight.x;

    // A single sine reads as mechanical, so a slower gust wave rides on top.
    // Amplitude only, as the crowns do: a lull shortens travel, not the shiver.
    let strength = weather::strength(globals.time);
    let world_x = at.x * ISO_TILE + vertex.position.x;
    let phase = globals.time * wind.y + world_x * wind.z;
    let gust = sin(globals.time * wind.y * 0.23 + world_x * wind.z * 0.31) * (wind.w * strength);
    // Whole pixels: a fractional shift makes nearest-filtered rows disagree
    // and the plant swims inside its outline.
    let x = vertex.position.x + round((sin(phase) + gust) * (wind.x * strength) * give);
    let y = vertex.position.y;

    var placed: vec3<f32>;
    if y <= 0.0 {
        // Below the foot is the plant's shadow and the leaves that droop
        // toward the viewer: stood up they would go into the ground, so they
        // lie on it, lifted toward the eye rather than up the screen.
        placed = foot + ACROSS * (x / ISO_K) + TOWARD * (-y / (ISO_K * ISO_SQUASH)) + BACK * 0.05;
    } else {
        placed = foot + ACROSS * (x / ISO_K) + UPWARD * (y / ISO_K);
    }
    out.position = position_world_to_clip(placed);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let colour = textureSample(atlas, atlas_sampler, in.uv);
    // Only the shadow is part-transparent; discarding empty texels skips
    // blending the empty half of every canvas.
    if colour.a < 0.02 {
        discard;
    }
    // The shadow is the only part-transparent art.
    if colour.a < 0.99 {
        return vec4<f32>(colour.rgb, colour.a * grid.y);
    }
    return colour;
}
