// Smoke over the shown picture; see `iso::smoke`. Worked in the art pixels
// the weather is, so it stays put as the view pans.

import bevy_pbr::render::forward_io::VertexOutput;

// `iso::globals`: texel 5 the seconds in w, 6 the window's top left on the
// world in art pixels and window pixels to one, 7 the hour's light, 8 the
// grid's top left and its size in art pixels.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var iso_globals: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var smoke: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var smoke_sampler: sampler;

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2<f32>(1.0, 0.0));
    let c = hash(i + vec2<f32>(0.0, 1.0));
    let d = hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn wisps(p: vec2<f32>) -> f32 {
    return noise(p) * 0.6 + noise(p * 2.3 + 23.0) * 0.4;
}

// Darker and warmer than the mist, and an ember's glow from under it at night.
const SMOKE: vec3<f32> = vec3<f32>(0.36, 0.33, 0.31);
const EMBER: vec3<f32> = vec3<f32>(0.95, 0.52, 0.22);
const WISP: f32 = 22.0;
const CURLS: vec2<f32> = vec2<f32>(0.05, -0.09);

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let view = textureLoad(iso_globals, vec2<i32>(6, 0), 0);
    let grid = textureLoad(iso_globals, vec2<i32>(8, 0), 0);
    let seconds = textureLoad(iso_globals, vec2<i32>(5, 0), 0).w;
    let light = textureLoad(iso_globals, vec2<i32>(7, 0), 0).rgb;
    let art = floor(in.position.xy / view.z + view.xy);
    let uv = (art + 0.5 - grid.xy) / max(grid.zw, vec2<f32>(1.0));
    let lies = textureSampleLevel(smoke, smoke_sampler, uv, 0.0).r;
    // Broken into wisps, then banded in quarters as the art is shaded.
    let broken = lies * (0.55 + 0.75 * wisps(art / WISP + seconds * CURLS));
    let thick = floor(clamp(broken, 0.0, 1.0) * 4.0) / 4.0;
    if thick <= 0.0 {
        return vec4<f32>(0.0);
    }
    let night = 1.0 - clamp(max(light.r, max(light.g, light.b)), 0.0, 1.0);
    let glow = night * lies * lies;
    let colour = mix(SMOKE * light, EMBER, glow * 0.6);
    return vec4<f32>(colour, 0.5 * thick);
}
