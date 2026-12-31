// A shot's light and what it strikes up (`impacts.rs`): a burst of sparks,
// chips and dust, a tracer, a bolt, or the scorch left behind. Everything is
// worked out from when it began; nothing is moved from the CPU.
//
// The mesh is quads: uv its corner, `uv_b.x` which quad it is.

import bevy_pbr::{
    render::mesh_functions,
    render::forward_io::{Vertex, VertexOutput, decompress_vertex},
    render::view_transformations::{position_world_to_clip, depth_ndc_to_view_z},
    render::mesh_view_bindings::{view, globals, lights},
    prepass::utils::prepass_depth,
};

// Its light's colour.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> hot: vec4<f32>;
// Its dust's and chips' colour, and how thick the dust is.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> pale: vec4<f32>;
// What it is, when it began, its seed, and seconds it lasts.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> state: vec4<f32>;
// How many of a burst's quads are sparks, chips and dust, and its extras:
// one a flash, two a ring, four a fireball, summed.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> parts: vec4<f32>;
// How fast it flies out, how wide, its flash's size and its dust's.
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> flung: vec4<f32>;

const TRACER: f32 = 1.0;
const BOLT: f32 = 2.0;
const SCORCH: f32 = 3.0;
const SPARK: f32 = 0.0;
const CHIP: f32 = 1.0;
const DUST: f32 = 2.0;
const FLASH: f32 = 3.0;
const RING: f32 = 4.0;
const PI: f32 = 3.14159265;
// The globals' clock starts again every hour.
const HOUR: f32 = 3600.0;

fn since() -> f32 {
    let age = globals.time - state.y;
    return select(age, age + HOUR, age < -1.0);
}

fn roll(i: f32, k: f32) -> f32 {
    let p = fract(vec3(i * 0.1031, k * 0.1130 + state.z, state.z * 7.137 + i * 0.0973));
    let q = p + dot(p, p.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(vec3(p.xyx) * 0.1031);
    let r = q + dot(q, q.yzx + 33.33);
    return fract((r.x + r.y) * r.z);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
        mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x),
        u.y,
    );
}

fn billow(p: vec2<f32>) -> f32 {
    return noise(p) * 0.55 + noise(p * 2.1 + 7.3) * 0.3 + noise(p * 4.3 + 2.9) * 0.15;
}

fn tangent(n: vec3<f32>) -> vec3<f32> {
    let aside = select(vec3(0.0, 1.0, 0.0), vec3(1.0, 0.0, 0.0), abs(n.y) > 0.9);
    return normalize(cross(aside, n));
}

fn has(extra: u32) -> bool {
    return (u32(parts.w) & extra) != 0u;
}

// The scene's light on dust: the sun's at the eye's exposure, and the sky's.
fn lit() -> vec3<f32> {
    var sun = vec3(0.0);
    if lights.n_directional_lights > 0u {
        sun = lights.directional_lights[0].color.rgb * view.exposure / PI;
    }
    return sun * 0.85 + vec3(0.02, 0.022, 0.026);
}

struct Laid {
    world: vec3<f32>,
    role: f32,
    // Nought as it begins to one as it ends; past one it is not drawn.
    age: f32,
    tint: vec3<f32>,
}

// A quad turned to the eye.
fn card(at: vec3<f32>, corner: vec2<f32>, size: f32, turn: f32) -> vec3<f32> {
    let c = cos(turn);
    let s = sin(turn);
    let p = vec2(corner.x * c - corner.y * s, corner.x * s + corner.y * c) * size;
    return at + view.world_from_view[0].xyz * p.x + view.world_from_view[1].xyz * p.y;
}

// A quad along `way`, its width turned to the eye.
fn strip(at: vec3<f32>, way: vec3<f32>, along: f32, across: f32) -> vec3<f32> {
    let side = cross(way, view.world_position - at);
    return at + way * along + side / max(length(side), 1e-4) * across;
}

