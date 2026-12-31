// A surface lit as the turntable lit it: the matcap looked up by which way
// the surface faces the camera, times its skin.

import bevy_pbr::{
    render::forward_io::VertexOutput,
    render::mesh_view_bindings::view,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var skin: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var skin_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var light: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var light_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> scale: vec4<f32>;
// The grade every bought pack gets (see `actor::fauna::graded`): saturation,
// floor, ceiling and kinship, and the field green it pulls toward.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var<uniform> grade: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var<uniform> kin: vec4<f32>;

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3<f32>(0.0031308));
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

// `graded`, on the colour as drawn rather than on a sheet's pixels: it works
// in sRGB, as the sheets' bytes are.
fn graded(linear: vec3<f32>) -> vec3<f32> {
    let luma = vec3<f32>(0.299, 0.587, 0.114);
    var c = to_srgb(clamp(linear, vec3<f32>(0.0), vec3<f32>(1.0)));
    let grey = dot(c, luma);
    c = vec3<f32>(grey) + (c - vec3<f32>(grey)) * grade.x;
    let anchor = grey / dot(kin.rgb, luma);
    c = c * (1.0 - grade.w) + kin.rgb * anchor * grade.w;
    c = clamp(vec3<f32>(grade.y) + c * (grade.z - grade.y), vec3<f32>(0.0), vec3<f32>(1.0));
    return to_linear(c);
}

// A 4x4 ordered dither, in art pixels: the camera draws one texel to one.
const BAYER = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let facing = normalize((view.view_from_world * vec4<f32>(normalize(in.world_normal), 0.0)).xyz);
    let on_ball = vec2<f32>(facing.x, -facing.y) * 0.5 + 0.5;
    var lit = textureSample(light, light_sampler, on_ball).rgb;
    if scale.y > 0.0 {
        let at = vec2<u32>(in.position.xy) % 4u;
        // A function's own copy: naga will not index a constant array by a
        // value only known as the shader runs.
        var bayer = BAYER;
        let nudge = ((bayer[at.y * 4u + at.x] + 0.5) / 16.0 - 0.5) * scale.z;
        lit = floor(lit * scale.y + 0.5 + nudge) / scale.y;
    }
    lit = lit * scale.x;
    let albedo = textureSample(skin, skin_sampler, in.uv).rgb;
    return vec4<f32>(graded(albedo * lit), 1.0);
}
