// A holographic sign, or the globe of light (`signs.rs`). Light with no
// cover, so its alpha is nought.

import bevy_pbr::{
    render::forward_io::VertexOutput,
    render::mesh_view_bindings::{view, globals},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> night: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var faces: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var faces_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> what: vec4<f32>;

// Of a sign's brightness, what is seen by day.
const BY_DAY: f32 = 0.34;
const TEXEL: f32 = 1.0 / 1024.0;

fn hash(n: f32) -> f32 {
    return fract(sin(n * 12.9898) * 43758.547);
}

fn face(uv: vec2<f32>) -> f32 {
    return textureSampleLevel(faces, faces_sampler, uv, 0.0).r;
}

fn hologram(in: VertexOutput) -> vec3<f32> {
    let t = globals.time;
    let seed = in.color.a;
    let across = in.uv_b;
    // Four to one, standing in the picture's top half, lying in its other.
    let shape = select(vec2(4.0, 1.0), vec2(1.0, 4.0), in.uv.y < 0.5);

    // Now and then a tear runs through it.
    let beat = floor(t * 9.0);
    let torn = step(0.985, hash(beat * 0.37 + seed * 91.0));
    let line = step(0.6, hash(floor(across.y * shape.y * 9.0) + beat));
    var uv = in.uv;
    uv.x += torn * line * (hash(beat + 3.0) - 0.5) * 0.012;

    let ink = face(uv);
    var soft = 0.0;
    for (var i = 0; i < 8; i++) {
        let turn = f32(i) * 0.7854;
        soft += face(uv + vec2(cos(turn), sin(turn)) * TEXEL * (3.0 + 4.0 * f32(i & 1)));
    }
    soft /= 8.0;

    let edge = min(across, 1.0 - across) * shape;
    let rim = min(edge.x, edge.y);
    let wide = max(fwidth(rim), 1e-4);
    let border = 1.0 - smoothstep(0.018, 0.018 + wide * 1.5, abs(rim - 0.05));
    let inside = smoothstep(0.03, 0.06, rim);

    let lines = across.y * shape.y * 34.0;
    let fine = 1.0 - smoothstep(0.25, 0.8, fwidth(lines));
    let scan = mix(1.0, 0.72 + 0.28 * sin((lines - t * 2.0) * 6.2832), fine);
    let sweep = exp(-pow((fract(across.y - t * 0.11 + seed) - 0.5) * 9.0, 2.0));

    let steady = 0.93 + 0.07 * sin(t * 31.0 + seed * 60.0);
    let drop = 1.0 - 0.75 * step(0.992, hash(floor(t * 17.0) + seed * 37.0));
    let panel = inside * (0.05 + 0.07 * sweep);
    let light = in.color.rgb * (soft * 0.75 + border * 0.7 + panel)
        + mix(in.color.rgb, vec3(1.0), 0.35) * ink * (1.0 + 0.5 * sweep);
    return light * scan * steady * drop * max(border, inside);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let at = i.x + i.y * 57.0;
    return mix(mix(hash(at), hash(at + 1.0), u.x), mix(hash(at + 57.0), hash(at + 58.0), u.x), u.y);
}

fn stripe(x: f32, thick: f32) -> f32 {
    let wide = max(fwidth(x), 1e-4);
    let d = abs(fract(x - 0.5) - 0.5);
    let full = 1.0 - smoothstep(thick, thick + wide * 1.4, d);
    return mix(full, thick * 2.0, saturate(wide * 2.0 - 0.4));
}

// A world, ruled off and turning: lands of light on it, a rim, and a marker
// going round.
fn globe(in: VertexOutput) -> vec3<f32> {
    let t = globals.time;
    let n = normalize(in.world_normal);
    let toward = normalize(view.world_position - in.world_position.xyz);
    let look = abs(dot(n, toward));
    let round = atan2(n.z, n.x) / 6.2831853 + t * 0.012;
    let up = asin(clamp(n.y, -1.0, 1.0)) / 3.1415927 + 0.5;
    let grid = max(stripe(round * 24.0, 0.02), stripe(up * 12.0, 0.02));
    let land = noise(vec2(fract(round) * 14.0, up * 9.0)) * 0.65
        + noise(vec2(fract(round) * 37.0, up * 23.0)) * 0.35;
    let lands = smoothstep(0.5, 0.56, land) * stripe(up * 90.0, 0.22);
    let rim = pow(1.0 - look, 3.0);
    let front = select(0.35, 1.0, dot(n, toward) > 0.0);
    let band = exp(-pow((up - fract(t * 0.07)) * 26.0, 2.0));
    let blue = vec3(0.08, 0.6, 1.5);
    let amber = vec3(1.5, 0.5, 0.1);
    return front * (blue * (grid * 0.5 + rim * 0.8 + band * 0.25 + 0.03) + amber * lands * 0.75);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    var light: vec3<f32>;
    if what.x > 0.5 {
        light = globe(in);
    } else {
        light = hologram(in);
    }
    return vec4(light * mix(BY_DAY, 1.5, night.x), 0.0);
}
