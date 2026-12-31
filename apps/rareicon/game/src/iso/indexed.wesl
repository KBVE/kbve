// A card whose sheet holds palette indices rather than colours: a byte a
// pixel, read without filtering and looked up in a row of colours, index 0
// clear. Unlit and cut out as the cards' own material draws the rest. What of
// it is over the player is seen through, dithered as a cut-out must be. Its
// cell and tint are its row of `iso::table`, as `face.wesl` reads them. The
// view's constants, `OVER_ROUND` and `TABLE_WIDE` are put in front of this.

import bevy_pbr::{render::forward_io::VertexOutput, render::mesh_functions};

// One in y if nothing of it is seen through.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> mode: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var sheet: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var palette: texture_2d<f32>;
// `iso::globals`: texel 1 the middle of the player's body in the scene, w one
// while they are not aboard a ship.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var iso_globals: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var table: texture_2d<u32>;

fn srgb_to_linear(c: f32) -> f32 {
    return select(pow((c + 0.055) / 1.055, 2.4), c / 12.92, c <= 0.04045);
}

// Bayer's 4x4, as the cloud rims are dithered: held still on the screen.
fn bayer(at: vec2<f32>) -> f32 {
    let m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    let i = (u32(at.x) % 4u) + (u32(at.y) % 4u) * 4u;
    return (m[i] + 0.5) / 16.0;
}

// How far a pixel at `p` is seen through: well inside the round about the
// player's middle, most of it; nought for what is no nearer the camera than
// the player, which hides nothing of them.
fn over(p: vec3<f32>) -> f32 {
    let under = textureLoad(iso_globals, vec2<i32>(1, 0), 0);
    if under.w == 0.0 || dot(p, BACK) <= dot(under.xyz, BACK) {
        return 0.0;
    }
    let off = p - under.xyz;
    let apart = length(vec2<f32>(dot(off, ACROSS), dot(off, UPWARD))) / OVER_ROUND;
    return clamp((1.0 - apart) * 2.0, 0.0, 0.7);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let at = mesh_functions::get_tag(in.instance_index) * 2u;
    let x = i32(at % TABLE_WIDE);
    let y = i32(at / TABLE_WIDE);
    let a = textureLoad(table, vec2<i32>(x, y), 0);
    let b = textureLoad(table, vec2<i32>(x + 1, y), 0);
    let turn = bitcast<vec4<f32>>(a);
    let srgb = unpack4x8unorm(b.z);
    let tint = vec4<f32>(
        srgb_to_linear(srgb.r),
        srgb_to_linear(srgb.g),
        srgb_to_linear(srgb.b),
        srgb.a,
    );
    let uv = vec2<f32>(
        turn.x * in.uv.x + turn.z * in.uv.y,
        turn.y * in.uv.x + turn.w * in.uv.y,
    ) + bitcast<vec2<f32>>(b.xy);
    let size = vec2<f32>(textureDimensions(sheet));
    let texel = clamp(vec2<i32>(floor(uv * size)), vec2<i32>(0), vec2<i32>(size) - 1);
    let index = i32(round(textureLoad(sheet, texel, 0).r * 255.0));
    if index == 0 || (mode.y == 0.0 && over(in.world_position.xyz) > bayer(in.position.xy)) {
        discard;
    }
    let colour = textureLoad(palette, vec2<i32>(index, 0), 0) * tint;
    return vec4<f32>(colour.rgb, select(1.0, colour.a, tint.a < 1.0));
}
