// Deep space round the eye (`backdrop.rs`): the Milky Way and the nebulae from
// a cube, faint stars, and the Sun; or the Sun's glare, over all that is drawn.
// None of it by the eye's exposure: it is given as the screen shows it.

import bevy_pbr::{
    render::forward_io::VertexOutput,
    render::mesh_view_bindings::{view, globals},
    prepass::utils::prepass_depth,
};

// Toward the sun and how lit it is; the stars' axis and how far round it they
// are; how much of this is seen, how much of the sun no planet hides, its
// disk's radius in radians, and the lux of its light; the planet the world is
// on, its middle and radius as drawn.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> told: array<vec4<f32>, 4>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sky: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var sky_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> over: vec4<f32>;

const BRIGHTEST: f32 = 0.2;
const TILT: mat3x3<f32> = mat3x3(0.36, 0.48, -0.8, -0.8, 0.6, 0.0, 0.48, 0.64, 0.6);

fn dice3(p: vec3<f32>) -> vec3<f32> {
    var q = fract(p * vec3(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.xxy + q.yxx) * q.zyx);
}

fn noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(mix(dice3(i).x, dice3(i + vec3(1.0, 0.0, 0.0)).x, u.x),
                mix(dice3(i + vec3(0.0, 1.0, 0.0)).x, dice3(i + vec3(1.0, 1.0, 0.0)).x, u.x), u.y);
    let b = mix(mix(dice3(i + vec3(0.0, 0.0, 1.0)).x, dice3(i + vec3(1.0, 0.0, 1.0)).x, u.x),
                mix(dice3(i + vec3(0.0, 1.0, 1.0)).x, dice3(i + vec3(1.0, 1.0, 1.0)).x, u.x), u.y);
    return mix(a, b, u.z);
}

// How much of what lies far off along `dir` the planet and its air let past:
// near, it leaves no depth where its ground is not yet in.
fn past_planet(dir: vec3<f32>) -> f32 {
    let radius = told[3].w;
    if radius <= 0.0 {
        return 1.0;
    }
    let to = told[3].xyz - view.world_position;
    let along = dot(to, dir);
    if along <= 0.0 {
        return 1.0;
    }
    let off = length(to - dir * along);
    return smoothstep(1.0005, 1.02, off / radius);
}

// One star to a cell of a lattice `fine` across the sky, at least a pixel
// wide, `foot` radians to a pixel.
fn stars(way: vec3<f32>, fine: f32, share: f32, foot: f32) -> vec3<f32> {
    let cells = way * fine;
    let cell = floor(cells);
    let roll = dice3(cell);
    if roll.x > share {
        return vec3(0.0);
    }
    let place = cell + 0.3 + 0.4 * dice3(cell + 31.0);
    let off = length(cells - place);
    let wide = max(0.09, foot * fine * 0.9);
    let tint = mix(vec3(0.7, 0.82, 1.0), vec3(1.0, 0.82, 0.62), roll.z);
    let shape = exp(-off * off / (wide * wide));
    return tint * shape * (0.25 + 0.75 * roll.y * roll.y) * smoothstep(0.5, 0.3, off);
}

// The Sun: its disk darker and redder to the rim, and the corona streaming
// off it.
fn sun(dir: vec3<f32>, foot: f32) -> vec3<f32> {
    let toward = told[0].xyz;
    let disk = told[2].z;
    let off = dir - toward;
    let angle = length(off);
    if angle > 0.6 {
        return vec3(0.0);
    }
    let r = angle / disk;
    let soft = max(foot / disk, 0.02);
    let face = 1.0 - smoothstep(1.0 - soft, 1.0 + soft, r);
    let mu = sqrt(max(1.0 - r * r, 0.0));
    let grain = 0.9 + 0.2 * noise(off / disk * 9.0 + globals.time * 0.15);
    let disk_light = mix(vec3(6.0, 2.6, 0.9), vec3(16.0, 13.5, 10.0), sqrt(mu)) * grain;
    let x = max(r - 1.0, 0.0);
    let round = off / max(angle, 1e-5);
    let t = globals.time * 0.02;
    let rays = noise(round * 4.0 + vec3(t, 0.0, -t) + x * 0.04)
        * noise(round * 11.0 + vec3(0.0, t * 1.7, t)) * 2.6;
    let corona = vec3(1.0, 0.72, 0.42) * exp(-x * 1.5) * 1.6
        + vec3(1.0, 0.84, 0.62) * exp(-x * 0.42) * (0.1 + 0.55 * rays)
        + vec3(0.9, 0.86, 0.82) * exp(-x * 0.13) * (0.006 + 0.03 * rays);
    return disk_light * face + corona * (1.0 - face);
}

