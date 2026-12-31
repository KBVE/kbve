// A character's shadow: the body sheet's alpha painted flat, sheared along the
// ground in the vertex stage because a Transform cannot shear and each caster
// has its own direction (lamps at night). The view's constants are put in
// front of this; see `iso::shader_constants`.

import bevy_pbr::{
    render::mesh_functions,
    render::view_transformations::position_world_to_clip,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(3) var sheet: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var sheet_sampler: sampler;
// The shadow's row of `iso::table`, found by its `MeshTag`: which cell of the
// sheet to read, origin in xy and size in zw in texture coordinates; the ground
// offset per unit of height above the feet; the ink, whose alpha is how
// strongly the figure is lit -- an unlit character draws nothing; and how far
// up the figure the water comes, in its pixels.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var table: texture_2d<u32>;

// How much further than the slant a shadow is thrown. A figure two tiles tall
// stands up out of it, and a short one hides under its boots.
const THROW: f32 = 2.0;
// In scene units: past `scenery::built`'s floor orders, a hearth's foot's
// `OVER_FLOOR` and all, at a thousandth of a unit each.
const OVER_FLOORS: f32 = 0.08;

// And how much darker: a thin shadow lying on its own reads lighter than one
// thrown beside a figure.
const DARKER: f32 = 1.6;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) ink: vec4<f32>,
    @location(4) up: f32,
    @location(5) @interpolate(flat) depth: f32,
};

// Positions are pixels across and up from the feet; up the figure is thrown
// across the screen and down it, toward the camera along the ground.
@vertex
fn vertex(
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
) -> VertexOutput {
    let at = mesh_functions::get_tag(instance_index) * 2u;
    let x = i32(at % TABLE_WIDE);
    let y = i32(at / TABLE_WIDE);
    let a = textureLoad(table, vec2<i32>(x, y), 0);
    let b = textureLoad(table, vec2<i32>(x + 1, y), 0);
    let cell = bitcast<vec4<f32>>(a);
    // Not `throw`: that is reserved in wgsl and the pipeline cache fails
    // silently, drawing nothing.
    let slant = bitcast<vec2<f32>>(b.xy);
    var out: VertexOutput;
    out.uv = cell.xy + uv * cell.zw;
    out.ink = unpack4x8unorm(b.z);
    out.up = position.y;
    out.depth = bitcast<f32>(b.w);
    // Thrown from where the surface crosses the figure and laid on the
    // surface: what is under it casts nothing on the water.
    let above = position.y - out.depth;
    let laid = vec2<f32>(
        position.x + above * slant.x * THROW,
        above * slant.y * THROW,
    );
    let foot = mesh_functions::get_world_from_local(instance_index)[3].xyz;
    // Toward the camera past every floor's order and a hearth's foot over
    // it: level with a house's planks, a shadow went under some and over
    // others, and flickered as its body walked across them.
    let placed = foot
        + ACROSS * (laid.x / ISO_K)
        + TOWARD * (-laid.y / (ISO_K * ISO_SQUASH))
        + vec3<f32>(0.0, 0.025 + out.depth * ISO_SUNK, 0.0)
        + BACK * OVER_FLOORS;
    out.position = position_world_to_clip(placed);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let texel = textureSample(sheet, sheet_sampler, in.uv);
    if in.up < in.depth {
        discard;
    }
    return vec4<f32>(in.ink.rgb, min(texel.a * in.ink.a * DARKER, 1.0));
}
