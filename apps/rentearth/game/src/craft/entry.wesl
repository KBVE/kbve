// The air burning round a ship coming in from space (`entry.rs`): a volume
// marched along each line of sight, in metres about the hull's middle. A shock
// stands off the side it falls toward and wraps the hull, and what it heats
// streams back past it, torn into tongues, cooling from white through orange
// to violet. Drawn on a quad over its bounds and cut off by what is in front.

import bevy_pbr::{
    render::mesh_functions,
    render::forward_io::{Vertex, decompress_vertex},
    render::view_transformations::{position_world_to_clip, depth_ndc_to_view_z},
    render::mesh_view_bindings::{view, globals},
    prepass::utils::prepass_depth,
};

// As `air.wesl` has them.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> kind: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<storage> state: array<vec4<f32>>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var noise: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var noise_sampler: sampler;

const STEPS: i32 = 18;
// Of the hull's half length: how far ahead of its middle and behind it the
// fire reaches, and how wide.
const AHEAD: f32 = 0.95;
const BEHIND: f32 = 2.1;
const WIDE: f32 = 1.35;

struct Drawn {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) instance: u32,
};

fn noisy(p: vec3<f32>) -> f32 {
    return textureSampleLevel(noise, noise_sampler, p / 32.0, 0.0).r;
}

@vertex
fn vertex(vertex_in: Vertex) -> Drawn {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let hull = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let size = kind.w;
    let way = state[0].xyz;
    let centre = hull[3].xyz + way * size * (AHEAD - BEHIND) * 0.5;
    let ball = size * length(vec2((AHEAD + BEHIND) * 0.5, WIDE));
    let to = centre - view.world_position;
    let far = length(to);
    let up = view.world_from_view[1].xyz;
    let right = view.world_from_view[0].xyz;
    var world: vec3<f32>;
    if far > ball * 1.02 {
        let ahead = to / far;
        let side = normalize(cross(ahead, up + right * 1e-3));
        let over = cross(side, ahead);
        let near = far - ball;
        let half = near * ball / sqrt(far * far - ball * ball) * 1.05;
        world = view.world_position + ahead * near
            + (side * vertex.uv.x + over * vertex.uv.y) * half;
    } else {
        world = view.world_position - view.world_from_view[2].xyz * 0.2
            + (right * vertex.uv.x + up * vertex.uv.y) * 2.0;
    }
    var out: Drawn;
    out.world = world;
    out.position = position_world_to_clip(world);
    out.instance = vertex_in.instance_index;
    return out;
}

@fragment
fn fragment(in: Drawn) -> @location(0) vec4<f32> {
    let hull = mesh_functions::get_world_from_local(in.instance);
    let into = transpose(mat3x3(hull[0].xyz, hull[1].xyz, hull[2].xyz));
    let size = kind.w;
    let heat = state[0].w;
    let way = into * state[0].xyz;
    let half = kind.yzw * 1.04;
    let eye = view.world_position;
    let dir = normalize(in.world - eye);
    let o = into * (eye - hull[3].xyz);
    let d = into * dir;

    // Where the line of sight is in the cylinder round it.
    let od = dot(o, way);
    let dd = dot(d, way);
    let op = o - way * od;
    let dp = d - way * dd;
    let a = dot(dp, dp);
    let b = dot(op, dp);
    let c = dot(op, op) - size * size * WIDE * WIDE;
    var t0 = 0.0;
    var t1 = 1.0e9;
    if a > 1e-6 {
        let h = b * b - a * c;
        if h <= 0.0 {
            discard;
        }
        t0 = (-b - sqrt(h)) / a;
        t1 = (-b + sqrt(h)) / a;
    } else if c > 0.0 {
        discard;
    }
    if abs(dd) > 1e-6 {
        let x = (size * AHEAD - od) / dd;
        let y = (-size * BEHIND - od) / dd;
        t0 = max(t0, min(x, y));
        t1 = min(t1, max(x, y));
    } else if od > size * AHEAD || od < -size * BEHIND {
        discard;
    }
    t0 = max(t0, 4.0);
    let drawn = prepass_depth(in.position, 0u);
    if drawn > 0.0 {
        let ahead = -normalize(view.world_from_view[2].xyz);
        t1 = min(t1, -depth_ndc_to_view_z(drawn) / max(dot(dir, ahead), 1e-4));
    }
    if t1 <= t0 {
        discard;
    }

    let pace = (t1 - t0) / f32(STEPS);
    let grain = fract(52.9829189 * fract(dot(in.position.xy, vec2(0.06711056, 0.00583715)))
        + f32(globals.frame_count % 64u) * 0.618034);
    // The way it goes, where the hull is made round.
    let front = normalize(way / half);
    var light = vec3(0.0);
    for (var i = 0; i < STEPS; i++) {
        let p = o + d * (t0 + (f32(i) + grain) * pace);
        let q = p / half;
        let off = length(q);
        let along = dot(p, way);
        // Metres off the hull, near enough.
        let clear = (off - 1.0) * off / max(length(q / half), 1e-4);
        let facing = dot(q / max(off, 1e-3), front);
        let flank = length(q - front * dot(q, front));

        // The shock, and the hot air between it and the hull.
        let stands = 1.6 + 1.4 * (1.0 - heat);
        let shell = exp(-pow((clear - stands) / 1.1, 2.0)) * smoothstep(-0.35, 0.8, facing);
        let hot = exp(-max(clear, 0.0) / 1.6) * smoothstep(-0.2, 0.9, facing) * step(-0.8, clear);
        // What streams back off its edges.
        let trails = max(-along, 0.0);
        let spread = 0.95 + 0.012 * trails;
        let sheet = exp(-pow((flank - spread) / (0.2 + 0.008 * trails), 2.0))
            * smoothstep(0.35, -0.25, facing)
            * exp(-trails / (size * (0.25 + 0.45 * heat)));
        if shell + hot + sheet < 0.01 {
            continue;
        }
        let across = p - way * along;
        let flow = way * (along * 0.045 + globals.time * 5.5);
        let broad = noisy(across * 0.3 + flow * 3.0);
        let fine = noisy(across * 0.9 + flow * 7.0 + 11.3);
        let torn = broad * 0.65 + fine * 0.35;
        let tongues = smoothstep(0.38, 0.8, torn);

        let white = mix(vec3(2.6, 1.0, 0.3), vec3(3.4, 2.5, 1.9), heat);
        let orange = vec3(2.0, 0.55, 0.12);
        let violet = mix(vec3(1.3, 0.28, 0.1), vec3(1.0, 0.32, 0.75), heat);
        let cooled = saturate(trails / (size * 0.9));
        light += (white * shell * (0.6 + 0.6 * torn) * 0.055
            + orange * hot * (0.4 + 0.9 * torn) * 0.06
            + mix(orange, violet, cooled) * sheet * tongues * 0.085) * pace;
    }
    let build = heat * (0.35 + 0.65 * heat);
    let out = light * build;
    // Bright, not blank: the ship and what is ahead stay readable through it.
    return vec4(out / (1.0 + 0.16 * max(out.r, max(out.g, out.b))), 0.0);
}