fn burst(i: f32, corner: vec2<f32>, at: vec3<f32>, up: vec3<f32>) -> Laid {
    let age = since();
    let size = length(up);
    let n = up / max(size, 1e-4);
    let lean = roll(i, 1.0) * 2.0 - 1.0;
    let turn = roll(i, 2.0) * 2.0 * PI;
    let flat_out = sqrt(max(1.0 - lean * lean, 0.0));
    let astray = vec3(flat_out * cos(turn), lean, flat_out * sin(turn));
    var way = normalize(n + astray * flung.y);
    // Nothing flies into what was struck.
    way = normalize(way + n * max(0.0, 0.05 - dot(way, n)) * 2.0);
    let r = roll(i, 3.0);
    let r2 = roll(i, 4.0);
    let far = distance(view.world_position, at);
    var out: Laid;
    out.role = -1.0;
    out.age = 2.0;
    out.world = at;
    out.tint = vec3(r, r2, roll(i, 5.0));

    if i < parts.x {
        let k = 3.5;
        let speed = flung.x * size * (0.25 + 1.1 * r * r);
        let thinned = exp(-k * age);
        let p = at + way * speed * (1.0 - thinned) / k - vec3(0.0, 4.9 * age * age, 0.0);
        let going = way * speed * thinned - vec3(0.0, 9.8 * age, 0.0);
        let pace = length(going);
        out.role = SPARK;
        out.age = age / (state.w * (0.2 + 0.5 * r2));
        let reach = 0.008 * size + pace * 0.016;
        let wide = max(0.006 * size, far * 0.0007);
        out.world = strip(p, going / max(pace, 1e-4), corner.y * reach, corner.x * wide);
    } else if i < parts.x + parts.y {
        let k = 1.2;
        let speed = flung.x * size * (0.2 + 0.5 * r);
        let p = at + way * speed * (1.0 - exp(-k * age)) / k - vec3(0.0, 4.9 * age * age, 0.0);
        out.role = CHIP;
        out.age = age / (state.w * (0.35 + 0.45 * r2));
        let wide = max(size * (0.008 + 0.022 * r2), far * 0.0006);
        out.world = card(p, corner, wide, turn + age * (r - 0.5) * 24.0);
    } else if i < parts.x + parts.y + parts.z {
        let k = 4.0;
        let speed = flung.x * size * (0.08 + 0.42 * r);
        let p = at + way * speed * (1.0 - exp(-k * age)) / k
            + vec3(0.0, age * 0.22 * size, 0.0);
        out.role = DUST;
        out.age = age / (state.w * (0.45 + 0.55 * r2));
        let grown = 1.0 - exp(-3.0 * saturate(out.age));
        let wide = flung.w * size * (0.3 + 0.8 * grown) * (0.55 + 0.75 * r);
        out.world = card(p, corner, wide, turn + age * (r2 - 0.5));
    } else if i == 46.0 && has(1u) {
        out.role = FLASH;
        out.age = age / 0.075;
        out.world = card(at + n * 0.04 * size, corner, flung.z * size * (0.7 + 0.5 * age / 0.075), state.z * 6.0);
    } else if i == 47.0 && has(2u) {
        out.role = RING;
        out.age = age / 0.4;
        let x = tangent(n);
        let y = cross(n, x);
        let wide = flung.z * size * (0.3 + 2.4 * (1.0 - exp(-7.0 * age)));
        out.world = at + n * 0.05 * size + (x * corner.x + y * corner.y) * wide;
    }
    return out;
}

fn tracer(i: f32, corner: vec2<f32>, at: vec3<f32>, along: vec3<f32>) -> Laid {
    let age = since();
    let long = max(length(along), 1e-3);
    let way = along / long;
    let pace = max(long / 0.09, 450.0);
    let head = age * pace;
    let streak = min(long * 0.4, 16.0);
    var out: Laid;
    out.role = i;
    out.tint = vec3(0.0);
    var span = vec2(clamp(head - streak, 0.0, long), clamp(head, 0.0, long));
    out.age = select(0.0, 2.0, head - streak > long);
    var thick = 0.022;
    if i > 0.5 {
        span = vec2(0.0, min(head, long));
        out.age = age / state.w;
        thick = 0.01;
    }
    let t = mix(span.x, span.y, corner.y * 0.5 + 0.5);
    let p = at + way * (t - long * 0.5);
    let wide = max(thick, distance(view.world_position, p) * (0.0008 + 0.0008 * (1.0 - i)));
    out.world = strip(p, way, 0.0, corner.x * wide);
    return out;
}

