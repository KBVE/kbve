// A jet's flame or puff (`jets.rs`). A flame is a volume marched along each
// line of sight: a turbulent, hot-cored plume in the jet's frame, drawn on a
// quad turned to the eye over its bounds and cut off by what is drawn in
// front of it, so it reads the same from every side. Cold gas (LuckyNumbers'
// ColdGas) is a blended cone widening off the nozzle and a cloud rolling out
// along it, lit by the sun. Both have a glow quad at the nozzle.
//
// The mesh is a unit tube along +z (radius one at the nozzle, z nought to
// one; uv is around and along), a quad at the nozzle (`uv_b.x` one) and the
// flame's quad (`uv_b.x` two). The jet's transform scales it to the nozzle's
// radius and the flame's full length.

import bevy_pbr::{
    render::mesh_functions,
    render::forward_io::{Vertex, VertexOutput, decompress_vertex},
    render::view_transformations::position_world_to_clip,
    render::mesh_view_bindings::{view, globals, lights},
    render::view_transformations::depth_ndc_to_view_z,
    prepass::utils::prepass_depth,
};

// A flame: hot core and the colour it cools to. Gas: its colour in `a`.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> tint_a: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> tint_b: vec4<f32>;
// A flame: intensity, rim softness, fall-off along it, tail radius.
// Gas: opacity, softness, how wide the cone opens, the cloud's size.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> shape: vec4<f32>;
// A flame: turbulence's scale, flow and strength, and the shock diamonds.
// Gas: the wisps' scale and speed.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> churn: vec4<f32>;
// A flame: the diamonds' strength, the glow's size and brightness, flicker.
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> glow: vec4<f32>;
// This jet's seed, and whether it is gas.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var<uniform> own: vec4<f32>;

// The thrust (nought to one, more with boost), its seed, how far a puff has
// got through its life, and whether it is gas; and how thin its air is.
var<private> state: vec4<f32>;
var<private> thin: f32;

// Read off its tag, as `jets.rs` packs it.
fn read_tag(instance: u32) {
    let tag = mesh_functions::get_tag(instance);
    state = vec4(
        f32(tag & 0xfffu) / 4095.0 * 2.5,
        own.x,
        f32((tag >> 12u) & 0x3ffu) / 1023.0,
        own.y,
    );
    thin = 1.0 - f32(tag >> 22u) / 1023.0;
}

// The radius a flame tails out to: drawn in by thick air, and let spread as
// it thins.
fn tail() -> f32 {
    return shape.w + 1.5 * thin * thin;
}

// 2D simplex noise: Ian McEwan, Stefan Gustavson, Ashima Arts (webgl-noise,
// MIT), as LuckyNumbers' Noise.hlsl has it.
fn mod289(x: vec3<f32>) -> vec3<f32> {
    return x - floor(x * (1.0 / 289.0)) * 289.0;
}

fn permute(x: vec3<f32>) -> vec3<f32> {
    return mod289(((x * 34.0) + 1.0) * x);
}

fn simplex(v: vec2<f32>) -> f32 {
    let c = vec4(0.211324865405187, 0.366025403784439, -0.577350269189626, 0.024390243902439);
    var i = floor(v + dot(v, c.yy));
    let x0 = v - i + dot(i, c.xx);
    let i1 = select(vec2(0.0, 1.0), vec2(1.0, 0.0), x0.x > x0.y);
    let x1 = x0 + c.xx - i1;
    let x2 = x0 + c.zz;
    i = i - floor(i * (1.0 / 289.0)) * 289.0;
    let p = permute(permute(i.y + vec3(0.0, i1.y, 1.0)) + i.x + vec3(0.0, i1.x, 1.0));
    var m = max(vec3(0.5) - vec3(dot(x0, x0), dot(x1, x1), dot(x2, x2)), vec3(0.0));
    m = m * m;
    m = m * m;
    let x = 2.0 * fract(p * c.www) - 1.0;
    let h = abs(x) - 0.5;
    let ox = floor(x + 0.5);
    let a0 = x - ox;
    m = m * (1.79284291400159 - 0.85373472095314 * (a0 * a0 + h * h));
    let g = vec3(a0.x * x0.x + h.x * x0.y, a0.yz * vec2(x1.x, x2.x) + h.yz * vec2(x1.y, x2.y));
    return 130.0 * dot(m, g);
}

