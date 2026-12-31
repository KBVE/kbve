// A rock of Meridian's drift (`asteroids.rs`): the mesh carries its shape and
// how deep in a hollow it lies, and this the grain of its face, as fine as a
// pixel shows.

import bevy_pbr::{
    render::forward_io::VertexOutput,
    render::mesh_functions,
    render::mesh_view_bindings::view,
};

// As `backdrop.wesl` is told.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> told: array<vec4<f32>, 4>;

const PI: f32 = 3.14159265;

fn dice(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

// Smooth noise about nought, and in xyz how it slopes.
fn sloped(p: vec3<f32>) -> vec4<f32> {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let a = dice(i);
    let b = dice(i + vec3(1.0, 0.0, 0.0));
    let c = dice(i + vec3(0.0, 1.0, 0.0));
    let d = dice(i + vec3(1.0, 1.0, 0.0));
    let e = dice(i + vec3(0.0, 0.0, 1.0));
    let g = dice(i + vec3(1.0, 0.0, 1.0));
    let h = dice(i + vec3(0.0, 1.0, 1.0));
    let k = dice(i + vec3(1.0, 1.0, 1.0));
    let k1 = b - a;
    let k2 = c - a;
    let k3 = e - a;
    let k4 = a - b - c + d;
    let k5 = a - c - e + h;
    let k6 = a - b - e + g;
    let k7 = -a + b + c - d + e - g - h + k;
    let value = a + k1 * u.x + k2 * u.y + k3 * u.z + k4 * u.x * u.y + k5 * u.y * u.z
        + k6 * u.z * u.x + k7 * u.x * u.y * u.z;
    let slope = du * vec3(
        k1 + k4 * u.y + k6 * u.z + k7 * u.y * u.z,
        k2 + k5 * u.z + k4 * u.x + k7 * u.z * u.x,
        k3 + k6 * u.x + k5 * u.y + k7 * u.x * u.y,
    );
    return vec4(slope, value - 0.5);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let world_from_local = mesh_functions::get_world_from_local(in.instance_index);
    let scale = length(world_from_local[0].xyz);
    let turn = mat3x3(world_from_local[0].xyz, world_from_local[1].xyz, world_from_local[2].xyz) * (1.0 / scale);
    let p = transpose(turn) * (in.world_position.xyz - world_from_local[3].xyz) / scale;
    let foot = length(fwidth(p));
    let smooth_n = normalize(in.world_normal);
    var slope = vec3(0.0);
    var tone = 0.0;
    var freq = 5.0;
    var amp = 1.0;
    for (var n = 0; n < 8; n++) {
        let shown = 1.0 - smoothstep(0.2, 0.6, foot * freq);
        if shown <= 0.0 {
            break;
        }
        let grain = sloped(p * freq + f32(n) * 17.3);
        slope += grain.xyz * amp * shown;
        tone += grain.w * amp * shown;
        freq *= 2.13;
        amp *= 0.85;
    }
    let local_n = transpose(turn) * smooth_n;
    slope -= local_n * dot(slope, local_n);
    let n = normalize(turn * (local_n - slope * 0.3));
    let hue = 0.5 + 0.5 * sin(scale * 0.71);
    var albedo = mix(vec3(0.085, 0.08, 0.078), vec3(0.15, 0.115, 0.085), hue);
    albedo *= clamp(1.0 + tone * 0.55, 0.35, 1.9);
    let hollow = in.color.r;
    let toward = told[0].xyz;
    let sunlit = max(dot(n, toward), 0.0) * smoothstep(-0.08, 0.12, dot(smooth_n, toward)) * mix(0.55, 1.0, hollow);
    let lux = told[2].w * told[2].y / PI * view.exposure;
    // The stars' light, and what the rest of the drift throws back.
    let dim = (0.004 + 0.006 * saturate(dot(n, -toward) * 0.5 + 0.5)) * hollow;
    return vec4(albedo * (sunlit * lux + dim * vec3(0.8, 0.9, 1.1)), 1.0);
}