fn bolt(i: f32, corner: vec2<f32>, at: vec3<f32>, along: vec3<f32>) -> Laid {
    let way = normalize(along);
    var out: Laid;
    out.role = i;
    out.age = 0.0;
    out.tint = vec3(0.0);
    let far = distance(view.world_position, at);
    if i < 0.5 {
        out.world = strip(at, way, -0.5 + corner.y * 1.1, corner.x * max(0.1, far * 0.0014));
    } else if i < 1.5 {
        out.world = strip(at, way, -0.7 + corner.y * 1.6, corner.x * max(0.34, far * 0.004));
    } else if i < 2.5 {
        out.world = card(at, corner, max(0.75, far * 0.009), 0.0);
    } else if i < 3.5 {
        out.world = strip(at, way, -5.0 + corner.y * 4.5, corner.x * max(0.16, far * 0.0012));
    } else {
        out.age = 2.0;
        out.world = at;
    }
    return out;
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let frame = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let at = frame[3].xyz;
    let up = frame[1].xyz;
    let i = vertex.uv_b.x;
    var out: VertexOutput;
    out.uv = vertex.uv;
    if state.x == SCORCH {
        let size = length(up);
        let n = up / max(size, 1e-4);
        let x = tangent(n);
        let y = cross(n, x);
        out.uv = vertex.uv * 1.5;
        let world = at + n * 0.05 + (x * out.uv.x + y * out.uv.y) * size;
        out.world_position = vec4(world, 1.0);
        out.world_normal = n;
        out.uv_b = vec2(size, since() / max(state.w, 1e-3));
        out.position = position_world_to_clip(world);
    } else {
        var laid: Laid;
        if state.x == TRACER {
            laid = tracer(i, vertex.uv, at, up);
        } else if state.x == BOLT {
            laid = bolt(i, vertex.uv, at, up);
        } else {
            laid = burst(i, vertex.uv, at, up);
        }
        // What is over, or not begun, draws nothing.
        let drawn = laid.age >= 0.0 && laid.age < 1.0;
        let world = select(at, laid.world, drawn);
        out.world_position = vec4(world, 1.0);
        out.world_normal = laid.tint;
        out.uv_b = vec2(laid.role, laid.age);
        out.position = position_world_to_clip(world);
    }
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

// Metres to what is drawn behind this pixel, along the way to it.
fn behind(frag: vec4<f32>, dir: vec3<f32>) -> f32 {
@if(DEPTH_PREPASS) {
    let drawn = prepass_depth(frag, 0u);
    if drawn > 0.0 {
        let ahead = -normalize(view.world_from_view[2].xyz);
        return -depth_ndc_to_view_z(drawn) / max(dot(dir, ahead), 1e-4);
    }
}
    return 1e9;
}

fn scorch(in: VertexOutput) -> vec4<f32> {
    let n = normalize(in.world_normal);
    let size = in.uv_b.x;
    let age = in.uv_b.y;
    let to = in.world_position.xyz - view.world_position;
    let dir = normalize(to);
    let away = behind(in.position, dir);
    let p = view.world_position + dir * away;
    let off = p - in.world_position.xyz;
    let x = tangent(n);
    let y = cross(n, x);
    // Laid on what is there, as far off the plane struck as a bump goes.
    let over = abs(dot(off, n) + 0.05);
    let on = 1.0 - smoothstep(size * 0.3, size * 0.6 + 0.04, over);
    let at = in.uv + vec2(dot(off, x), dot(off, y)) / max(size, 1e-4);
    let d = length(at);
    let ragged = billow(at * 2.6 + state.z * 40.0);
    let streaks = noise(vec2(atan2(at.y, at.x) * 3.0 + state.z * 20.0, 1.0));
    let soot = 1.0 - smoothstep(0.15, 0.95, d + (ragged - 0.5) * 0.5 + (streaks - 0.5) * 0.35);
    let pit = 1.0 - smoothstep(0.1, 0.2, d + (ragged - 0.5) * 0.1);
    let stays = smoothstep(0.0, 0.01, age) * (1.0 - smoothstep(0.7, 1.0, age)) * on;
    let cover = saturate(soot * 0.62 + pit * 0.4) * pale.w * stays;
    let embers = exp(-since() * 2.2) * (pit + soot * step(0.62, ragged) * 0.6) * on;
    return vec4(hot.rgb * embers + vec3(0.012, 0.011, 0.01) * cover, cover);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if state.x == SCORCH {
        return scorch(in);
    }
    let role = in.uv_b.x;
    let age = saturate(in.uv_b.y);
    let uv = in.uv;
    let across = saturate(1.0 - uv.x * uv.x);
    if state.x == TRACER {
        if role < 0.5 {
            let lead = pow(uv.y * 0.5 + 0.5, 1.6);
            let core = pow(across, 3.0);
            return vec4((hot.rgb * across * 0.5 + vec3(length(hot.rgb)) * core * 0.35) * lead, 0.0);
        }
        return vec4(hot.rgb * pow(across, 2.0) * 0.09 * pow(1.0 - age, 2.0), 0.0);
    }
    if state.x == BOLT {
        if role < 0.5 {
            let ends = saturate((1.0 - abs(uv.y)) * 5.0);
            return vec4((hot.rgb + vec3(length(hot.rgb))) * 0.6 * across * ends, 0.0);
        } else if role < 1.5 {
            let body = exp(-uv.x * uv.x * 5.0) * across * exp(-uv.y * uv.y * 3.0) * saturate(1.0 - uv.y * uv.y);
            let beat = 0.85 + 0.15 * sin(globals.time * 70.0 + uv.y * 9.0);
            return vec4(hot.rgb * body * 0.35 * beat, 0.0);
        } else if role < 2.5 {
            let r2 = dot(uv, uv);
            return vec4(hot.rgb * exp(-r2 * 6.0) * saturate(1.0 - r2) * 0.5, 0.0);
        }
        let wake = pow(uv.y * 0.5 + 0.5, 2.5);
        return vec4(hot.rgb * across * wake * 0.16, 0.0);
    }

    let r2 = dot(uv, uv);
    if role < SPARK + 0.5 {
        let heat = 1.0 - age;
        let body = pow(across, 1.5) * saturate(1.0 - uv.y * uv.y);
        let cooled = mix(vec3(1.0, 0.3, 0.06), vec3(1.0), heat * heat);
        return vec4(hot.rgb * cooled * body * heat * (0.5 + in.world_normal.x), 0.0);
    } else if role < CHIP + 0.5 {
        let cover = (1.0 - smoothstep(0.55, 1.0, r2)) * (1.0 - smoothstep(0.6, 1.0, age));
        let tone = pale.rgb * (0.55 + 0.6 * in.world_normal.x);
        return vec4(tone * lit() * cover, cover);
    } else if role < DUST + 0.5 {
        let dir = normalize(in.world_position.xyz - view.world_position);
        let gap = behind(in.position, dir) - distance(view.world_position, in.world_position.xyz);
        let soft = saturate(gap / max(flung.w * 0.5, 0.05));
        let cloud = billow(uv * 1.7 + in.world_normal.xy * 31.0 + age * 0.5);
        let shape = smoothstep(0.1, 0.75, (1.0 - sqrt(r2)) * (0.55 + cloud) - age * 0.18);
        let thin = smoothstep(0.0, 0.06, age) * pow(1.0 - age, 1.5);
        let cover = shape * thin * pale.w * soft;
        var light = pale.rgb * lit() * (0.75 + 0.35 * uv.y * 0.5 + 0.25 * cloud) * cover;
        if has(4u) {
            let fire = exp(-age * 7.0) * shape * soft * smoothstep(0.25, 0.75, cloud + 0.25 - age);
            light += hot.rgb * mix(vec3(1.0, 0.25, 0.05), vec3(1.0, 0.8, 0.5), exp(-age * 14.0)) * fire;
        }
        return vec4(light, cover);
    } else if role < FLASH + 0.5 {
        let turn = atan2(uv.y, uv.x);
        let star = pow(abs(cos(turn * 2.5 + state.z * 9.0)), 6.0) * (0.5 + 0.5 * noise(vec2(turn * 2.0, state.z * 50.0)));
        let r = sqrt(r2);
        let glow = exp(-r2 * 14.0) + star * exp(-r * 4.5) * 0.7 + exp(-r2 * 4.0) * 0.12;
        let white = exp(-r2 * 30.0);
        return vec4((hot.rgb + vec3(length(hot.rgb)) * white) * glow * saturate(1.0 - r2) * (1.0 - age), 0.0);
    } else if role < RING + 0.5 {
        let r = sqrt(r2);
        let band = exp(-pow((r - 0.8) * 9.0, 2.0)) * saturate((1.0 - r) * 8.0);
        return vec4(hot.rgb * band * 0.35 * pow(1.0 - age, 2.0), 0.0);
    }
    return vec4(0.0);
}
