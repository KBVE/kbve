// A root's baked light by circuit (`circuit_light.rs`): each volume read at a
// lit pixel by its place and facing, scaled by its circuit, and thrown back
// by the pixel's colour.

import bevy_render::{
    view::View,
    utils::octahedral_decode,
};

struct Housing {
    from_world: array<mat4x4<f32>, 8>,
    // Its cells across, and the slice its block starts at.
    block: array<vec4<f32>, 8>,
    // How bright it is now over pi, and its cell's size.
    share: array<vec4<f32>, 8>,
    count: vec4<u32>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var gbuffer: texture_2d<u32>;
@group(0) @binding(2) var depths: texture_depth_2d;
@group(0) @binding(3) var<uniform> housing: Housing;
@group(0) @binding(4) var atlas: texture_3d<f32>;
@group(0) @binding(5) var atlas_sampler: sampler;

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
    let world = place.xyz / place.w;
    let n = octahedral_decode(vec2(f32(g.a & 0xFFFu), f32((g.a >> 12u) & 0xFFFu)) / 4095.0);
    let base = pow(vec3(f32(g.r & 0xFFu), f32((g.r >> 8u) & 0xFFu), f32((g.r >> 16u) & 0xFFu)) / 255.0, vec3(2.2));

    let size = vec3<f32>(textureDimensions(atlas));
    let high = size.y * 0.5;
    // A side facing up the axis is kept in the upper half of its rows.
    let facing = select(vec3(0.0), vec3(high), n > vec3(0.0));
    let nn = n * n;
    var light = vec3(0.0);
    for (var i = 0u; i < housing.count.x; i++) {
        let cells = housing.block[i].xyz;
        let first = housing.block[i].w;
        let share = housing.share[i];
        if share.x <= 0.0 {
            continue;
        }
        // Half a cell off the surface, so a wall's far side is not read.
        let p = (housing.from_world[i] * vec4(world + n * share.y * 0.5, 1.0)).xyz;
        if any(p < vec3(0.0)) || any(p > cells) {
            continue;
        }
        let stp = clamp(p, vec3(0.5), cells - vec3(0.5));
        let x = textureSampleLevel(atlas, atlas_sampler, vec3(stp.x, stp.y + facing.x, first + stp.z) / size, 0.0).rgb;
        let y = textureSampleLevel(atlas, atlas_sampler, vec3(stp.x, stp.y + facing.y, first + stp.z + cells.z) / size, 0.0).rgb;
        let z = textureSampleLevel(atlas, atlas_sampler, vec3(stp.x, stp.y + facing.z, first + stp.z + 2.0 * cells.z) / size, 0.0).rgb;
        light += (x * nn.x + y * nn.y + z * nn.z) * share.x;
    }
    return vec4(base * light * view.exposure, 0.0);
}
