// The deck's baked light (`baked.rs`): an ambient-cube volume, read at each
// lit pixel by its place and facing, and thrown back by its colour.

import bevy_render::{
    view::View,
    utils::octahedral_decode,
};

struct Baked {
    from_world: mat4x4<f32>,
    share: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var gbuffer: texture_2d<u32>;
@group(0) @binding(2) var depths: texture_depth_2d;
@group(0) @binding(3) var<uniform> baked: Baked;
@group(0) @binding(4) var volume: texture_3d<f32>;
@group(0) @binding(5) var volume_sampler: sampler;

// Bevy's flag for an unlit surface (`bevy_pbr::deferred::types`).
const UNLIT: u32 = 1u;

@fragment
fn fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(at.xy);
    let depth = textureLoad(depths, px, 0);
    let g = textureLoad(gbuffer, px, 0);
    if depth <= 0.0 || ((g.a >> 24u) & UNLIT) != 0u {
        discard;
    }
    let uv = (at.xy - view.viewport.xy) / view.viewport.zw;
    let place = view.world_from_clip * vec4(uv * vec2(2.0, -2.0) + vec2(-1.0, 1.0), depth, 1.0);
    let unit = (baked.from_world * vec4(place.xyz / place.w, 1.0)).xyz;
    if any(unit < vec3(0.0)) || any(unit > vec3(1.0)) {
        discard;
    }
    let n = octahedral_decode(vec2(f32(g.a & 0xFFFu), f32((g.a >> 12u) & 0xFFFu)) / 4095.0);
    let base = pow(vec3(f32(g.r & 0xFFu), f32((g.r >> 8u) & 0xFFu), f32((g.r >> 16u) & 0xFFu)) / 255.0, vec3(2.2));

    let atlas = vec3<f32>(textureDimensions(volume));
    let cells = atlas / vec3(1.0, 2.0, 3.0);
    let stp = clamp(unit * cells, vec3(0.5), cells - vec3(0.5));
    let uvw = stp / atlas;
    let below = select(vec3(0.0), vec3(0.5), n < vec3(0.0));
    let x = textureSampleLevel(volume, volume_sampler, uvw + vec3(0.0, below.x, 0.0), 0.0).rgb;
    let y = textureSampleLevel(volume, volume_sampler, uvw + vec3(0.0, below.y, 1.0 / 3.0), 0.0).rgb;
    let z = textureSampleLevel(volume, volume_sampler, uvw + vec3(0.0, below.z, 2.0 / 3.0), 0.0).rgb;
    let nn = n * n;
    let light = x * nn.x + y * nn.y + z * nn.z;
    return vec4(base * light * baked.share.x, 0.0);
}
