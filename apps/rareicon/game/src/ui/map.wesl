import bevy_render::globals::Globals;
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

@group(0) @binding(1) var<uniform> globals: Globals;

@group(1) @binding(0) var<uniform> unturn: vec4<f32>;
@group(1) @binding(1) var<uniform> middle: vec4<f32>;
@group(1) @binding(2) var<uniform> marks: vec4<f32>;
@group(1) @binding(3) var chart: texture_2d<f32>;
@group(1) @binding(4) var chart_sampler: sampler;
@group(1) @binding(5) var roofs: texture_2d<u32>;
@group(1) @binding(6) var<uniform> art: vec4<f32>;

// `world/water.wesl`'s, from deep to the crest of its foam.
const WATER_RAMP = array<vec3<f32>, 5>(
    vec3<f32>(0.017, 0.075, 0.190),
    vec3<f32>(0.055, 0.210, 0.400),
    vec3<f32>(0.220, 0.520, 0.560),
    vec3<f32>(0.360, 0.620, 0.640),
    vec3<f32>(0.780, 0.880, 0.890),
);
const ROOF_TONES = array<vec3<f32>, 4>(
    vec3<f32>(0.66, 0.33, 0.24),
    vec3<f32>(0.40, 0.43, 0.50),
    vec3<f32>(0.70, 0.58, 0.36),
    vec3<f32>(0.52, 0.29, 0.27),
);
const ROOF_SHADES = array<f32, 4>(0.45, 0.72, 1.0, 1.16);
const HAZE = vec3<f32>(0.80, 0.86, 0.90);
const PLAYER = vec3<f32>(0.86, 0.22, 0.16);
const BAYER = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

/// Toward the sun, which stands in the north-west as it does in the world.
const SUN = vec2<f32>(-0.7071, 0.7071);
const ROOF_TILES: f32 = 2.0;
const LANE: u32 = 1u;
const ROAD: u32 = 40u;
const BRIDGE: u32 = 41u;
const PLANKS = vec3<f32>(0.55, 0.41, 0.28);

/// Tiles of rise drawn for a level: the world's two, stood up further so a
/// terrace still throws a shadow seen from this high.
const RELIEF: f32 = 10.0;

/// How far above a level's line the wall up to the next one takes, in levels.
const WALL: f32 = 0.08;

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y,
    );
}

fn fbm(p: vec2<f32>) -> f32 {
    return noise(p) * 0.55 + noise(p * 2.03 + 17.0) * 0.3 + noise(p * 4.1 + 41.0) * 0.15;
}

fn bayer(cell: vec2<f32>) -> f32 {
    let at = vec2<i32>(cell - floor(cell / 4.0) * 4.0);
    var table = BAYER;
    return (table[at.y * 4 + at.x] + 0.5) / 16.0;
}

/// A step of one of the ramps, the light having said how far up it.
fn shade(ramp: u32, v: f32) -> vec3<f32> {
    let at = u32(clamp(floor(v), 0.0, 4.0));
    var earth_ramp = EARTH_RAMP;
    var rock_ramp = ROCK_RAMP;
    var water_ramp = WATER_RAMP;
    switch ramp {
        case 3u: { return earth_ramp[at]; }
        case 4u: { return rock_ramp[at]; }
        default: { return water_ramp[at]; }
    }
}

/// As [`shade`], the lawn's ramps (shade, sun, dry) being `habitat`'s own.
fn paint(ramp: u32, habitat: u32, v: f32) -> vec3<f32> {
    if ramp >= 3u {
        return shade(ramp, v);
    }
    let at = u32(clamp(floor(v), 0.0, 4.0));
    var lawns = LAWN_RAMPS;
    return lawns[(min(habitat, HABITATS - 1u) * 3u + ramp) * 5u + at];
}

fn read(tile: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(chart, chart_sampler, tile / marks.z, 0.0);
}

/// The ground as the world stands it: flat terraces, and a wall up to each
/// from the line its level is cut at.
fn terrace(tile: vec2<f32>) -> f32 {
    let h = read(tile).r * LEVELS;
    return min(floor(h) + smoothstep(0.0, WALL, fract(h)), LEVELS);
}

