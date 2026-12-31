// What falls about the eye (`falling.rs`): a mesh of cards, each placed here
// in a box round the eye by where in it the card starts and how far the wind
// has carried it, so it stays in its place as the eye goes through.

import bevy_pbr::{
    render::mesh_view_bindings::view,
    render::view_transformations::{position_world_to_clip, depth_ndc_to_view_z},
};
@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils::prepass_depth;
import package::rentearth::weathering::pools::pooled;

// 0 how much rain, snow and dust falls, and metres about the eye none does
// 1, 2 how far the rain is carried, near and far, with the time and the wet
// 3, 4 and the snow, with the snow lying
// 5 and the dust, with how far puddles have spread
// 6, 7 the rain's way past the eye and the dust's
// 8 the light on it, and how closed over the sky is
// 9 the cell the eye is over, and how far the lid has gone
// 10 the world's origin on its patterns, whether there is a sea, its height
// 11 the eye, and how far on the night is
// 12 the light of the lid, 13 the way to the lightning and its light on it
// 14-17 the street lamps nearest the eye and their reach, 18-21 their light
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> falling: array<vec4<f32>, 22>;
// What stands over each spot (`cover.rs`).
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<storage, read> cover: array<vec4<f32>, 8192>;

const BOX: f32 = 32.0;
const CELL: f32 = 0.5;
const HALF: f32 = 64.0;
const LAMPS: u32 = 4u;
// The most a lamp brightens a drop, of white on the screen.
const LAMP_MOST: f32 = 0.9;

struct Card {
    @location(0) start: vec3<f32>,
    @location(1) corner: vec2<f32>,
    // What it is, and three chances of its own.
    @location(2) own: vec4<f32>,
}

struct Seen {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) what: f32,
    @location(2) @interpolate(flat) fade: f32,
    @location(3) @interpolate(flat) own: vec3<f32>,
    @location(4) @interpolate(flat) glow: vec3<f32>,
}

fn gone() -> Seen {
    var out: Seen;
    out.position = vec4(0.0, 0.0, -1.0, 0.0);
    return out;
}

// The height of the first thing over a spot, with one in y where it is known.
fn roof(at: vec2<f32>) -> vec2<f32> {
    let cell = floor(at / CELL);
    let off = abs(cell + 0.5 - falling[9].xy);
    if max(off.x, off.y) > HALF {
        return vec2(0.0);
    }
    let wrapped = vec2<i32>(cell) & vec2(127, 127);
    let n = u32(wrapped.y * 128 + wrapped.x);
    let y = cover[n / 4u][n % 4u];
    return vec2(y, f32(abs(y) < 9.0e4));
}

// The street lamps' light on a drop at `p`, as seen: falling off as the
// square of the way to the bulb, softened over its first metre, gone at its
// reach, and drawing near a most however close.
fn by_lamps(p: vec3<f32>) -> vec3<f32> {
    var sum = vec3(0.0);
    for (var n = 0u; n < LAMPS; n++) {
        let lamp = falling[14u + n];
        let to = p - lamp.xyz;
        let d2 = dot(to, to);
        let reach2 = max(lamp.w * lamp.w, 1e-4);
        let edge = saturate(1.0 - d2 * d2 / (reach2 * reach2));
        sum += falling[18u + n].rgb * edge * edge / (d2 + 1.0);
    }
    let seen = sum * view.exposure;
    return seen / (1.0 + max(seen.r, max(seen.g, seen.b)) / LAMP_MOST);
}

// Off the eye, where a card is that started at `start` and was carried `by`
// in a box `size` wide.
fn off_eye(start: vec3<f32>, by: vec3<f32>, size: f32) -> vec3<f32> {
    return (fract(start + (by - falling[11].xyz) / size) - 0.5) * size;
}

fn hash(p: vec2<f32>) -> vec2<f32> {
    var q = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.xx + q.yz) * q.zy);
}

// Metres a pixel covers at `dist`.
fn pixel(dist: f32) -> f32 {
    return 2.0 * dist / (view.clip_from_view[1][1] * view.viewport.w);
}

// A streak through `p` along `way`, `long` by `wide` metres, no thinner than
// a pixel and fainter by as much as it is fattened.
struct Streak {
    at: vec3<f32>,
    kept: f32,
}

fn streak(p: vec3<f32>, way: vec3<f32>, long: f32, wide: f32, corner: vec2<f32>) -> Streak {
    let off = p - falling[11].xyz;
    let dist = length(off);
    let side = normalize(cross(way, off) + vec3(1e-5, 0.0, 0.0));
    let drawn = max(wide, pixel(dist) * 1.1);
    var out: Streak;
    out.at = p + way * long * (corner.y - 0.5) + side * drawn * (corner.x - 0.5);
    out.kept = max(wide / drawn, 0.4);
    return out;
}

