// An energy shield (`shield::Shield`): a shell of light added over the scene,
// all but clear at its middle and showing its rim and cells where the eye
// meets it at a slant. Struck, it ripples out from there and the cells flare;
// spent, it breaks up cell by cell.

import bevy_pbr::{
    render::forward_io::VertexOutput,
    render::mesh_view_bindings::{view, globals},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> tint: vec4<f32>; // w when it last gave out
// Where each of its last blows struck, from its middle, in the world's frame;
// w when, by the globals' time.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> hits: array<vec4<f32>, 4>;
// How much of it is left (nought to one), its radius, cells round it by the
// dozen, and how bright it is.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> state: vec4<f32>;

const TAU: f32 = 6.2831853;

fn hash(c: vec2<f32>) -> f32 {
    return fract(sin(dot(c, vec2(127.1, 311.7))) * 43758.5453);
}

// A cell of the lattice: nought at its middle to one on its edge, and which
// cell it is.
fn cell(p: vec2<f32>) -> vec3<f32> {
    let r = vec2(1.0, 1.7320508);
    let h = r * 0.5;
    let ia = floor(p / r);
    let a = p - r * ia - h;
    let q = p - h;
    let ib = floor(q / r);
    let b = q - r * ib - h;
    let nearer = dot(a, a) < dot(b, b);
    let g = abs(select(b, a, nearer));
    let id = select(ib + vec2(0.5), ia, nearer);
    return vec3(max(dot(g, h), g.x) * 2.0, id);
}

// A line where `x` crosses a whole number, a pixel or so wide whatever the
// distance.
fn ruled(x: f32) -> f32 {
    let off = abs(fract(x + 0.5) - 0.5);
    return 1.0 - smoothstep(0.0, fwidth(x) * 1.5 + 1e-4, off);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) near: bool) -> @location(0) vec4<f32> {
    let out = normalize(in.world_normal);
    let eye = normalize(view.world_position - in.world_position.xyz);
    let time = globals.time;
    // Each blow's ripple: rings running out over it, which tip its face.
    var tip = vec3(0.0);
    var ring = 0.0;
    var flare = 0.0;
    var jolt = 0.0;
    for (var i = 0; i < 4; i++) {
        let age = time - hits[i].w;
        if age < 0.0 || age >= 2.5 {
            continue;
        }
        let way = hits[i].xyz;
        let c = clamp(dot(out, way), -1.0, 1.0);
        let off = acos(c);
        let front = age * 3.4;
        let trail = exp(-pow(max(off - front, 0.0) * 9.0, 2.0)) * exp(-max(front - off, 0.0) * 2.6);
        let dies = exp(-age * 1.7) / (1.0 + off * 0.8);
        let wave = cos((off - front) * 22.0);
        tip += (way - out * c) * wave * trail * dies * 0.45;
        ring += pow(wave * 0.5 + 0.5, 3.0) * trail * dies;
        flare += exp(-off * off * 6.0) * exp(-age * 4.5);
        jolt += exp(-age * 7.0);
    }
    ring = min(ring, 1.6);
    flare = min(flare, 2.0);
    jolt = min(jolt, 1.2);
    let slant = 1.0 - abs(dot(normalize(out + tip), eye));
    let share = saturate(state.x);

    // The globe turns slowly under the eye.
    let turn = time * 0.12;
    let n = vec3(
        out.x * cos(turn) - out.z * sin(turn),
        out.y,
        out.x * sin(turn) + out.z * cos(turn),
    );
    let lon = atan2(n.z, n.x);
    let lat = asin(clamp(n.y, -1.0, 1.0));
    // Toward a pole the cells are squeezed: they give way to the globe's lines.
    let crown = smoothstep(0.72, 0.96, abs(n.y));

    let round = floor(state.z * 12.0);
    let hex = cell(vec2(lon / TAU * round, lat / TAU * round));
    let seed = hash(hex.yz);
    let line = smoothstep(0.86, 0.97, hex.x) * (1.0 - crown);
    // One cell in four glints, now and then.
    let glint = pow(0.5 + 0.5 * sin(time * (0.8 + seed * 2.4) + seed * 40.0), 40.0)
        * step(0.75, seed) * (1.0 - smoothstep(0.4, 0.9, hex.x)) * (1.0 - crown);

    let globe = max(ruled(lon / TAU * 12.0) * (1.0 - smoothstep(0.985, 1.0, abs(n.y))), ruled(lat / TAU * 16.0));

    // A band of light climbing it, every few seconds.
    let climb = fract(time * 0.22) * 2.6 - 1.3;
    let band = exp(-pow((out.y - climb) * 8.0, 2.0));

    let rim = pow(slant, 2.5);
    let brink = smoothstep(0.8, 0.97, slant);
    let graze = pow(smoothstep(0.35, 0.95, slant), 2.0);

    // Nearly spent, it stutters.
    let stutter = mix(
        0.35 + 0.65 * step(0.45, hash(vec2(floor(time * 22.0), 3.0))),
        1.0,
        smoothstep(0.12, 0.4, share),
    );

    let deep = tint.rgb * vec3(0.45, 0.6, 1.25);
    let pale = mix(tint.rgb, vec3(1.0), 0.65);
    let held = deep * rim * 0.45
        + tint.rgb * (brink * 0.8 + globe * graze * 0.25 + band * (0.02 + 0.3 * graze))
        + pale * (line * (0.015 + 0.5 * graze + 0.45 * band) + glint * 0.12);
    var hit = pale * (ring * (0.22 + 2.6 * line + 1.6 * rim)
        + flare * (0.35 + 3.0 * line + 0.9 * seed * (1.0 - hex.x))
        + jolt * (0.5 * brink + 0.08 * line));
    // Spent: every cell flares, and goes out in its own time.
    let broke = time - tint.w;
    if broke >= 0.0 && broke < 1.2 {
        let goes = 0.15 + 0.75 * seed + 0.2 * (1.0 - abs(out.y));
        let edge = exp(-pow((broke - goes) * 9.0, 2.0));
        let stood = 1.0 - smoothstep(goes - 0.02, goes + 0.04, broke);
        hit += pale * (exp(-broke * 9.0) * (0.35 + rim) + stood * line * 1.3 * exp(-broke * 1.5)
            + edge * (0.5 + 1.5 * line) * (1.0 - crown) * 0.8);
    }
    // Its far side, seen through the near: dimmer, and no rim of its own.
    let side = select(0.15, 1.0, near);
    // An eye within it, as behind a ship its drones fly by, would see it
    // from inside across the whole view: it is let go as the eye comes in.
    let middle = in.world_position.xyz - out * state.y;
    let away = distance(view.world_position, middle) / max(state.y, 1e-3);
    let outside = smoothstep(1.05, 1.8, away);
    let color = (held * share * stutter + hit) * side * outside;
    // Bevy adds under the premultiplied blend: light with no cover, so alpha
    // nought.
    return vec4(max(color * state.w, vec3(0.0)), 0.0);
}