/// Which lawn ramp, shade, sun or dry, and whose habitat: an index, so read
/// as it was baked and never between.
fn lawn(tile: vec2<f32>) -> vec2<u32> {
    let side = vec2<i32>(textureDimensions(chart));
    let at = clamp(vec2<i32>(floor(tile / marks.z * vec2<f32>(side))), vec2<i32>(0), side - 1);
    let code = u32(round(textureLoad(chart, at, 0).b * 255.0));
    return vec2<u32>(code % 3u, code / 3u);
}

fn is_roof(code: u32) -> bool {
    return code >= 2u && code < ROAD;
}

fn roof_at(tile: vec2<f32>) -> u32 {
    let side = vec2<i32>(textureDimensions(roofs));
    let at = vec2<i32>(floor(tile / ROOF_TILES));
    if any(at < vec2<i32>(0)) || any(at >= side) {
        return 0u;
    }
    return textureLoad(roofs, at, 0).r;
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    // Every pixel worked out once for the art pixel it falls in, as the world
    // under it is drawn.
    let size = art.x;
    let cell = floor(in.uv * in.size / size);
    let px = (cell + 0.5) * size;
    let d = vec2<f32>(px.x - in.size.x * 0.5, in.size.y * 0.5 - px.y);
    let unturned = mat2x2<f32>(unturn.xy, unturn.zw);
    let tile = middle.xy + unturned * d;
    let right = unturned * vec2<f32>(size, 0.0);
    let up = unturned * vec2<f32>(0.0, size);
    let time = globals.time;
    let dither = bayer(cell) - 0.5;

    let here = read(tile);
    let pond = here.g;
    let wet = pond > 0.25;

    // The ground's texels are eight tiles: read them a little askew, so their
    // edges wander as a meadow's do instead of running square.
    let askew = tile + (vec2<f32>(fbm(tile / 23.0), fbm(tile / 23.0 + 9.7)) - 0.5) * 18.0;
    let ground = read(askew);

    let level = terrace(tile);
    let reach = 2.0;
    let east = terrace(tile + vec2<f32>(reach, 0.0)) - terrace(tile - vec2<f32>(reach, 0.0));
    let north = terrace(tile + vec2<f32>(0.0, reach)) - terrace(tile - vec2<f32>(0.0, reach));
    let slope = vec2<f32>(east, north) / (2.0 * reach) * RELIEF;
    let normal = normalize(vec3<f32>(-slope.x, -slope.y, 1.0));
    let sun = normalize(vec3<f32>(SUN, 0.9));
    let diffuse = max(dot(normal, sun), 0.0);
    let steep = length(slope);
    let facing = -dot(slope / max(steep, 1e-5), SUN);

    // A higher terrace toward the sun stands between it and here.
    var shadow = 0.0;
    for (var k = 1; k <= 4; k++) {
        let above = terrace(tile + SUN * f32(k) * 4.0) - level;
        shadow = max(shadow, smoothstep(0.25, 0.75, above) * (1.0 - f32(k) * 0.15));
    }

    let cloud = smoothstep(0.52, 0.72, fbm((tile + vec2<f32>(time * 3.0, time * 1.4)) / 260.0));
    let mottle = fbm(tile / 48.0) - 0.5;
    let flat_light = sun.z;
    var v = 2.0
        + (diffuse - flat_light) * 4.5
        - shadow * 1.6
        - cloud * 0.9
        + mottle * 1.3
        + level / LEVELS * 0.6
        + dither;

    let grown = lawn(askew);
    let habitat = grown.y;
    var ramp = grown.x;
    if ramp == 0u {
        v -= 0.4;
    }
    if ground.a + dither * 0.3 > 0.5 {
        ramp = 3u;
    }
    if pond + dither * 0.06 > 0.13 {
        ramp = 3u;
        v += 0.9;
    }
    if steep > 0.9 && facing > -0.1 {
        ramp = 4u;
        v -= 0.3;
    }

    // A wall's lip catches the sun; the foot of one is in its own shade.
    let above_up = terrace(tile + up) - level;
    let below_down = level - terrace(tile - up);
    if above_up > 0.5 {
        ramp = 4u;
        v = 0.0;
    } else if below_down > 0.5 {
        v += 1.2;
    }

    var colour = paint(ramp, habitat, v);

    // Towns: lanes, then roofs pitched either side of the ridge, outlined as
    // every sprite in the world is.
    let code = roof_at(tile);
    if code == LANE {
        colour = shade(4u, 2.6 + (diffuse - flat_light) * 3.0 - cloud * 0.8 + dither * 0.5);
    }
    // The ways between: packed earth, its verges a step darker so a road
    // reads as a line through the grass and not a smear of it.
    // Seen from high enough, a way is narrower than a pixel and would fall
    // between the samples: a pixel any corner of which is on one is.
    let corner = (right + up) * 0.5;
    let crossed = (right - up) * 0.5;
    let near_road = roof_at(tile + corner) == ROAD
        || roof_at(tile - corner) == ROAD
        || roof_at(tile + crossed) == ROAD
        || roof_at(tile - crossed) == ROAD;
    if code == ROAD || (code == 0u && near_road) {
        let wide = code == ROAD
            && roof_at(tile + right) == ROAD
            && roof_at(tile - right) == ROAD
            && roof_at(tile + up) == ROAD
            && roof_at(tile - up) == ROAD;
        let lit = 3.3 + (diffuse - flat_light) * 3.0 - shadow * 1.2 - cloud * 0.8 + dither * 0.5;
        colour = shade(3u, select(lit - 0.9, lit, wide));
    }
    if is_roof(code) {
        var tones = ROOF_TONES;
        var shades = ROOF_SHADES;
        let which = (code - 2u) / 2u;
        var step = select(2u, 1u, ((code - 2u) & 1u) == 1u);
        let edge = roof_at(tile + right) != code
            || roof_at(tile - right) != code
            || roof_at(tile + up) != code
            || roof_at(tile - up) != code;
        if edge {
            step = 0u;
        } else if roof_at(tile + up * 2.0) != code && step == 2u {
            step = 3u;
        }
        colour = tones[which % 4u] * shades[step] * (1.0 - cloud * 0.2);
    } else if is_roof(roof_at(tile - right + up)) || is_roof(roof_at(tile - right + up * 2.0)) {
        colour = paint(ramp, habitat, v - 1.5);
    }

    if code == BRIDGE {
        let rail = roof_at(tile + right) != BRIDGE
            || roof_at(tile - right) != BRIDGE
            || roof_at(tile + up) != BRIDGE
            || roof_at(tile - up) != BRIDGE;
        colour = PLANKS * select(1.0, 0.55, rail) * (1.0 - cloud * 0.2);
    } else if wet {
        let depth = clamp((pond - 0.5) * 2.0, 0.0, 1.0);
        let ripple = noise(tile * 0.35 + vec2<f32>(time * 0.4, time * 0.25));
        var w = 2.6 - depth * 2.4 - cloud * 0.6 + dither * 0.8;
        if ripple > 0.9 {
            w = 4.0;
        } else if ripple > 0.82 {
            w = max(w, 3.0);
        }
        // The shore inked as the world inks it.
        let shore = read(tile + up).g <= 0.25
            || read(tile - up).g <= 0.25
            || read(tile + right).g <= 0.25
            || read(tile - right).g <= 0.25;
        colour = select(shade(5u, w), shade(4u, 0.0), shore);
    }

    // The edge of what was charted thins into the haze, a pixel at a time.
    let uv = tile / marks.z;
    let rim = min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y));
    let charted = smoothstep(0.0, 0.08, rim) * marks.w;
    if charted < bayer(cell) {
        colour = HAZE * (0.94 + 0.06 * fbm(tile / 90.0));
    }

    let player = inverse2(unturned) * (marks.xy - middle.xy);
    let apart = length(d - player) / size;
    let pulse = fract(time * 0.6);
    let ring = abs(apart - mix(2.0, 7.0, pulse)) < 0.6 && pulse < 0.8;
    if apart < 2.5 || ring {
        colour = mix(colour, vec3<f32>(1.0), middle.w);
    }
    if apart < 1.5 {
        colour = mix(colour, PLAYER, middle.w);
    }

    return vec4<f32>(colour, middle.z);
}

fn inverse2(m: mat2x2<f32>) -> mat2x2<f32> {
    let det = m[0][0] * m[1][1] - m[1][0] * m[0][1];
    return mat2x2<f32>(
        vec2<f32>(m[1][1], -m[0][1]) / det,
        vec2<f32>(-m[1][0], m[0][0]) / det,
    );
}