fn gas() -> bool {
    return state.w > 0.5;
}

// How far a flame reaches, of its full length: a stub at idle, all of it at
// full thrust, longer with boost. A puff: fast off the nozzle, slowing as it
// spreads.
fn reach() -> f32 {
    if gas() {
        let a = saturate(state.z);
        return 0.15 + 0.85 * (1.0 - pow(1.0 - a, 3.0));
    }
    return 0.12 + 0.88 * pow(saturate(state.x), 0.8) + max(state.x - 1.0, 0.0);
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    read_tag(vertex_in.instance_index);
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let radius = length(world_from_local[0].xyz);
    let right = view.world_from_view[0].xyz;
    let up = view.world_from_view[1].xyz;
    let reach = reach();
    var out: VertexOutput;
    var world: vec3<f32>;
    var normal = view.world_from_view[2].xyz;
    if vertex.uv_b.x > 1.5 {
        // The flame's quad, over the sphere round it, at the sphere's near
        // side; from inside it, just ahead of the eye. Gas has none.
        let along = length(world_from_local[2].xyz);
        let centre = (world_from_local * vec4(0.0, 0.0, reach * 0.5, 1.0)).xyz;
        let wide = radius * bound();
        let ball = sqrt(pow(reach * along * 0.5, 2.0) + wide * wide);
        let to = centre - view.world_position;
        let far = length(to);
        var size = 0.0;
        if !gas() && far > ball * 1.02 {
            let ahead = to / far;
            let side = normalize(cross(ahead, up + right * 1e-3));
            let over = cross(side, ahead);
            let near = far - ball;
            size = near * ball / sqrt(far * far - ball * ball) * 1.05;
            world = view.world_position + ahead * near
                + (side * vertex.uv.x + over * vertex.uv.y) * size;
        } else if !gas() {
            let ahead = -view.world_from_view[2].xyz;
            world = view.world_position + ahead * 0.2 + (right * vertex.uv.x + up * vertex.uv.y) * 2.0;
        } else {
            world = centre;
        }
    } else if !gas() && vertex.uv_b.x < 0.5 {
        // A flame's tube draws nothing: its quad has it.
        world = (world_from_local * vec4(0.0, 0.0, 0.0, 1.0)).xyz;
    } else if vertex.uv_b.x > 0.5 {
        // Turned to the eye: the nozzle's glow, or the puff's cloud riding
        // its front and swelling as it goes.
        var centre: vec3<f32>;
        var size: f32;
        if gas() {
            centre = (world_from_local * vec4(0.0, 0.0, reach * 0.8, 1.0)).xyz;
            size = radius * shape.w * (0.35 + 0.65 * reach) * (0.6 + 0.4 * saturate(state.x));
        } else {
            centre = (world_from_local * vec4(0.0, 0.0, 0.02, 1.0)).xyz;
            size = radius * glow.y * (0.6 + 0.4 * saturate(state.x));
        }
        world = centre + (right * vertex.uv.x + up * vertex.uv.y) * size;
    } else {
        let t = vertex.position.z;
        var widen: f32;
        var slope: f32;
        if gas() {
            widen = mix(1.0, shape.z, t) * (0.7 + 0.3 * reach);
            slope = (shape.z - 1.0) / max(reach, 1e-3);
        } else {
            widen = mix(1.0, shape.w, t) * (1.0 + 0.15 * sin(t * 3.14159));
            slope = (shape.w - 1.0) / max(reach, 1e-3);
        }
        let local = vec3(vertex.position.xy * widen, t * reach);
        world = (world_from_local * vec4(local, 1.0)).xyz;
        normal = normalize(mesh_functions::mesh_normal_local_to_world(
            normalize(vec3(vertex.position.xy, -slope)),
            vertex_in.instance_index,
        ));
    }
    out.world_position = vec4(world, 1.0);
    out.position = position_world_to_clip(world);
    out.world_normal = normal;
    out.uv = vertex.uv;
    out.uv_b = vertex.uv_b;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    read_tag(in.instance_index);
    if gas() {
        return puff(in);
    }
    if in.uv_b.x > 1.5 {
        return plume(in);
    }
    return flame(in);
}

