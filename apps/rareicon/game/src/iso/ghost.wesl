// A figure hidden behind a building it may not see into, drawn over that
// building as a flat silhouette: what of its card has art, in one tint, and
// nothing of what is behind the wall. Its cell is the card's row of
// `iso::table`, found by the `MeshTag` it shares with the card. `TABLE_WIDE`
// and `TINT` are put in front of this.

import bevy_pbr::{render::forward_io::VertexOutput, render::mesh_functions};

@group(constants::MATERIAL_BIND_GROUP) @binding(3) var sheet: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var sheet_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var table: texture_2d<u32>;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let at = mesh_functions::get_tag(in.instance_index) * 2u;
    let x = i32(at % TABLE_WIDE);
    let y = i32(at / TABLE_WIDE);
    let turn = bitcast<vec4<f32>>(textureLoad(table, vec2<i32>(x, y), 0));
    let shift = bitcast<vec2<f32>>(textureLoad(table, vec2<i32>(x + 1, y), 0).xy);
    let uv = vec2<f32>(
        turn.x * in.uv.x + turn.z * in.uv.y,
        turn.y * in.uv.x + turn.w * in.uv.y,
    ) + shift;
    let texel = textureSampleLevel(sheet, sheet_sampler, uv, 0.0);
    if texel.a < 0.5 {
        discard;
    }
    return TINT;
}
