// The air over a main's flame (`jets.rs`), bent by its heat: what is drawn
// behind it, read a little aside. Drawn on a quad over the flame and the hot
// air past its end, in the jet's frame (z along it, scaled to its nozzle and
// length).

import bevy_pbr::{
    render::mesh_functions,
    render::forward_io::{Vertex, decompress_vertex},
    render::view_transformations::position_world_to_clip,
    render::mesh_view_bindings::{view, globals, view_transmission_texture, view_transmission_sampler},
    prepass::utils::prepass_depth,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> own: vec4<f32>;

struct Drawn {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // How far it bends what is seen, as a share of the screen's height.
    @location(1) bend: f32,
};

@vertex
fn vertex(vertex_in: Vertex) -> Drawn {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let corner = vertex.position.xy;
    let jet = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let tag = mesh_functions::get_tag(vertex_in.instance_index);
    let burn = saturate(f32(tag & 0xfffu) / 4095.0 * 2.5);
    let air = f32(tag >> 22u) / 1023.0;
    let radius = length(jet[0].xyz);
    let long = length(jet[2].xyz) * (0.5 + 0.9 * burn);
    let axis = normalize(jet[2].xyz);
    let middle = jet[3].xyz + axis * long * 0.5;
    let to = view.world_position - middle;
    let far = length(to);
    let eye = to / far;
    let side = normalize(cross(axis, eye) + view.world_from_view[0].xyz * 1e-3);
    let over = cross(eye, side);
    let wide = radius * 2.4;
    let tall = wide + long * 0.5 * length(cross(axis, eye));
    let world = middle + side * corner.x * wide + over * corner.y * tall;
    var out: Drawn;
    out.position = position_world_to_clip(world);
    out.uv = corner;
    out.bend = burn * air * 0.16 / max(far, 1.0) * view.clip_from_view[1][1];
    return out;
}

fn wave(p: vec2<f32>, t: f32) -> vec2<f32> {
    return vec2(
        sin(p.y * 9.0 - t * 15.0 + sin(p.x * 5.0 + t * 4.0) * 1.5)
            + 0.6 * sin(p.y * 21.0 - t * 27.0 + p.x * 11.0),
        cos(p.x * 8.0 + t * 6.0 + p.y * 4.0) * 0.6,
    );
}

@fragment
fn fragment(in: Drawn) -> @location(0) vec4<f32> {
    let r = length(in.uv);
    if r >= 1.0 {
        discard;
    }
    let fall = (1.0 - r) * (1.0 - r);
    let here = (in.position.xy - view.viewport.xy) / view.viewport.zw;
    let turned = wave(in.uv + own.x, globals.time) * in.bend * fall;
    let shift = vec2(turned.x * view.viewport.w / view.viewport.z, turned.y);
    let drawn = vec4(in.position.xy + shift * view.viewport.zw, in.position.zw);
    // What stands in front of the heat is not seen through it.
    let at = select(here + shift, here, prepass_depth(drawn, 0u) > in.position.z);
    return vec4(textureSampleLevel(view_transmission_texture, view_transmission_sampler, at, 0.0).rgb, 1.0);
}
