// A staff's banner. The card stands still; each row of the art is read a
// whole number of pixels aside, so the cloth moves without a texel being
// resampled. The view's constants are put in front of this.

import bevy_pbr::{
    render::mesh_view_bindings::globals,
    render::view_transformations::position_world_to_clip,
};
import rareicon::scenery::cloth;
import rareicon::scenery::weather;

// x: how far the tail swings in the strongest wind, in pixels. y: how fast
// the wave runs down the cloth. z: rows to a radian of it. w: how far the
// tail leans the way the wind blows across the screen, as a share of the
// swing.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> motion: vec4<f32>;
// x, y: the art in pixels. z: the margin either side of it the tail swings
// into. w: how much of its colour a fold keeps.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> art: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var banner: texture_2d<f32>;

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // Its cloth: offset in .x, rate in .y. Not named `cloth`: that is the
    // import.
    @location(5) beat: vec4<f32>,
};

// What is the same for every pixel of a banner, worked out once a vertex:
// the clock on its beat, its turn of the wave, the wind's strength, and how
// far its tail leans with it.
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) held: vec4<f32>,
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    out.position = position_world_to_clip(vertex.position);
    out.uv = vertex.uv;
    let offset = vertex.beat.x;
    let clock = cloth::held(globals.time, vertex.beat.y, offset);
    // The banner faces south, so only the wind's east-west share swings it
    // across the screen; east is to the right.
    out.held = vec4<f32>(
        clock * motion.y + offset * 6.2831855,
        weather::strength(clock) * motion.x,
        motion.w * weather::heading(clock).x,
        0.0,
    );
    return out;
}

// A quicker, shorter ripple riding the main wave, as a share of its swing:
// one wave alone reads as the cloth drifting, not flapping.
const FLUTTER: f32 = 0.45;

// How much shorter the wave is at the tail than at the bar.
const WHIP: f32 = 0.6;

// Whole pixels: the bar holds the top still, the tail swings furthest.
fn aside(row: f32, held: vec4<f32>) -> f32 {
    let down = clamp(row / art.y, 0.0, 1.0);
    let hang = down * sqrt(down);
    // The wave shortens toward the free end, so the tail whips and the top
    // only sways.
    let phase = held.x - row * (1.0 + WHIP * down) / motion.z;
    let wave = sin(phase) + FLUTTER * sin(phase * 2.3 + 1.7);
    return round((wave + held.z) * held.y * hang);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let card = floor(in.uv * vec2<f32>(art.x + art.z * 2.0, art.y));
    let shift = aside(card.y, in.held);
    let x = i32(card.x - art.z - shift);
    if x < 0 || x >= i32(art.x) {
        discard;
    }
    var colour = textureLoad(banner, vec2<i32>(x, i32(card.y)), 0);
    if colour.a < 0.5 {
        discard;
    }
    // A row set aside from the one above is where the cloth turns: toward
    // the light on the upper left it catches it, away from it it is shaded.
    let turn = shift - aside(card.y - 1.0, in.held);
    if turn > 0.0 {
        colour = vec4<f32>(colour.rgb * art.w, 1.0);
    } else if turn < 0.0 {
        colour = vec4<f32>(min(colour.rgb * (2.0 - art.w) * 0.9, vec3<f32>(1.0)), 1.0);
    }
    return colour;
}