@vertex
fn vertex(card: Card) -> Seen {
    let eye = falling[11].xyz;
    let time = falling[1].w;
    let what = card.own.x;
    let own = card.own.yzw;
    let across = view.world_from_view[0].xyz;
    let upward = view.world_from_view[1].xyz;
    var out: Seen;
    out.uv = card.corner;
    out.what = what;
    out.own = own;
    var at = vec3(0.0);

    if what < 0.5 {
        // Rain.
        if own.x > falling[0].x {
            return gone();
        }
        let by = select(falling[1].xyz, falling[2].xyz, own.y > 0.5);
        let off = off_eye(card.start, by, BOX);
        let dist = length(off);
        let over = roof(eye.xz + off.xz).x;
        if dist < falling[0].w || eye.y + off.y < over {
            return gone();
        }
        let pace = max(length(falling[6].xyz), 0.1);
        let long = clamp(pace * 0.03, 0.1, 0.9) * (0.7 + 0.6 * own.z);
        let drop = streak(eye + off, falling[6].xyz / pace, long, 0.008, card.corner);
        at = drop.at;
        out.glow = by_lamps(eye + off);
        // Drops close by fill the screen as smears, and are let go.
        out.fade = drop.kept * smoothstep(0.8, 3.0, dist) * (1.0 - smoothstep(0.6, 1.0, dist / (BOX * 0.5)));
    } else if what < 1.5 {
        // A splash, somewhere else each time it goes.
        if own.x > falling[0].x {
            return gone();
        }
        let life = 0.26 + 0.2 * own.y;
        let turn = time / life + own.z * 17.0;
        let age = fract(turn);
        let spot = hash(card.start.xz * 917.0 + floor(turn) * vec2(0.731, 0.417));
        let off = (fract(spot - eye.xz / BOX) - 0.5) * BOX;
        let on = roof(eye.xz + off);
        let dist = length(vec3(off.x, on.x - eye.y, off.y));
        if on.y < 0.5 || dist > 14.0 || dist < falling[0].w {
            return gone();
        }
        let corner = card.corner - 0.5;
        let foot = vec3(eye.x + off.x, on.x + 0.02, eye.z + off.y);
        // Rings only on standing water, and drops only bounce off what is wet.
        let pool = pooled(foot.xz + falling[10].xy, falling[5].w);
        if (own.y > 0.45 && pool < 0.5) || own.x > falling[2].w * falling[0].x {
            return gone();
        }
        if own.y > 0.45 {
            let wide = 0.03 + 0.13 * sqrt(age);
            at = foot + vec3(corner.x, 0.0, corner.y) * wide;
        } else {
            let wide = 0.05 + 0.07 * age;
            at = foot + across * corner.x * wide + vec3(0.0, (card.corner.y) * 0.16 * (0.35 + age), 0.0);
        }
        out.own = vec3(own.x, own.y, age);
        out.glow = by_lamps(foot);
        out.fade = (1.0 - age) * (1.0 - smoothstep(8.0, 14.0, dist));
    } else if what < 2.5 {
        // A veil of rain further off than its drops are told apart.
        let off = off_eye(card.start, vec3(0.0), BOX * 4.0) * vec3(1.0, 0.12, 1.0);
        let dist = length(off.xz);
        if dist < 16.0 || falling[0].w > 0.0 {
            return gone();
        }
        let slant = falling[6].xyz / max(length(falling[6].xyz), 0.1);
        let side = normalize(vec3(-off.z, 0.0, off.x));
        at = eye + off + side * (card.corner.x - 0.5) * 16.0 - slant * (card.corner.y - 0.5) * 22.0;
        out.fade = falling[0].x * smoothstep(16.0, 24.0, dist) * (1.0 - smoothstep(44.0, 64.0, dist));
    } else if what < 3.5 {
        // Snow, swaying as it comes.
        if own.x > falling[0].y {
            return gone();
        }
        let by = select(falling[3].xyz, falling[4].xyz, own.y > 0.5);
        let swing = time * (0.7 + 0.9 * own.z) + own.y * 41.0;
        let sway = vec3(sin(swing), 0.0, cos(swing * 0.83)) * 0.3;
        let off = off_eye(card.start + sway / BOX, by, BOX);
        let dist = length(off);
        let over = roof(eye.xz + off.xz).x;
        if dist < falling[0].w || eye.y + off.y < over {
            return gone();
        }
        let wide = 0.016 + 0.03 * own.z * own.z;
        let drawn = max(wide, pixel(dist) * 2.6);
        let corner = card.corner - 0.5;
        at = eye + off + (across * corner.x + upward * corner.y) * drawn;
        out.fade = max(wide / drawn, 0.6) * smoothstep(0.3, 1.2, dist) * (1.0 - smoothstep(0.65, 1.0, dist / (BOX * 0.5)));
    } else if what < 4.5 {
        // Grit, close over the ground.
        if own.x > falling[0].z {
            return gone();
        }
        let lift = vec3(0.0, sin(time * (2.0 + 3.0 * own.z) + own.y * 60.0) * 0.25, 0.0);
        let off = off_eye(card.start, falling[5].xyz, BOX) + lift;
        let dist = length(off);
        let on = roof(eye.xz + off.xz);
        let up = eye.y + off.y - on.x;
        if dist < falling[0].w || on.y < 0.5 || up < 0.0 {
            return gone();
        }
        let pace = max(length(falling[7].xyz), 0.1);
        let long = clamp(pace * 0.022, 0.05, 0.7) * (0.5 + own.z);
        let grit = streak(eye + off, falling[7].xyz / pace, long, 0.005 + 0.005 * own.y, card.corner);
        at = grit.at;
        out.fade = grit.kept * exp(-up * 0.35) * smoothstep(0.3, 1.0, dist) * (1.0 - smoothstep(0.6, 1.0, dist / (BOX * 0.5)));
    } else {
        // A sheet of dust streaming along the ground.
        if own.x > falling[0].z {
            return gone();
        }
        let size = BOX * 2.0;
        let off = off_eye(card.start, falling[5].xyz, size);
        let on = roof(eye.xz + off.xz);
        let dist = length(off.xz);
        if on.y < 0.5 || dist < max(falling[0].w, 1.5) {
            return gone();
        }
        let wide = 6.0 + 7.0 * own.y;
        let high = 0.8 + 2.6 * own.z * own.z;
        let way = falling[5].xyz;
        let side = normalize(across * vec3(1.0, 0.0, 1.0) + vec3(1e-4, 0.0, 0.0));
        at = vec3(eye.x + off.x, on.x - 0.15, eye.z + off.z)
            + side * (card.corner.x - 0.5) * wide + vec3(0.0, (1.0 - card.corner.y) * high, 0.0);
        out.fade = falling[0].z * smoothstep(1.5, 6.0, dist) * (1.0 - smoothstep(0.7, 1.0, dist / (size * 0.5)));
    }
    out.position = position_world_to_clip(at);
    return out;
}

