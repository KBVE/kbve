// The sky closed over while it rains, gathering from patches into one lid,
// and the far view lost in it (`overcast.rs`).

import bevy_pbr::{
    render::mesh_view_bindings::view,
    prepass::utils::prepass_depth,
};

// As `falling.wesl` has it.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> falling: array<vec4<f32>, 14>;

// Metres off at which the rain hides two thirds, and nearer than which none.
const REACH: f32 = 3000.0;
const NEAR: f32 = 15.0;

@vertex
fn vertex(@location(0) at: vec3<f32>) -> @builtin(position) vec4<f32> {
    return vec4(at, 1.0);
}

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn value(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let low = mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x);
    let high = mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x);
    return mix(low, high, u.y);
}

fn billows(p: vec2<f32>) -> f32 {
    return value(p) * 0.55 + value(p * 2.3 + 17.0) * 0.29 + value(p * 5.1 + 5.0) * 0.16;
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let murk = falling[8].w;
    let eye = view.world_position;
    let uv = (position.xy - view.viewport.xy) / view.viewport.zw;
    let ndc = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let ahead = view.world_from_clip * vec4(ndc, 0.5, 1.0);
    let dir = normalize(ahead.xyz / ahead.w - eye);

    var off = 1.0e9;
    let drawn = prepass_depth(position, 0u);
    if drawn > 0.0 {
        let at = view.world_from_clip * vec4(ndc, drawn, 1.0);
        off = distance(at.xyz / at.w, eye);
    }
    // The sea leaves no depth.
    if falling[10].z > 0.5 && dir.y < 0.0 && eye.y > falling[10].w {
        off = min(off, (falling[10].w - eye.y) / dir.y);
    }

    // Toward the horizon the lid is seen through all the rain before it.
    let low = exp(-abs(dir.y) * 7.0);
    var mottle = 0.5;
    var kept = murk;
    if off > 1.0e8 && dir.y > 0.0 {
        let on = dir.xz / (dir.y + 0.16) * 1.5 - falling[9].zw;
        mottle = mix(billows(on), 0.5, low);
        kept = max(smoothstep(mottle - 0.22, mottle + 0.22, murk * 1.5 - 0.23), murk * low);
    } else {
        let past = max(off - NEAR, 0.0) / REACH;
        kept = max(smoothstep(0.28, 0.72, murk * 1.5 - 0.23), murk) * (1.0 - exp(-past - past * past * 0.5));
    }
    let bolt = falling[13].w * (0.4 + 1.6 * pow(saturate(dot(dir, falling[13].xyz)), 6.0));
    let lit = falling[12].rgb * mix(0.6 + 0.7 * smoothstep(0.2, 0.8, mottle), 0.95, low) + vec3(0.82, 0.88, 1.0) * bolt;
    return vec4(lit * view.exposure * kept, kept);
}
