// The lawn and its tufts, unlit as `StandardMaterial` drew them, with the
// shade of what is built round about handed on in the alpha; see
// `scenery::built::shade`.

import bevy_pbr::render::forward_io::VertexOutput;
import rareicon::{blood, built_shade, ground_shade, lawn};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var image: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var image_sampler: sampler;
// The alpha below which a texel is not there; nought for the lawn.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> mask: vec4<f32>;

// What of its colour a lawn's pixel keeps on the outline of a back lip.
const OUTLINE_INK: f32 = 0.55;

// Puddles: where the lawn lies low enough to hold water, a pixel at a time,
// filling in as `iso::globals`'s texel 4 says the ground has soaked. Small
// and few even when it is soaked through, and only on the level, so none
// stands on a slope or a flight.
const PUDDLES: f32 = 0.7;
const PUDDLE_DEEPEST: f32 = 0.9;
const PUDDLE_FULLEST: f32 = 0.77;
const PUDDLE: vec3<f32> = vec3<f32>(0.20, 0.24, 0.30);
const MUD: vec3<f32> = vec3<f32>(0.16, 0.11, 0.07);

fn lumpy(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = lawn::scatter(i).x;
    let b = lawn::scatter(i + vec2<f32>(1.0, 0.0)).x;
    let c = lawn::scatter(i + vec2<f32>(0.0, 1.0)).x;
    let d = lawn::scatter(i + vec2<f32>(1.0, 1.0)).x;
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// How much of a puddle the lawn pixel at `ground` is: nought dry, one under
// water, a half on its rim.
fn puddled(ground: vec2<f32>) -> f32 {
    let soaked = lawn::globals(4).x;
    if soaked <= 0.0 {
        return 0.0;
    }
    let here = built_shade::read(ground).y;
    let level = abs(built_shade::read(ground + vec2<f32>(0.5, 0.0)).y - here)
        + abs(built_shade::read(ground - vec2<f32>(0.5, 0.0)).y - here)
        + abs(built_shade::read(ground + vec2<f32>(0.0, 0.5)).y - here)
        + abs(built_shade::read(ground - vec2<f32>(0.0, 0.5)).y - here);
    if level > 0.02 {
        return 0.0;
    }
    let pixel = floor(ground * 16.0) / 16.0;
    let low = lumpy(pixel / PUDDLES) * 0.7 + lumpy(pixel / PUDDLES * 2.7 + 9.0) * 0.3;
    let line = mix(PUDDLE_DEEPEST, PUDDLE_FULLEST, soaked);
    return select(select(0.0, 0.5, low > line - 0.03), 1.0, low > line);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let texel = textureSample(image, image_sampler, in.uv);
    if texel.a < mask.x {
        discard;
    }
    let ground = vec2<f32>(in.world_position.x, -in.world_position.z);
    let lined = select(1.0, OUTLINE_INK, built_shade::on_a_back_edge(ground));
    var colour = blood::over(lawn::repainted(texel.rgb, ground), ground, 0);
    // The lawn's own pixels only: a tuft stands up out of the water.
    if mask.x <= 0.0 {
        let wet = puddled(ground);
        // Wet through before it holds water: the lawn darkens as it soaks.
        colour = colour * (1.0 - 0.12 * lawn::globals(4).x);
        colour = select(colour, mix(colour * 0.7, PUDDLE, vec3<f32>(0.75)), wet >= 1.0);
        colour = select(colour, mix(colour, MUD, 0.55), wet > 0.0 && wet < 1.0);
    }
    return vec4<f32>(
        colour * lined,
        ground_shade::alpha(built_shade::at(ground), ground),
    );
}
