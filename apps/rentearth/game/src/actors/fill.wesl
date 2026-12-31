// A soft light from the eye on whoever is marked in the G-buffer, and a rim
// of it round their edge, under what light there is already (`fill.rs`).

import bevy_render::{
    view::View,
    utils::octahedral_decode,
};

struct Fill {
    soft: vec4<f32>,
    rim: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var gbuffer: texture_2d<u32>;
@group(0) @binding(2) var depths: texture_depth_2d;
@group(0) @binding(3) var<uniform> fill: Fill;

// Bevy's flags (`bevy_pbr::deferred::types`): lit, takes shadows and is out
// of the fog.
const FLAGS: u32 = 7u;
const MARKED: u32 = 4u;
// What black cloth is taken to throw back, past its own lifted colour.
const LEAST: f32 = 0.004;
const NEAR: f32 = 90.0;
const FAR: f32 = 180.0;

@fragment
fn fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(at.xy);
    let g = textureLoad(gbuffer, px, 0);
    if ((g.a >> 24u) & FLAGS) != MARKED {
        discard;
    }
    let depth = textureLoad(depths, px, 0);
    let uv = (at.xy - view.viewport.xy) / view.viewport.zw;
    let place = view.world_from_clip * vec4(uv * vec2(2.0, -2.0) + vec2(-1.0, 1.0), depth, 1.0);
    let off = view.world_position - place.xyz / place.w;
    let far = length(off);
    let to_eye = off / far;
    let n = octahedral_decode(vec2(f32(g.a & 0xFFFu), f32((g.a >> 12u) & 0xFFFu)) / 4095.0);

    let base = pow(vec3(f32(g.r & 0xFFu), f32((g.r >> 8u) & 0xFFu), f32((g.r >> 16u) & 0xFFu)) / 255.0, vec3(2.2));
    let lit_from = normalize(to_eye + vec3(0.0, 0.7, 0.0));
    let wrap = clamp(dot(n, lit_from) * 0.5 + 0.5, 0.0, 1.0);
    let lifted = pow(base, vec3(0.8));
    let thrown = lifted / (1.0 + 2.0 * lifted) + LEAST;
    let edge = pow(1.0 - clamp(dot(n, to_eye), 0.0, 1.0), 4.0) * smoothstep(-0.4, 0.6, n.y);
    let light = thrown * fill.soft.rgb * wrap * wrap * wrap + fill.rim.rgb * edge;
    return vec4(light * (1.0 - smoothstep(NEAR, FAR, far)), 0.0);
}