fn value(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(i).x;
    let b = hash(i + vec2(1.0, 0.0)).x;
    let c = hash(i + vec2(0.0, 1.0)).x;
    let d = hash(i + vec2(1.0, 1.0)).x;
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Let go where it meets what stands behind it.
fn soft(position: vec4<f32>, over: f32) -> f32 {
@if(DEPTH_PREPASS) {
    let behind = depth_ndc_to_view_z(prepass_depth(position, 0u));
    let here = depth_ndc_to_view_z(position.z);
    return saturate((here - behind) / over);
}
@if(!DEPTH_PREPASS)
    return 1.0;
}

const DUST: vec3<f32> = vec3(0.86, 0.5, 0.27);

@fragment
fn fragment(in: Seen) -> @location(0) vec4<f32> {
    let time = falling[1].w;
    let lit = falling[8].rgb * view.exposure;
    let mid = in.uv * 2.0 - 1.0;
    var colour = lit;
    var a = 0.0;
    // How much it hides of what is behind it, of how much it shows.
    var hides = 0.5;
    if in.what < 0.5 {
        let along = 1.0 - mid.y * mid.y;
        a = (1.0 - abs(mid.x)) * along * 0.8 * in.fade;
        colour = lit + in.glow;
    } else if in.what < 1.5 {
        colour = lit + in.glow;
        if in.own.y > 0.45 {
            let d = length(mid);
            a = smoothstep(0.62, 0.8, d) * (1.0 - smoothstep(0.82, 1.0, d)) * 0.95 * in.fade;
        } else {
            let arc = abs(mid.x) - 0.25 - 0.5 * in.uv.y;
            let drops = smoothstep(0.2, 0.0, abs(arc)) * (0.5 + 0.5 * sin(in.uv.y * 19.0 + in.own.x * 40.0));
            a = drops * (1.0 - in.uv.y) * 0.75 * in.fade;
        }
    } else if in.what < 2.5 {
        let fall = vec2(in.uv.x * 60.0 + in.own.x * 91.0, in.uv.y * 3.0 - time * (1.6 + in.own.y));
        let lines = value(fall) * value(fall * vec2(0.23, 0.6) + 7.0);
        let edge = (1.0 - mid.x * mid.x) * (1.0 - mid.y * mid.y);
        a = lines * lines * edge * 0.15 * in.fade * soft(in.position, 4.0);
    } else if in.what < 3.5 {
        let d = length(mid);
        a = (1.0 - smoothstep(0.35, 1.0, d)) * 0.9 * in.fade;
        colour = lit * 2.2;
        hides = 1.0;
    } else if in.what < 4.5 {
        let along = 1.0 - mid.y * mid.y;
        a = (1.0 - abs(mid.x)) * along * 0.9 * in.fade;
        colour = lit * DUST;
        hides = 1.0;
    } else {
        let flow = vec2(in.uv.x * 5.0 + in.own.x * 37.0, in.uv.y * 2.2 - time * 0.5 + in.own.y * 11.0);
        let wisps = value(flow) * 0.6 + value(flow * 2.7 + 3.1) * 0.4;
        let edge = (1.0 - mid.x * mid.x) * smoothstep(0.0, 0.85, in.uv.y) * (1.0 - smoothstep(0.93, 1.0, in.uv.y));
        a = smoothstep(0.25, 0.8, wisps) * edge * 0.65 * in.fade * soft(in.position, 1.2);
        colour = lit * DUST;
        hides = 1.0;
    }
    return vec4(colour * a, a * hides);
}
