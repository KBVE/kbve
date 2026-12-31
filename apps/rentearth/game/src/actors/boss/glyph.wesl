// Light made of scrolling letters and numbers (`boss::fx::GlyphMaterial`):
// the datamind matrix's faces, a boss's firewall, his beacon and his shards.

import bevy_pbr::{
    render::forward_io::VertexOutput,
    render::mesh_view_bindings::{view, globals},
};

// Its colour, and how bright.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> tint: vec4<f32>;
// Columns, rows, rows a second scrolled, and nought for a face or one for a
// wall, which thins upward and near the eye.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> grid: vec4<f32>;
// When it came up and when it goes (the globals' time), and seconds each
// takes.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> life: vec4<f32>;

// Five by five, the first row's left the lowest bit.
var<private> GLYPHS: array<u32, 32> = array<u32, 32>(
    0xe9d72eu, 0xe210c4u, 0x1f0ba0fu, 0xf83a0fu, 0x847d29u, 0xf83c3fu, 0xe8bc2eu, 0x42221fu,
    0xe8ba2eu, 0xe87a2eu, 0x118fe2eu, 0xf8be2fu, 0x1e0843eu, 0xf8c62fu, 0x1f0bc3fu, 0x10bc3fu,
    0x1e8e43eu, 0x118fe31u, 0x1149d31u, 0x1f08421u, 0x118d771u, 0x11cd671u, 0x10be2fu, 0x114be2fu,
    0xf8383eu, 0x42109fu, 0xe8c631u, 0x454631u, 0x1151151u, 0x421151u, 0x1f1111fu, 0xafabeau,
);
// Of a cell, what a glyph lights on average: what one too small to read is.
const INKED: f32 = 0.34;

fn hash(c: vec2<f32>) -> f32 {
    let p = fract(c * vec2(0.1031, 0.11369) + 0.137);
    let q = p + dot(p, p.yx + 19.19);
    return fract((q.x + q.y) * q.x * 7.31);
}

fn inked(which: u32, at: vec2<f32>) -> f32 {
    let dot = floor(at);
    if any(dot < vec2(0.0)) || any(dot > vec2(4.0)) {
        return 0.0;
    }
    let bit = u32(dot.y) * 5u + u32(dot.x);
    let lit = f32((GLYPHS[which] >> bit) & 1u);
    let off = abs(fract(at) - 0.5);
    return lit * (1.0 - smoothstep(0.38, 0.56, max(off.x, off.y)));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) near: bool) -> @location(0) vec4<f32> {
    let time = globals.time;
    let wall = grid.w > 0.5;
    // Each face of a cube its own columns.
    let n = normalize(in.world_normal);
    let face = select(dot(round(n * 2.0), vec3(3.0, 7.0, 13.0)), 0.0, wall);

    var at = in.uv * grid.xy;
    let column = floor(at.x);
    let pace = hash(vec2(column, face + 5.0));
    let fine = fwidth(at);
    at.y -= time * grid.z * (0.45 + pace);
    let row = floor(at.y);
    // A letter changes now and then, each at its own moment.
    let own = hash(vec2(column + face, row));
    let turn = floor(time * (0.7 + 2.5 * own) + own * 9.0);
    let which = u32(hash(vec2(column * 1.7 + turn, row + face)) * 31.99);

    let within = (fract(at) * vec2(6.2, 6.8) - vec2(0.6, 0.9));
    let small = smoothstep(0.08, 0.28, max(fine.x, fine.y));
    let letter = mix(inked(which, within), INKED, small);

    // Each column rains: a bright head, and a tail dimming behind it.
    let rain = fract(hash(vec2(column, face + 2.0)) * 11.0 - row / max(grid.y, 1.0) * 0.9 + time * (0.16 + 0.3 * pace));
    let tail = pow(rain, 2.2);
    let head = smoothstep(0.93, 0.99, rain);

    let came = saturate((time - life.x) / max(life.z, 1e-3));
    let gone = saturate((time - life.y) / max(life.w, 1e-3));
    var strength = came * (1.0 - gone);

    var light = tint.rgb * letter * (0.16 + 1.5 * tail) + mix(tint.rgb, vec3(1.0), 0.6) * letter * head * 1.6;
    if wall {
        // Its foot is the far end of v.
        let up = 1.0 - in.uv.y;
        let risen = smoothstep(up - 0.08, up + 0.02, came * 1.1) * (1.0 - smoothstep(1.0 - up - 0.1, 1.02 - up, gone * 1.1));
        strength = risen;
        let thin = pow(1.0 - up, 1.4);
        let edge = exp(-up * grid.y * 2.2);
        let away = distance(view.world_position, in.world_position.xyz);
        light = light * thin + tint.rgb * (edge * 0.9 + 0.03 * thin);
        light *= smoothstep(0.6, 5.0, away) * select(0.75, 1.0, near);
    } else {
        // A cube's edges are lit, and its faces barely.
        let rim = max(abs(in.uv.x - 0.5), abs(in.uv.y - 0.5)) * 2.0;
        light += tint.rgb * (smoothstep(0.9, 0.99, rim) * 1.3 + 0.05);
    }
    return vec4(max(light * strength * tint.w, vec3(0.0)), 0.0);
}
