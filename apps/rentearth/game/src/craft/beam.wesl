// A drone's shot, its sparks and its laser (`drone.rs`), added over the scene:
// a hot core where the surface faces the eye, its tint at the rim. A beam's
// uv.y runs from the muzzle to the mark.

import bevy_pbr::{
    render::forward_io::VertexOutput,
    render::mesh_view_bindings::{view, globals},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> hot: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> tint: vec4<f32>;
// How tight the core, how tight the sheath, how deep the ripple running
// down it, and whether it is a spark.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> shape: vec4<f32>;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let n = normalize(in.world_normal);
    let eye = normalize(view.world_position - in.world_position.xyz);
    let facing = saturate(dot(n, eye));
    var body = 1.0;
    if shape.w < 0.5 {
        let along = in.uv.y;
        let ends = smoothstep(0.0, 0.03, along) * smoothstep(0.0, 0.1, 1.0 - along);
        let ripple = sin(dot(in.world_position.xyz, vec3(9.1, 7.3, 8.7)) - globals.time * 70.0);
        body = ends * (1.0 + shape.z * ripple);
    }
    let color = hot.rgb * pow(facing, shape.x) + tint.rgb * pow(facing, shape.y);
    // Bevy adds under the premultiplied blend: light with no cover, so alpha
    // nought.
    return vec4(max(color * body, vec3(0.0)), 0.0);
}
