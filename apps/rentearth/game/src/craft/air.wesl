// What the air does round the flown starship (`air.rs`): vapour off its tips
// and behind its engines, a cone of it at the speed of sound, the streaks its
// drive draws past, embers off its hull coming in from space, and the dust or
// spray it blows off the ground. Every piece is put where it is by what the
// ship is doing now; nothing is kept from frame to frame.

import bevy_pbr::{
    render::mesh_functions,
    render::forward_io::{Vertex, decompress_vertex},
    render::view_transformations::{position_world_to_clip, depth_ndc_to_view_z},
    render::mesh_view_bindings::{view, globals},
    prepass::utils::prepass_depth,
};

// Which piece, and the hull's half size.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> kind: vec4<f32>;
// Where on the hull vapour starts; `w` one behind an engine.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> tips: array<vec4<f32>, 4>;
// As `air.rs` tells it.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<storage> state: array<vec4<f32>>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var noise: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var noise_sampler: sampler;

const VAPOUR: u32 = 0u;
const CONE: u32 = 1u;
const STREAKS: u32 = 2u;
const EMBERS: u32 = 3u;
const DUST: u32 = 4u;
const TAU: f32 = 6.28318;

struct Drawn {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world: vec3<f32>,
    // How much of it there is, its seed, and how far through its life.
    @location(2) own: vec3<f32>,
};

// Smooth noise, a value a unit, over its own thirty-two.
fn noisy(p: vec3<f32>) -> f32 {
    return textureSampleLevel(noise, noise_sampler, p / 32.0, 0.0).r;
}

fn piled(p: vec3<f32>) -> f32 {
    return noisy(p) * 0.55 + noisy(p * 2.13 + 7.7) * 0.3 + noisy(p * 4.31 + 3.1) * 0.15;
}

fn half_size() -> vec3<f32> {
    return kind.yzw;
}

// A direction across `way`.
fn across(way: vec3<f32>) -> vec3<f32> {
    let off = select(vec3(0.0, 1.0, 0.0), vec3(1.0, 0.0, 0.0), abs(way.y) > 0.9);
    return normalize(cross(way, off));
}

