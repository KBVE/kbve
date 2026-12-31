// Ambient occlusion after N8AO (`occlusion.rs`): `occlude` at half size,
// `apply` blurring it back up by depth and facing into a factor the picture
// is multiplied by.

import bevy_render::{
    view::View,
    utils::octahedral_decode,
};

struct Occlusion {
    radius: f32,
    intensity: f32,
    fade_from: f32,
    fade_to: f32,
    frame: u32,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var gbuffer: texture_2d<u32>;
@group(0) @binding(2) var depths: texture_depth_2d;
@group(0) @binding(3) var<uniform> occlusion: Occlusion;
@group(0) @binding(4) var half: texture_2d<f32>;
@group(0) @binding(5) var half_sampler: sampler;

// Bevy's flag for an unlit surface (`bevy_pbr::deferred::types`).
const UNLIT: u32 = 1u;
const SAMPLES: u32 = 12u;
const GOLDEN: f32 = 2.39996323;

fn full_size() -> vec2<f32> {
    return vec2<f32>(textureDimensions(depths));
}

fn world_at(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let p = view.world_from_clip * vec4(uv * vec2(2.0, -2.0) + vec2(-1.0, 1.0), depth, 1.0);
    return p.xyz / p.w;
}

fn normal_at(px: vec2<i32>) -> vec3<f32> {
    let g = textureLoad(gbuffer, px, 0);
    return octahedral_decode(vec2(f32(g.a & 0xFFFu), f32((g.a >> 12u) & 0xFFFu)) / 4095.0);
}

fn unlit(px: vec2<i32>) -> bool {
    return ((textureLoad(gbuffer, px, 0).a >> 24u) & UNLIT) != 0u;
}

// Interleaved gradient noise, stepped on each frame.
fn noise(at: vec2<f32>) -> f32 {
    let step = f32(occlusion.frame % 64u) * 5.588238;
    return fract(52.9829189 * fract(dot(at + step, vec2(0.06711056, 0.00583715))));
}

@fragment
fn occlude(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let size = full_size();
    let px = min(vec2<i32>(at.xy * 2.0), vec2<i32>(size) - 1);
    let depth = textureLoad(depths, px, 0);
    if depth <= 0.0 || unlit(px) {
        return vec4(1.0);
    }
    let uv = (vec2<f32>(px) + 0.5) / size;
    let pos = world_at(uv, depth);
    let eye = view.world_position;
    let far = distance(eye, pos);
    if far > occlusion.fade_to {
        return vec4(1.0);
    }
    let n = normal_at(px);
    let up = select(vec3(0.0, 1.0, 0.0), vec3(1.0, 0.0, 0.0), abs(n.y) > 0.9);
    let t = normalize(cross(up, n));
    let b = cross(n, t);
    let spin = noise(at.xy) * 6.2831853;
    let reach = occlusion.radius;
    let start = pos + n * reach * 0.05;

    var shut = 0.0;
    for (var k = 0u; k < SAMPLES; k++) {
        // Cosine-weighted on the hemisphere, spun by the noise, and nearer
        // the middle the further down the list.
        let f = (f32(k) + 0.5) / f32(SAMPLES);
        let r = sqrt(f);
        let angle = f32(k) * GOLDEN + spin;
        let dir = t * (r * cos(angle)) + b * (r * sin(angle)) + n * sqrt(max(1.0 - f, 0.0));
        let scale = mix(0.15, 1.0, fract(f + noise(at.xy + 17.0)) * fract(f + noise(at.xy + 17.0)));
        let s = start + dir * reach * scale;

        let clip = view.clip_from_world * vec4(s, 1.0);
        if clip.w <= 0.0 {
            continue;
        }
        let suv = clip.xy / clip.w * vec2(0.5, -0.5) + 0.5;
        if any(suv < vec2(0.0)) || any(suv > vec2(1.0)) {
            continue;
        }
        let spx = min(vec2<i32>(suv * size), vec2<i32>(size) - 1);
        let sd = textureLoad(depths, spx, 0);
        if sd <= 0.0 {
            continue;
        }
        let hit = world_at(suv, sd);
        // In front of the sample, and near enough the point to shade it.
        if distance(eye, hit) < distance(eye, s) - reach * 0.02 {
            let near = clamp(reach / max(distance(pos, hit), 1e-3) - 0.5, 0.0, 1.0);
            shut += near;
        }
    }
    let open = 1.0 - shut / f32(SAMPLES);
    let faded = mix(open, 1.0, smoothstep(occlusion.fade_from, occlusion.fade_to, far));
    return vec4(faded, 0.0, 0.0, 1.0);
}

fn linear(px: vec2<i32>) -> f32 {
    let size = full_size();
    let d = textureLoad(depths, px, 0);
    if d <= 0.0 {
        return 1e9;
    }
    return distance(view.world_position, world_at((vec2<f32>(px) + 0.5) / size, d));
}

@fragment
fn apply(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let size = full_size();
    let px = vec2<i32>(at.xy);
    let depth = textureLoad(depths, px, 0);
    if depth <= 0.0 || unlit(px) {
        return vec4(1.0);
    }
    let here = linear(px);
    let n = normal_at(px);
    let halves = vec2<f32>(textureDimensions(half));
    let middle = (at.xy * 0.5) - 0.5;

    var sum = 0.0;
    var weight = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let hp = floor(middle) + vec2(f32(dx), f32(dy)) + 0.5;
            let tap = clamp(vec2<i32>(hp * 2.0), vec2(0), vec2<i32>(size) - 1);
            let there = linear(tap);
            let along = exp(-abs(there - here) / max(here * 0.03, 0.02));
            let facing = pow(max(dot(normal_at(tap), n), 0.0), 8.0);
            let w = along * facing + 1e-4;
            sum += textureSampleLevel(half, half_sampler, hp / halves, 0.0).r * w;
            weight += w;
        }
    }
    let open = clamp(sum / weight, 0.0, 1.0);
    let shade = pow(open, occlusion.intensity);
    return vec4(vec3(shade), 1.0);
}
