// What is drawn under the open sky wetted and snowed on (`soak.rs`): the
// deferred picture read, and written again with its colours darkened, its
// surfaces filmed with water, puddles standing in its hollows and snow on its
// tops, before any light is worked out on it.

import bevy_render::view::View;
import bevy_render::utils::{octahedral_encode, octahedral_decode};
import bevy_pbr::deferred::types as packed;
import package::rentearth::weathering::pools::{pooled, rimmed, seamed, noise, hash};

@group(0) @binding(0) var drawn: texture_2d<u32>;
@group(0) @binding(1) var depth: texture_depth_2d;
@group(0) @binding(2) var<uniform> view: View;
// As `falling.wesl` has it.
@group(0) @binding(3) var<storage, read> falling: array<vec4<f32>, 14>;
@group(0) @binding(4) var<storage, read> cover: array<vec4<f32>, 8192>;

// Metres a side of the near grid's spots and the far one's (`cover.rs`), and
// where the far one's heights start.
const CELL: f32 = 0.5;
const FAR: f32 = 4.0;
const FAR_AT: u32 = 16384u;
const HALF: f32 = 64.0;
const UNLIT: u32 = 1u;
const SNOW: vec3<f32> = vec3(0.86, 0.89, 0.93);

fn height(base: u32, cell: vec2<f32>) -> f32 {
    let wrapped = vec2<i32>(cell) & vec2(127, 127);
    let n = base + u32(wrapped.y * 128 + wrapped.x);
    return cover[n / 4u][n % 4u];
}

// Of the grid at `base` of `side` metre spots about `middle`: how open to the
// sky `p` is, how near what is over it lies to it, and how far the grid is to
// be taken at its word there.
fn grid(base: u32, side: f32, middle: vec2<f32>, p: vec3<f32>) -> vec3<f32> {
    let at = p.xz / side - 0.5;
    let cell = floor(at);
    let off = abs(cell + 1.0 - middle);
    let within = 1.0 - smoothstep(HALF - 8.0, HALF - 2.0, max(off.x, off.y));
    if within <= 0.0 {
        return vec3(1.0, 1.0, 0.0);
    }
    let h = vec4(
        height(base, cell),
        height(base, cell + vec2(1.0, 0.0)),
        height(base, cell + vec2(0.0, 1.0)),
        height(base, cell + vec2(1.0, 1.0)),
    );
    // Spots not looked at yet hold far-off heights; the other grid answers.
    if any(abs(h) > vec4(9.0e4)) {
        return vec3(1.0, 1.0, 0.0);
    }
    let f = at - cell;
    let share = vec4((1.0 - f.x) * (1.0 - f.y), f.x * (1.0 - f.y), (1.0 - f.x) * f.y, f.x * f.y);
    let over = dot(share, 1.0 - smoothstep(vec4(0.25), vec4(0.55), h - p.y));
    let lies = dot(share, 1.0 - smoothstep(vec4(0.2), vec4(0.45), p.y - h));
    return vec3(smoothstep(0.2, 0.8, over), lies, within);
}

// How open to the sky `p` is, and how near what is looked up over it lies to
// it, one lying on it: by the near grid, and past it or before it has looked
// by the far one, so a spot is roofed the same however far off it is seen.
fn open(p: vec3<f32>) -> vec2<f32> {
    let far = grid(FAR_AT, FAR, floor(falling[11].xz / FAR), p);
    let near = grid(0u, CELL, falling[9].xy, p);
    return mix(mix(vec2(1.0), far.xy, far.z), near.xy, near.z);
}

