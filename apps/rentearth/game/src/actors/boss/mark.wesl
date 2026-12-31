// What a boss is about to strike, drawn on the floor (`boss::fx::MarkMaterial`)
// over a square: a disc that fills until it bursts, or a ring running out.

import bevy_pbr::{
    render::forward_io::VertexOutput,
    render::mesh_view_bindings::globals,
};

// Its colour, and how bright.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> tint: vec4<f32>;
// When it began (the globals' time), seconds it takes, nought for a disc or
// one for a ring, and metres from its middle to its edge.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> state: vec4<f32>;

const TAU: f32 = 6.2831853;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.uv * 2.0 - 1.0;
    let r = length(p);
    if r > 1.0 {
        discard;
    }
    let time = globals.time;
    let on = saturate((time - state.x) / max(state.y, 1e-3));
    let wide = max(state.w, 1e-3);
    // Metres in from its edge, and a pixel's worth of them.
    let metres = (1.0 - r) * wide;
    let turn = atan2(p.y, p.x) / TAU;
    var light = 0.0;
    if state.z < 0.5 {
        let rim = 1.0 - smoothstep(0.05, 0.14, metres);
        let ticks = step(0.5, fract(turn * floor(wide * 8.0) + time * 0.6))
            * (1.0 - smoothstep(0.02, 0.05, abs(metres - 0.28) - 0.06));
        let within = 1.0 - smoothstep(-0.01, 0.01, r - on);
        let front = exp(-pow((r - on) * wide * 6.0, 2.0));
        let scan = 0.75 + 0.25 * sin(r * wide * 18.0 - time * 14.0);
        // Its last moments beat.
        let beat = 1.0 + 1.2 * smoothstep(0.72, 0.78, on) * (0.5 + 0.5 * sin(time * 40.0));
        light = (rim * 1.4 + ticks * 0.7 + within * 0.28 * scan + front * 0.9) * beat + 0.05;
    } else {
        let off = (r - on) * wide;
        let front = exp(-off * off * 14.0);
        let wake = exp(off * 1.3) * step(off, 0.0);
        let teeth = 0.55 + 0.45 * step(0.35, fract(turn * floor(wide * 6.0)));
        light = (front * 2.2 + wake * 0.5 * teeth) * (1.0 - smoothstep(0.94, 1.0, on));
    }
    return vec4(max(tint.rgb * tint.w * light, vec3(0.0)), 0.0);
}