@vertex
fn vertex(vertex_in: Vertex) -> Drawn {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let hull = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let middle = hull[3].xyz;
    let turned = mat3x3(hull[0].xyz, hull[1].xyz, hull[2].xyz);
    let eye = view.world_position;
    let way = state[0].xyz;
    let speed = state[1].w;
    let own = vertex.position;
    var out: Drawn;
    out.uv = vertex.uv;
    var world = middle;
    var strength = 0.0;
    var life = 0.0;
    switch u32(kind.x + 0.5) {
        case VAPOUR {
            let tip = tips[u32(own.x + 0.5)];
            let along = own.y;
            let start = middle + turned * tip.xyz;
            let engine = tip.w > 0.5;
            // Where the tip was, that long ago.
            let reach = select(210.0, 1100.0, engine);
            let ago = along * min(select(0.9, 2.4, engine), reach / max(speed, 1.0));
            world = start - way * speed * ago + 0.5 * state[1].xyz * ago * ago;
            let flow = normalize(way * speed - state[1].xyz * ago + way * 1e-3);
            let side = normalize(cross(flow, eye - world));
            let wide = select(0.06 + 1.2 * along + 0.5 * sqrt(along), 1.5 + 7.0 * sqrt(along), engine);
            // Hung off the engine before it freezes.
            let thick = select(
                state[2].x * 0.7 * smoothstep(0.0, 0.06, along),
                state[2].z * 0.55 * smoothstep(0.02, 0.1, along),
                engine,
            );
            world += side * vertex.uv.x * wide;
            strength = thick * pow(1.0 - along, 1.4) * smoothstep(6.0, 30.0, distance(world, eye));
            life = ago * speed;
        }
        case CONE {
            let round = own.x * TAU;
            let back = own.y;
            let half = half_size();
            let q = normalize(transpose(turned) * way / half);
            let a = across(q);
            let b = cross(q, a);
            let rim = turned * ((a * cos(round) + b * sin(round)) * half);
            world = middle + rim * (0.75 + 0.85 * pow(back, 0.8))
                + way * half.z * (0.25 - 0.85 * back);
            strength = state[2].y * sin(3.14159 * pow(back, 0.6)) * (1.0 - back);
            life = back;
        }
        case STREAKS {
            let a = across(way);
            let b = cross(way, a);
            let round = own.x * TAU;
            let drive = state[2].w;
            let out_by = 7.0 + 60.0 * own.y * own.y;
            let rate = (0.5 + 1.6 * drive) * (0.6 + 0.8 * own.z);
            let t = fract(own.z * 7.3 + own.y * 3.1 + globals.time * rate);
            let ahead = mix(420.0, -60.0, t);
            let long = 6.0 + 90.0 * drive * drive * (0.5 + own.z);
            let at = eye + (a * cos(round) + b * sin(round)) * out_by
                + way * (ahead + vertex.uv.y * long);
            let side = normalize(cross(way, eye - at));
            world = at + side * vertex.uv.x * (0.03 + 0.05 * own.x);
            let quick = smoothstep(150.0, 2500.0, speed);
            strength = drive * quick * smoothstep(0.0, 0.25, t) * (1.0 - smoothstep(0.85, 1.0, t))
                * (0.3 + 0.7 * own.x);
            life = t;
        }
        case EMBERS {
            let heat = state[0].w;
            let half = half_size();
            let local_way = transpose(turned) * way;
            let q = normalize(local_way / half);
            let a = across(q);
            let b = cross(q, a);
            let round = own.x * TAU;
            let t = fract(own.y * 5.7 + own.z + globals.time * (1.1 + 1.7 * own.z));
            let wander = 0.9 + 0.35 * own.y + 0.5 * t * (own.z - 0.2);
            let rim = turned * ((a * cos(round) + b * sin(round)) * half) * wander;
            let long = (0.6 + 3.2 * own.z) * (0.4 + heat);
            let at = middle + rim - way * (2.0 + 80.0 * t * t + 24.0 * t)
                - way * vertex.uv.y * long;
            let side = normalize(cross(way, eye - at));
            world = at + side * vertex.uv.x * (0.06 + 0.14 * own.y);
            strength = heat * heat * step(own.z, heat) * smoothstep(0.0, 0.06, t) * pow(1.0 - t, 1.5)
                * smoothstep(8.0, 30.0, distance(world, eye));
            life = t;
        }
        default {
            // Thrown out along the ground from under the hull, rolling up as
            // it slows; off the sea, up and over.
            let sea = state[3].y > 1.5;
            let long = mix(1.1, 2.6, own.z);
            let t = fract(globals.time / long + own.x * 5.3 + own.y * 2.7);
            let half = half_size();
            let round = own.x * TAU;
            let heading = state[4].w;
            let rim_at = vec2(cos(round) * half.x, sin(round) * half.z) * (0.35 + 0.3 * own.y);
            let eased = 1.0 - pow(1.0 - t, 2.2);
            let out_by = normalize(rim_at) * (2.0 + (16.0 + 16.0 * own.y) * eased * (0.5 + 0.5 * state[3].x));
            let on = rim_at + out_by;
            let c = cos(heading);
            let s = sin(heading);
            let size = mix(1.4, 6.0 + 3.5 * own.y, eased);
            let lifted = size * 0.45 + select(5.0 * pow(t, 1.6) * own.z, 10.0 * own.z * t * (1.2 - t), sea);
            // Left behind as it goes.
            let left = vec3(way.x, 0.0, way.z) * min(speed * long, 70.0) * t;
            let at = state[4].xyz - left + vec3(c * on.x + s * on.y, lifted, -s * on.x + c * on.y);
            let spin = (own.z - 0.5) * 2.5 * t + own.x * 9.0;
            let corner = vec2(
                vertex.uv.x * cos(spin) - vertex.uv.y * sin(spin),
                vertex.uv.x * sin(spin) + vertex.uv.y * cos(spin),
            );
            world = at + (view.world_from_view[0].xyz * corner.x
                + view.world_from_view[1].xyz * corner.y) * size;
            let thick = select(select(0.4, 0.22, state[3].y > 0.5), 0.42, sea);
            strength = saturate(state[3].x * 1.3) * thick
                * smoothstep(0.0, 0.12, t) * pow(1.0 - t, 1.3)
                * smoothstep(4.0, 22.0, distance(at, eye));
            life = t;
        }
    }
    out.world = world;
    out.position = position_world_to_clip(world);
    out.own = vec3(strength, own.x + own.y * 3.7, life);
    return out;
}