// How the rings drops leave tilt the water at `p`.
fn rings(p: vec2<f32>, t: f32, hard: f32) -> vec2<f32> {
    var tilt = vec2(0.0);
    for (var n = 0; n < 3; n++) {
        let side = 0.22 + 0.13 * f32(n);
        let q = p / side + f32(n) * 7.31;
        let cell = floor(q);
        let by = hash(cell + f32(n) * 31.0);
        let turn = t * (0.9 + 0.5 * by.x) + by.y * 13.0;
        let where_ = hash(cell * 1.7 + floor(turn) * 3.1);
        if where_.x * where_.y > hard {
            continue;
        }
        let off = fract(q) - (0.3 + 0.4 * where_);
        let d = length(off);
        let age = fract(turn);
        let wave = sin(clamp((d - age * 0.42) * 46.0, -3.1416, 3.1416));
        tilt += off / max(d, 1e-3) * wave * (1.0 - age) * (1.0 - smoothstep(0.2, 0.34, d));
    }
    return tilt;
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let pixel = vec2<i32>(position.xy);
    var g = textureLoad(drawn, pixel, 0);
    let z = textureLoad(depth, pixel, 0);
    let flags = packed::unpack_flags(g.a);
    if z <= 0.0 || (flags & UNLIT) != 0u {
        return g;
    }
    let uv = (position.xy - view.viewport.xy) / view.viewport.zw;
    let clip = view.world_from_clip * vec4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, z, 1.0);
    let p = clip.xyz / clip.w;
    let eye = falling[11].xyz;
    let night = falling[11].w;
    let dist = distance(p, eye);
    // The sea's bed is wet already, and nothing falls in a cabin.
    if dist < falling[0].w || (falling[10].z > 0.5 && p.y < falling[10].w + 0.05) {
        return g;
    }
    var n = octahedral_decode(packed::unpack_24bit_normal(g.a));
    let face = n;
    // A wall is wet by the sky before it, not over it.
    let out = open(p + vec3(n.x, 0.0, n.z) * 0.7);
    if out.x <= 0.001 {
        return g;
    }
    let base = packed::unpack_unorm4x8_(g.r);
    let props = packed::unpack_unorm4x8_(g.b);
    var colour = pow(base.rgb, vec3(2.2));
    var rough = base.a;
    var reflects = props.x;
    var metal = props.y;
    let coat = u32(round(props.a * 255.0));
    var film = f32(coat & 15u) / 15.0;
    var film_rough = f32(coat >> 4u) / 30.0;

    let on = p.xz + falling[10].xy;
    let up = saturate(face.y);
    let t = falling[1].w;
    let wet = falling[2].w * out.x;
    if wet > 0.001 {
        // Water fills what is porous and darkens it; it films over the rest.
        let porous = saturate((rough - 0.25) / 0.45) * (1.0 - metal);
        let soaked = wet * (0.55 + 0.45 * up);
        let patchy = 0.75 + 0.25 * noise(on + p.y * 0.7, 2.0);
        colour *= mix(vec3(1.0), pow(colour, vec3(0.25)) * 0.72, soaked * porous * patchy);
        rough = mix(rough, min(rough, 0.16 + 0.3 * rough), soaked * patchy);
        film = max(film, soaked * (0.2 + 0.3 * up) * patchy);
        film_rough = mix(film_rough, 0.22, soaked);
    }

    // It stands in the seams and hollows of what lies flat, the more the
    // longer it has rained, dark and still but for the drops' rings.
    let pools = falling[5].w * out.x;
    // Only on what is level: a ramp sheds it.
    let flat_ = smoothstep(0.985, 0.997, face.y) * out.y;
    if pools > 0.001 && flat_ > 0.0 {
        // Soaked dark about each puddle, so its edge shows wherever the
        // water's own face matches the sky.
        let rim = rimmed(on, pools) * flat_;
        let deep = pooled(on, pools) * flat_;
        let sheen = seamed(on, pools) * flat_ * (1.0 - rim);
        rough = mix(rough, 0.08, sheen);
        film = mix(film, 0.6, sheen);
        film_rough = mix(film_rough, 0.05, sheen);
        let shore = rim * (1.0 - deep);
        colour *= 1.0 - 0.5 * rim;
        reflects = mix(reflects, 0.1, shore);
        if deep > 0.0 {
            let close = 1.0 - smoothstep(10.0, 30.0, dist);
            var tilt = vec2(0.0);
            if close > 0.0 && falling[0].x > 0.01 {
                tilt = rings(on, t, falling[0].x) * close * 0.09;
            }
            n = normalize(mix(n, normalize(vec3(tilt.x, 1.0, tilt.y)), deep));
            colour *= 1.0 - mix(0.6, 0.8, night) * deep;
            // Far off by day it is a dull gleam rather than a sheet of the sky's
            // map; by night it stays smooth enough to hold the lamps.
            let calm = mix(0.02, mix(0.35, 0.08, night), smoothstep(15.0, 50.0, dist));
            // Smooth before it mirrors, or its edge catches the sun broad.
            rough = mix(rough, calm, sqrt(deep));
            // The night sky's map is as bright as the lit deck, so by night
            // water keeps little of it and mirrors what the screen shows lit.
            reflects = mix(reflects, mix(0.35, 0.12, night), deep * deep);
            film = mix(film, 0.0, deep);
        }
    }

    // Snow on all that is near the eye's height, where it is as cold.
    let lying = falling[3].w * out.x * out.y * (1.0 - smoothstep(60.0, 220.0, eye.y - p.y));
    if lying > 0.001 {
        let drift = noise(on, 2.0) * 0.5 + noise(on + p.y, 0.5) * 0.35 + noise(on, 0.125) * 0.15;
        let holds = smoothstep(0.3, 0.75, face.y);
        let deep = smoothstep(0.0, 0.25, lying * holds * 1.25 - drift * (1.0 - 0.75 * lying) - 0.04);
        colour = mix(colour, SNOW * (0.92 + 0.08 * drift), deep);
        rough = mix(rough, 0.78, deep);
        metal = mix(metal, 0.0, deep);
        reflects = mix(reflects, 0.4, deep);
        film = mix(film, 0.0, deep);
        n = normalize(mix(n, vec3(0.0, 1.0, 0.0), deep * 0.5));
    }

    g.r = packed::pack_unorm4x8_(vec4(pow(colour, vec3(1.0 / 2.2)), rough));
    let coated = u32(round(saturate(film) * 15.0)) | (u32(round(clamp(film_rough, 0.0, 0.5) * 30.0)) << 4u);
    g.b = packed::pack_unorm4x8_(vec4(reflects, metal, props.z, f32(coated) / 255.0));
    g.a = packed::pack_24bit_normal_and_flags(octahedral_encode(n), flags);
    return g;
}
