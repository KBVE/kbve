// The system out of the air (`system_map.rs`): Replica Gaia at the middle,
// Ochre, the station and the ship set out from her ground by the log of how
// far off each is, seen square on from the way the view is turned.

import bevy_render::globals::Globals;
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

@group(0) @binding(1) var<uniform> globals: Globals;

struct Seen {
    right: vec4<f32>,
    up: vec4<f32>,
    home: vec4<f32>,
    ochre: vec4<f32>,
    station: vec4<f32>,
    ship: vec4<f32>,
    heading: vec4<f32>,
    fade: vec4<f32>,
    rings: vec4<f32>,
}

@group(1) @binding(0) var<uniform> seen: Seen;

const INK: vec3<f32> = vec3(0.75, 1.0, 0.8);
const SEA: vec3<f32> = vec3(0.08, 0.32, 0.52);
const LAND: vec3<f32> = vec3(0.32, 0.52, 0.3);
const DUST: vec3<f32> = vec3(0.78, 0.48, 0.22);
const STATION: vec3<f32> = vec3(1.0, 0.82, 0.45);
// Toward the light, on the picture: up and to the left, and toward the eye.
const LIGHT: vec3<f32> = vec3(-0.5, 0.6, 0.62);

fn dice(c: vec2<f32>) -> f32 {
    return fract(sin(dot(c, vec2(127.1, 311.7))) * 43758.5453);
}

fn rolling(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(dice(i), dice(i + vec2(1.0, 0.0)), u.x),
        mix(dice(i + vec2(0.0, 1.0)), dice(i + vec2(1.0, 1.0)), u.x),
        u.y,
    );
}

fn flat(at: vec3<f32>) -> vec2<f32> {
    return vec2(dot(at, seen.right.xyz), dot(at, seen.up.xyz));
}

// A ball of `radius` at `middle`, lit from the picture's light: its colour
// and how much of the pixel it covers.
fn ball(p: vec2<f32>, middle: vec2<f32>, radius: f32, pixel: f32, colour: vec3<f32>) -> vec4<f32> {
    let off = (p - middle) / max(radius, 1e-5);
    let d = dot(off, off);
    let cover = 1.0 - smoothstep(1.0 - pixel / radius * 2.0, 1.0, sqrt(d));
    if cover <= 0.0 {
        return vec4(0.0);
    }
    let normal = vec3(off, sqrt(max(1.0 - d, 0.0)));
    let lit = max(dot(normal, normalize(LIGHT)), 0.0) * 0.9 + 0.08;
    let rim = pow(1.0 - normal.z, 3.0) * 0.5;
    return vec4(colour * lit + vec3(0.35, 0.55, 1.0) * rim, cover);
}

// A thin ring of `radius` about `middle`.
fn ring(p: vec2<f32>, middle: vec2<f32>, radius: f32, pixel: f32) -> f32 {
    let d = abs(length(p - middle) - radius);
    return 1.0 - smoothstep(0.0, pixel * 1.2, d);
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let span = seen.up.w;
    let p = (in.uv - 0.5) * vec2(in.size.x / in.size.y, -1.0) * 2.0 * span;
    let pixel = 2.0 * span / in.size.y;

    // Space, and its stars, fixed to the screen.
    var colour = vec3(0.004, 0.006, 0.014);
    let cell = floor(in.uv * in.size / 3.0);
    let star = dice(cell);
    colour += vec3(0.7, 0.8, 1.0) * step(0.997, star) * (0.3 + 0.7 * dice(cell + 7.0));

    let home = flat(seen.home.xyz);
    // How far out each tenfold is, from Gaia's ground.
    for (var i = 0; i < 4; i++) {
        colour = mix(colour, INK, ring(p, home, seen.rings[i], pixel) * 0.12);
    }

    // The ship's way out to Ochre.
    let ship = flat(seen.ship.xyz);
    let ochre = flat(seen.ochre.xyz);
    if seen.ochre.w > 0.0 {
        let along = ochre - ship;
        let t = clamp(dot(p - ship, along) / max(dot(along, along), 1e-6), 0.0, 1.0);
        let d = length(p - (ship + along * t));
        let dash = step(0.5, fract(t * length(along) / (pixel * 14.0)));
        colour = mix(colour, INK, (1.0 - smoothstep(0.0, pixel, d)) * dash * 0.25);
    }

    // Gaia, sea and land as broad as her map's, and Ochre.
    let q = (p - home) / seen.home.w * 3.0;
    let land = smoothstep(0.5, 0.58, rolling(q) * 0.65 + rolling(q * 2.7 + 5.0) * 0.35);
    let gaia = ball(p, home, seen.home.w, pixel, mix(SEA, LAND, land * 0.7));
    colour = mix(colour, gaia.rgb, gaia.a);
    if seen.ochre.w > 0.0 {
        let o = ball(p, ochre, seen.ochre.w, pixel, DUST);
        colour = mix(colour, o.rgb, o.a);
    }

    // The station: a small diamond.
    if seen.station.w > 0.0 {
        let s = abs(p - flat(seen.station.xyz));
        let size = 0.012;
        colour = mix(colour, STATION, 1.0 - smoothstep(size - pixel, size, s.x + s.y));
    }

    // The ship: a dot and its heading.
    let dot_size = 0.009;
    colour = mix(colour, INK, 1.0 - smoothstep(dot_size - pixel, dot_size, length(p - ship)));
    let way = seen.heading.xy;
    if dot(way, way) > 1e-6 {
        let tip = ship + normalize(way) * 0.05;
        let t = clamp(dot(p - ship, tip - ship) / dot(tip - ship, tip - ship), 0.0, 1.0);
        let d = length(p - (ship + (tip - ship) * t));
        colour = mix(colour, INK, 1.0 - smoothstep(pixel * 0.6, pixel * 1.6, d));
    }

    return vec4(colour, seen.fade.x);
}