// The Sun in the eye's own glass: a veil round it, a thin streak across and
// a few ghosts of it thrown through the middle of the picture.
fn glare(dir: vec3<f32>, at: vec2<f32>) -> vec3<f32> {
    let toward = told[0].xyz;
    let clip = view.clip_from_world * vec4(view.world_position + toward * 1000.0, 1.0);
    if clip.w <= 0.0 {
        return vec3(0.0);
    }
    let spot = clip.xy / clip.w;
    let edge = max(abs(spot.x), abs(spot.y));
    if edge > 1.4 {
        return vec3(0.0);
    }
    let size = view.viewport.zw;
    let pixel = view.viewport.xy + (spot * vec2(0.5, -0.5) + 0.5) * size;
    let reach = told[2].z * view.clip_from_view[1][1] * size.y * 0.5;
    var open = 0.0;
    for (var n = 0; n < 6; n++) {
        let turn = f32(n) * 2.399963;
        let r = sqrt((f32(n) + 0.5) / 6.0) * reach;
        let tap = pixel + vec2(cos(turn), sin(turn)) * r;
        open += select(0.0, 1.0 / 6.0, prepass_depth(vec4(tap, 0.0, 1.0), 0u) <= 0.0);
    }
    let strength = open * told[2].y;
    if strength <= 0.0 {
        return vec3(0.0);
    }
    let on_screen = 1.0 - smoothstep(0.85, 1.4, edge);
    let wide = vec2(size.x / size.y, 1.0);
    let here = ((at - view.viewport.xy) / size - 0.5) * vec2(2.0, -2.0);
    let p = (here - spot) * wide;
    let d = length(p);
    var light = vec3(1.0, 0.9, 0.76) * (0.2 * exp(-d * 11.0) + 0.03 * exp(-d * 2.6));
    light += vec3(0.5, 0.68, 1.0) * exp(-abs(p.y) * 170.0) * exp(-abs(p.x) * 2.6) * 0.1;
    let spokes = pow(abs(cos(atan2(p.y, p.x) * 3.0 + 0.5)), 48.0);
    light += vec3(1.0, 0.9, 0.78) * spokes * exp(-d * 9.0) * 0.12;
    let ghosts = array<vec4<f32>, 5>(
        vec4(-0.35, 0.05, 0.010, 0.2), vec4(-0.62, 0.11, 0.006, 0.6), vec4(0.45, 0.035, 0.012, 0.9),
        vec4(-1.15, 0.2, 0.005, 0.4), vec4(-0.88, 0.028, 0.014, 0.0),
    );
    let thrown = smoothstep(0.08, 0.5, length(spot));
    for (var n = 0; n < 5; n++) {
        let g = ghosts[n];
        let far = length((here - spot * g.x) * wide);
        let ring = (1.0 - smoothstep(g.y * 0.88, g.y, far)) * (0.35 + 0.65 * smoothstep(0.0, g.y, far));
        let tint = 0.6 + 0.4 * cos(6.283 * (g.w + vec3(0.0, 0.33, 0.67)));
        light += tint * ring * g.z * thrown * 0.6;
    }
    return light * strength * on_screen;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let dir = normalize(in.world_position.xyz - view.world_position);
    let lit = told[0].w * told[2].x;
    if over.x > 0.5 {
        return vec4(glare(dir, in.position.xy) * lit, 0.0);
    }
    if prepass_depth(in.position, 0u) > 0.0 {
        return vec4(0.0);
    }
    let foot = 2.0 / (view.clip_from_view[1][1] * view.viewport.w);
    let open = past_planet(dir);
    if open <= 0.0 {
        return vec4(0.0);
    }
    let axis = told[1].xyz;
    let c = cos(-told[1].w);
    let s = sin(-told[1].w);
    let fixed = dir * c + cross(axis, dir) * s + axis * dot(axis, dir) * (1.0 - c);
    let read = textureSampleLevel(sky, sky_sampler, fixed, 0.0);
    // The eye narrows toward the Sun, and what is faint beside it is lost.
    let dazzled = 1.0 - 0.75 * lit * told[2].y * exp(-length(dir - told[0].xyz) * 5.0);
    var light = read.rgb * read.rgb * BRIGHTEST * 1.4;
    // Turned from each other, so no lattice lies along another.
    let faint = read.a * read.a;
    light += stars(TILT * fixed, 250.0, faint * 0.2, foot) * 0.22;
    light += stars(transpose(TILT) * fixed, 310.0, faint * 0.2, foot) * 0.15;
    light += stars(fixed, 110.0, 0.006 + faint * 0.03, foot) * 0.8;
    return vec4((light * dazzled * told[2].x + sun(dir, foot) * lit) * open, 0.0);
}
