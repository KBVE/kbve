// What is blown up (`explosion.rs`): one mesh of cards an explosion, each
// thrown out and turned to the eye here, from when it began (the instance's
// `MeshTag`, seconds of the wrapped clock as an f32's bits) and how big it
// is (its scale).
//
// A card's `position` is the way it is thrown, of the explosion's size; `uv`
// its corner; `uv_b` its own number, nought to one, and its kind.

import bevy_pbr::{
    render::mesh_functions,
    render::forward_io::{Vertex, VertexOutput, decompress_vertex},
    render::view_transformations::position_world_to_clip,
    render::mesh_view_bindings::{view, globals, lights},
};

// Seconds it lasts, how hot it starts, and how dense its smoke is.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: vec4<f32>;

const HOUR: f32 = 3600.0;
const SPARK: f32 = 0.5;
const FLASH: f32 = 1.5;
const FLASHES: f32 = 0.22;
const SPARKS_FOR: f32 = 1.1;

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

fn billow(x: vec3<f32>) -> f32 {
    return noise(x) * 0.55 + noise(x * 2.1 + vec3(3.7)) * 0.3 + noise(x * 4.3 + vec3(9.1)) * 0.15;
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let placed = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var since = globals.time - bitcast<f32>(mesh_functions::get_tag(vertex_in.instance_index));
    if since < -1.0 {
        since += HOUR;
    }
    since = max(since, 0.0);
    let centre = placed[3].xyz;
    let size = length(placed[0].xyz);
    let way = (placed * vec4(vertex.position, 0.0)).xyz;
    let own = vertex.uv_b.x;
    let kind = vertex.uv_b.y;
    let right = view.world_from_view[0].xyz;
    let up = view.world_from_view[1].xyz;
    var at = centre;
    var lasts = look.x;
    if kind > FLASH {
        lasts = FLASHES;
        at += (right * vertex.uv.x + up * vertex.uv.y) * size * (1.4 + 4.0 * since);
    } else if kind > SPARK {
        lasts = SPARKS_FOR * (0.5 + 0.5 * own);
        let spent = exp(-2.2 * since);
        let vel = way * 6.0 * spent - vec3(0.0, 9.8 * since, 0.0);
        at += way * (6.0 / 2.2) * (1.0 - spent) - vec3(0.0, 4.9 * since * since, 0.0);
        let ahead = normalize(vel + vec3(0.0, 1e-3, 0.0));
        let side = normalize(cross(ahead, view.world_position - at) + vec3(1e-4, 0.0, 0.0));
        let thin = size * 0.022 * saturate(1.0 - since / lasts);
        at += ahead * vertex.uv.y * length(vel) * 0.05 + side * vertex.uv.x * thin;
    } else {
        lasts = look.x * (0.6 + 0.4 * own);
        let out = 1.0 - exp(-5.0 * since);
        let rise = size * 0.3 * since * (0.5 + own);
        let turn = (own - 0.5) * (4.0 + since * 1.6);
        let spun = vec2(
            vertex.uv.x * cos(turn) - vertex.uv.y * sin(turn),
            vertex.uv.x * sin(turn) + vertex.uv.y * cos(turn),
        );
        at += way * out + vec3(0.0, rise, 0.0)
            + (right * spun.x + up * spun.y) * size * (0.22 + 0.4 * out + 0.16 * since) * (0.7 + 0.6 * own);
    }
    let t = since / lasts;
    // Spent, it is a point: nothing is drawn of it.
    if t >= 1.0 {
        at = centre;
    }
    var out: VertexOutput;
    out.world_position = vec4(at, 1.0);
    out.position = position_world_to_clip(at);
    out.world_normal = vec3(t, since, 0.0);
    out.uv = vertex.uv;
    out.uv_b = vertex.uv_b;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

// What something this hot glows, nought cold to one white.
fn glowing(heat: f32) -> vec3<f32> {
    let h = saturate(heat);
    return vec3(2.6, 0.5, 0.07) * smoothstep(0.08, 0.5, h)
        + vec3(4.5, 1.9, 0.35) * smoothstep(0.4, 0.8, h)
        + vec3(5.0, 4.5, 3.2) * smoothstep(0.75, 1.0, h);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let t = in.world_normal.x;
    let since = in.world_normal.y;
    let own = in.uv_b.x;
    let r2 = dot(in.uv, in.uv);
    if t >= 1.0 {
        return vec4(0.0);
    }
    if in.uv_b.y > FLASH {
        let g = exp(-r2 * 6.0) * saturate(1.0 - r2) * (1.0 - t) * (1.0 - t);
        return vec4(vec3(22.0, 16.0, 10.0) * g, 0.0);
    }
    if in.uv_b.y > SPARK {
        let g = (1.0 - abs(in.uv.x)) * (0.5 + 0.5 * in.uv.y);
        return vec4(glowing(1.0 - t * 0.7) * g * 1.6, 0.0);
    }
    let seed = own * 37.0;
    let wisps = billow(vec3(in.uv * 1.7 + vec2(seed, seed * 0.7), since * 0.9 + seed));
    let r = sqrt(r2) + (wisps - 0.5) * 0.75;
    let body = smoothstep(0.95, 0.35, r) * saturate((1.0 - r2) * 4.0);
    let heat = look.y * (1.0 - t * 2.3) + (wisps - 0.45) * 1.1 - r * 0.25;
    let cover = body * look.z * (1.0 - smoothstep(0.35, 1.0, t)) * smoothstep(0.0, 0.02, t);
    var sun = vec3(0.6);
    if lights.n_directional_lights > 0u {
        sun = lights.directional_lights[0].color.rgb * view.exposure;
    }
    let lit = 0.35 + 0.65 * saturate(0.5 + in.uv.y * 0.4 + (wisps - 0.5));
    let soot = vec3(0.10, 0.093, 0.088) * (sun * 0.5 + vec3(0.02)) * lit;
    let fire = glowing(heat) * step(0.01, look.y) * (1.0 - smoothstep(0.25, 0.6, t));
    return vec4(soot * cover + fire * cover, cover);
}
