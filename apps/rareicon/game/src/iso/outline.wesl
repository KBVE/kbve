// A marked figure's edge: its card's cell grown a pixel each way, drawn where
// the art has none of its own and a neighbour has. The card's row of
// `iso::table` is read straight, so a step of the walk needs nothing written
// here. `TABLE_WIDE` and the colours are put in front of this; see
// `iso::outline`, which also packs the tag.

import bevy_pbr::{render::forward_io::VertexOutput, render::mesh_functions};

@group(constants::MATERIAL_BIND_GROUP) @binding(3) var sheet: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var sheet_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var table: texture_2d<u32>;

// Past the cell is the next figure's frame on the same sheet, not nothing.
fn art(at: vec2<f32>, turn: vec4<f32>, shift: vec2<f32>) -> bool {
    if at.x < 0.0 || at.y < 0.0 || at.x >= 1.0 || at.y >= 1.0 {
        return false;
    }
    let uv = vec2<f32>(
        turn.x * at.x + turn.z * at.y,
        turn.y * at.x + turn.w * at.y,
    ) + shift;
    return textureSampleLevel(sheet, sheet_sampler, uv, 0.0).a >= 0.5;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let tag = mesh_functions::get_tag(in.instance_index);
    let at = (tag & SLOT) * 2u;
    let x = i32(at % TABLE_WIDE);
    let y = i32(at / TABLE_WIDE);
    let turn = bitcast<vec4<f32>>(textureLoad(table, vec2<i32>(x, y), 0));
    let shift = bitcast<vec2<f32>>(textureLoad(table, vec2<i32>(x + 1, y), 0).xy);

    let cell = vec2<f32>(length(turn.xy), length(turn.zw)) * vec2<f32>(textureDimensions(sheet));
    let pixel = 1.0 / cell;
    let here = (in.uv - 0.5) * (cell + 2.0) * pixel + 0.5;
    let edge = art(here + vec2<f32>(pixel.x, 0.0), turn, shift)
        || art(here - vec2<f32>(pixel.x, 0.0), turn, shift)
        || art(here + vec2<f32>(0.0, pixel.y), turn, shift)
        || art(here - vec2<f32>(0.0, pixel.y), turn, shift);
    if !edge || art(here, turn, shift) {
        discard;
    }
    let kind = tag >> KIND;
    let colour = select(select(CHOSEN, HOVER, kind == 1u), ENEMY, kind == 2u);
    return vec4<f32>(colour, 1.0);
}
