// The gas a gate lets go as its seal breaks or is made (`scene::gate`): a
// sheet before each of its faces, blown out from the seam and pooling along
// the sill, thinning as it goes. Lit as the scene is.

import bevy_pbr::{
    render::forward_io::VertexOutput,
    render::mesh_view_bindings::{view, globals, lights},
};

// When it was let go (the globals' time), how long it lasts, how thick it
// is, and this gate's seed.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> state: vec4<f32>;

// 2D simplex noise: Ian McEwan, Stefan Gustavson, Ashima Arts (webgl-noise,
// MIT).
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

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let age = (globals.time - state.x) / max(state.y, 1e-3);
    if age < 0.0 || age > 1.0 {
        discard;
    }
    // Across from the seam (nought) to either edge (one), and up from the sill.
    let across = (in.uv.x - 0.5) * 2.0;
    let up = 1.0 - in.uv.y;
    let seed = state.w;
    let t = age * state.y;

    // Out of the seam, wider as it goes; and sinking to pool along the sill.
    let reach = 0.05 + 0.55 * pow(age, 0.6);
    let jet = exp(-pow(across / reach, 2.0)) * (1.0 - 0.6 * up * age);
    let pool = exp(-up * (2.5 + 7.0 * age)) * smoothstep(0.0, 0.35, age);

    // Each side its own, or the two are one another's mirror; run together
    // over the seam.
    let flow = vec2(abs(across) * 5.0 - t * 2.4 + seed * 7.0, up * 3.5 + t * 0.7);
    let left = simplex(flow) * 0.6 + simplex(flow * 2.3 + 4.1) * 0.4;
    let right = simplex(flow + 13.7) * 0.6 + simplex(flow * 2.3 + 17.8) * 0.4;
    let wisps = 0.55 + 0.45 * mix(left, right, smoothstep(-0.12, 0.12, across));
    let life = smoothstep(0.0, 0.05, age) * pow(1.0 - age, 1.6);
    let rim = smoothstep(0.0, 0.06, in.uv.x) * smoothstep(0.0, 0.06, 1.0 - in.uv.x)
        * smoothstep(0.0, 0.1, in.uv.y);
    let a = saturate((jet + pool * 0.8) * wisps * life * rim * state.z);

    var sun = vec3(1.0);
    if lights.n_directional_lights > 0u {
        sun = lights.directional_lights[0].color.rgb * view.exposure;
    }
    let light = sun * 0.55 + vec3(0.55, 0.58, 0.65) * 0.45;
    return vec4(vec3(0.86, 0.9, 0.95) * light * a, a);
}
