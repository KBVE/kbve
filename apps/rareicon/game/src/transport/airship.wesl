// The airship shown again in the water under it: a layer of its underside,
// rendered turned over so it is already the way up the water shows it, laid on
// the surface as far down the screen as the ship flies up it, cut to the water
// and pulled about by it. Built from
// `world/reflect.wesl`, which does the same for a figure standing at the edge;
// unlike a figure's, this one is not squashed, because a ship this high is
// most of the way across the pond from what it is mirrored about. The view's
// constants are put in front of this; see `iso::shader_constants`.

import bevy_pbr::{
    render::mesh_functions,
    render::mesh_view_bindings::globals,
    render::view_transformations::position_world_to_clip,
};

struct Material {
    // Which part of the sheet: origin in xy, size in zw, in texture coordinates.
    cell: vec4<f32>,

    // Where that part lies on the water, in art pixels from the foot: across in x,
    // down the screen in y; and its size in zw.
    shape: vec4<f32>,

    // xy: the water mask's lower left corner, in world. z: one world pixel in its
    // texture coordinates. w: how strongly the reflection is drawn at all.
    pond: vec4<f32>,

    // x: the furthest the surface pulls a row sideways, in art pixels. y: how
    // fast. z: art pixels down at which the pull is all of x, so the hull and the
    // wings over it ripple as one. w: how much of the water's own colour it takes.
    sway: vec4<f32>,

    // x: the layer's place over the hull.
    rank: vec4<f32>,

    // The chunk this piece draws in, in world: min in xy, max in zw. Its mask runs
    // over into the neighbours', which draw there themselves.
    core: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: Material;

@group(constants::MATERIAL_BIND_GROUP) @binding(4) var sheet: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var sheet_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var mask: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var mask_sampler: sampler;

const WATER: vec3<f32> = vec3<f32>(0.220, 0.520, 0.560);
const RANK_DEPTH: f32 = 0.001;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(2) uv: vec2<f32>,
};

// `position` is the unit square: x across, y down from the edge nearest the
// foot.
@vertex
fn vertex(
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
) -> VertexOutput {
    var out: VertexOutput;
    out.uv = position.xy;
    let foot = mesh_functions::get_world_from_local(instance_index)[3].xyz;
    let line = foot + UPWARD * (-foot.y / UPWARD.y);
    let at = material.shape.xy + position.xy * material.shape.zw;
    let placed = line
        + ACROSS * (at.x / ISO_K)
        + TOWARD * (at.y / (ISO_K * ISO_SQUASH))
        + vec3<f32>(0.0, 0.02, 0.0)
        + BACK * (material.rank.x * RANK_DEPTH);
    out.world_position = vec4<f32>(placed.x * ISO_TILE, -placed.z * ISO_TILE, 0.0, 1.0);
    out.position = position_world_to_clip(placed);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = floor(in.world_position.xy);
    if p.x < material.core.x || p.y < material.core.y || p.x >= material.core.z || p.y >= material.core.w {
        discard;
    }

    // As `reflect.wesl` reads it, flipped in y, and with explicit levels for
    // the same WebGPU validation reason given there.
    let uv = vec2<f32>(
        (p.x - material.pond.x) * material.pond.z,
        1.0 - (p.y - material.pond.y) * material.pond.z,
    );
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 {
        discard;
    }
    let here = textureSampleLevel(mask, mask_sampler, uv, 0.0);
    if here.a < 0.5 || here.b < 0.5 {
        discard;
    }

    let far = (material.shape.y + in.uv.y * material.shape.w) / material.sway.z;
    let pull = sin(p.y * 0.35 + globals.time * material.sway.y) * material.sway.x * far / material.shape.z;
    let read = material.cell.xy + vec2<f32>(in.uv.x + pull, in.uv.y) * material.cell.zw;
    let texel = textureSampleLevel(sheet, sheet_sampler, read, 0.0);
    if texel.a < 0.5 {
        discard;
    }
    return vec4<f32>(mix(texel.rgb, WATER, material.sway.w), texel.a * material.pond.w);
}