// How far out of its nozzle's radius a flame's bounds reach.
fn bound() -> f32 {
    return max(1.0, tail()) * 1.7;
}

// Value noise in three dimensions (Inigo Quilez's hash), nought to one.
fn hash(p: vec3<f32>) -> f32 {
    let q = fract(p * 0.3183099 + vec3(0.71, 0.113, 0.419)) * 17.0;
    return fract(q.x * q.y * q.z * (q.x + q.y + q.z));
}

fn noise(x: vec3<f32>) -> f32 {
    let i = floor(x);
    let f = fract(x);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(mix(hash(i), hash(i + vec3(1.0, 0.0, 0.0)), u.x),
            mix(hash(i + vec3(0.0, 1.0, 0.0)), hash(i + vec3(1.0, 1.0, 0.0)), u.x), u.y),
        mix(mix(hash(i + vec3(0.0, 0.0, 1.0)), hash(i + vec3(1.0, 0.0, 1.0)), u.x),
            mix(hash(i + vec3(0.0, 1.0, 1.0)), hash(i + vec3(1.0, 1.0, 1.0)), u.x), u.y),
        u.z,
    );
}

const STEPS: i32 = 16;

// The flame as a volume, in its nozzle's radii: a core hot to its axis and
// near the nozzle, cooling and spreading down its length, torn by noise
// flowing out along it, with shock diamonds standing in its core.
fn plume(in: VertexOutput) -> vec4<f32> {
    let m = mesh_functions::get_world_from_local(in.instance_index);
    let thrust = saturate(state.x);
    let boost = 1.0 + 0.5 * max(state.x - 1.0, 0.0);
    let seed = state.y;
    let time = globals.time + seed * 17.0;
    let reach = reach();
    let radius = length(m[0].xyz);
    let along_len = length(m[2].xyz);
    // Into the jet's frame: its columns are turned and scaled, not sheared.
    let origin = m[3].xyz;
    let eye = view.world_position;
    let dir = normalize(in.world_position.xyz - eye);
    let into = mat3x3(
        m[0].xyz / dot(m[0].xyz, m[0].xyz),
        m[1].xyz / dot(m[1].xyz, m[1].xyz),
        m[2].xyz / dot(m[2].xyz, m[2].xyz),
    );
    let o = (eye - origin) * into;
    let d = dir * into;
    // Where the line of sight is in the flame's cylinder.
    let wide = bound();
    let a = dot(d.xy, d.xy);
    let b = dot(o.xy, d.xy);
    let c = dot(o.xy, o.xy) - wide * wide;
    var t0 = 0.0;
    var t1 = 1.0e9;
    if a > 1e-8 {
        let h = b * b - a * c;
        if h <= 0.0 {
            return vec4(0.0);
        }
        let r = sqrt(h);
        t0 = (-b - r) / a;
        t1 = (-b + r) / a;
    } else if c > 0.0 {
        return vec4(0.0);
    }
    if abs(d.z) > 1e-8 {
        let za = (0.0 - o.z) / d.z;
        let zb = (reach - o.z) / d.z;
        t0 = max(t0, min(za, zb));
        t1 = min(t1, max(za, zb));
    } else if o.z < 0.0 || o.z > reach {
        return vec4(0.0);
    }
    t0 = max(t0, 0.0);
    // Cut off by what is drawn in front.
    let drawn = prepass_depth(in.position, 0u);
    if drawn > 0.0 {
        let ahead = -normalize(view.world_from_view[2].xyz);
        t1 = min(t1, -depth_ndc_to_view_z(drawn) / max(dot(dir, ahead), 1e-4));
    }
    if t1 <= t0 {
        return vec4(0.0);
    }
    let pace = (t1 - t0) / f32(STEPS);
    // Each pixel starts its steps a different way in: banding into grain.
    let jitter = fract(52.9829189 * fract(dot(in.position.xy, vec2(0.06711056, 0.00583715))));
    let flicker = 1.0 - glow.w * (0.5 + 0.5 * simplex(vec2(time * 23.0, seed * 7.0)));
    let stretch = along_len / radius;
    var light = vec3(0.0);
    for (var i = 0; i < STEPS; i++) {
        let p = o + d * (t0 + (f32(i) + jitter) * pace);
        let along = saturate(p.z / max(reach, 1e-3));
        let girth = mix(1.0, tail(), along) * (1.0 + 0.15 * sin(along * 3.14159));
        let q = vec3(p.xy, p.z * stretch) * churn.x * 0.35;
        let flow = vec3(seed * 9.0, seed * 5.0, -time * churn.y);
        let r0 = length(p.xy) / girth;
        if r0 > 1.6 {
            continue;
        }
        let n = noise(q + flow);
        let r = r0 * (1.0 + churn.z * (n - 0.5) * (0.4 + 1.6 * along));
        let fade = pow(1.0 - along, shape.z + 0.8 * thin) * smoothstep(0.0, 0.03, along);
        let body = exp(-r * r * shape.y) * fade * (0.45 + 1.1 * n);
        let core = exp(-r * r * shape.y * 5.0) * saturate(1.0 - along * 2.2);
        let heat = saturate(core * (0.6 + 0.4 * thrust) * boost);
        let bands = 0.5 + 0.5 * cos(along * churn.w * 6.28318);
        let diamonds = 1.0 + glow.x * thrust * thrust * (1.0 - thin) * pow(bands, 6.0) * core * 2.0
            * step(0.001, churn.w);
        let colour = mix(tint_b.rgb * (1.0 - 0.5 * along), tint_a.rgb, heat);
        light += colour * (body + core * 1.5) * diamonds * pace / radius;
    }
    let out = light * shape.x * flicker * boost * thrust * (0.7 + 0.6 * thrust) * (1.0 - 0.3 * thin);
    return vec4(max(out, vec3(0.0)), 0.0);
}