// The sun's colour at the eye's exposure, and some sky, for what is white:
// never more than by day, however far the eye has opened at dusk or in a storm.
fn lit() -> vec3<f32> {
    let sun = state[5].yzw * view.exposure * 0.2;
    let most = 0.65 * (0.08 + 0.92 * state[3].z);
    let held = min(1.0, most / max(max(sun.r, max(sun.g, sun.b)), 1e-4));
    return sun * held + vec3(0.3, 0.34, 0.4) * (0.06 + 0.94 * state[3].z);
}

// How far it stands off what is drawn behind it, so it does not end in a cut.
fn clear_of(in: Drawn, metres: f32) -> f32 {
    let drawn = prepass_depth(in.position, 0u);
    if drawn <= 0.0 {
        return 1.0;
    }
    let behind = -depth_ndc_to_view_z(drawn) + depth_ndc_to_view_z(in.position.z);
    return smoothstep(0.0, metres, behind);
}

@fragment
fn fragment(in: Drawn) -> @location(0) vec4<f32> {
    let strength = in.own.x;
    if strength < 0.002 {
        discard;
    }
    switch u32(kind.x + 0.5) {
        case VAPOUR {
            let edge = 1.0 - in.uv.x * in.uv.x;
            let torn = 0.1 + 1.5 * smoothstep(0.25, 0.75, piled(vec3(in.uv.x * 1.6 + in.own.y * 9.0, in.own.z * 0.25, globals.time * 1.5)));
            let a = saturate(strength * edge * edge * torn);
            return vec4(lit() * a, a);
        }
        case CONE {
            let torn = piled(vec3(in.uv.x * 40.0, in.uv.y * 3.0 - globals.time * 4.0, globals.time * 2.0));
            let a = saturate(strength * smoothstep(0.25, 0.8, torn) * 0.75) * clear_of(in, 4.0);
            return vec4(lit() * a, a);
        }
        case STREAKS {
            let edge = 1.0 - abs(in.uv.x);
            let along = in.uv.y * 0.5 + 0.5;
            let line = edge * edge * along * (1.0 - smoothstep(0.92, 1.0, along));
            let colour = mix(vec3(0.25, 0.5, 1.4), vec3(1.3, 1.4, 1.6), along * along);
            return vec4(colour * line * strength * 0.9, 0.0);
        }
        case EMBERS {
            let edge = 1.0 - abs(in.uv.x);
            let line = edge * edge * (1.0 - abs(in.uv.y));
            let colour = mix(vec3(3.2, 1.7, 0.7), vec3(1.6, 0.3, 0.06), saturate(in.own.z * 1.6));
            return vec4(colour * line * strength * 1.8, 0.0);
        }
        default {
            let r = length(in.uv);
            if r >= 1.0 {
                discard;
            }
            let n = piled(vec3(in.uv * 2.6 + in.own.y * 13.0, in.own.z * 2.0 + in.own.y * 5.0));
            let fall = (1.0 - r * r) * (1.0 - r * r);
            let body = fall * smoothstep(0.28, 0.68, n + 0.22 * fall - 0.16 * in.own.z);
            let a = saturate(strength * body * 1.3) * clear_of(in, 5.0);
            let dirt = vec3(0.62, 0.54, 0.43);
            let white = vec3(0.95, 0.97, 1.0);
            let colour = select(dirt, white, state[3].y > 0.5) * (0.75 + 0.35 * n);
            return vec4(colour * lit() * a, a);
        }
    }
}