// The glow on a flame's nozzle, turned to the eye.
fn flame(in: VertexOutput) -> vec4<f32> {
    let thrust = saturate(state.x);
    let time = globals.time + state.y * 17.0;
    let flicker = 1.0 - glow.w * (0.5 + 0.5 * simplex(vec2(time * 23.0, state.y * 7.0)));
    let boost = 1.0 + 0.5 * max(state.x - 1.0, 0.0);
    let r2 = dot(in.uv, in.uv);
    let g = exp(-r2 * 5.0) * saturate(1.0 - r2);
    let color = mix(tint_b.rgb, tint_a.rgb, saturate(g * 1.5)) * g * glow.z * thrust;
    // Bevy adds under the premultiplied blend: light with no cover, so alpha
    // nought.
    return vec4(max(color * shape.x * flicker * boost, vec3(0.0)), 0.0);
}

fn puff(in: VertexOutput) -> vec4<f32> {
    let age = saturate(state.z);
    let seed = state.y;
    // In fast, then thinning away.
    let life = smoothstep(0.0, 0.08, age) * pow(1.0 - age, 1.6);
    let time = globals.time * churn.y + seed * 13.0;
    var a: f32;
    if in.uv_b.x > 0.5 {
        let r2 = dot(in.uv, in.uv);
        let st = in.uv * churn.x + vec2(seed * 5.0, -time);
        let wisps = 0.65 + 0.35 * (simplex(st) * 0.6 + simplex(st * 2.1 + 3.3) * 0.4);
        a = saturate(exp(-r2 * 3.0) * saturate(1.0 - r2) * wisps * 1.3);
    } else {
        let along = in.uv.y;
        let n = normalize(in.world_normal);
        let eye = normalize(view.world_position - in.world_position.xyz);
        let body = pow(saturate(abs(dot(n, eye))), shape.y);
        let fade = pow(saturate(1.0 - along), 1.3);
        let around = in.uv.x * 6.28318;
        let st = vec2(cos(around) * 1.3 + seed * 2.0, along * churn.x * 2.0 - time * 2.0);
        let wisps = 0.6 + 0.4 * (simplex(st) * 0.6 + simplex(st * 2.3 + 7.1) * 0.4);
        a = body * fade * wisps;
    }
    a = a * shape.x * life * saturate(state.x);
    // Lit as the scene is: the sun's colour at the eye's exposure, and some
    // sky.
    var sun = vec3(1.0);
    if lights.n_directional_lights > 0u {
        sun = lights.directional_lights[0].color.rgb * view.exposure;
    }
    let light = sun * 0.55 + vec3(0.55, 0.58, 0.65) * 0.45;
    return vec4(tint_a.rgb * light * a, a);
}
