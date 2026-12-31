// A card that is not indexed, unlit and cut out as `StandardMaterial` drew it,
// with what a body has been cut painted on its art. Its cell, tint and cuts are
// its row of `iso::table`, found by the card's `MeshTag`, so every card of a
// sheet shares one material; see `actor::blood::Bloodied` for how the cuts
// are packed. `TABLE_WIDE` is put in front of this.

import bevy_pbr::{render::forward_io::VertexOutput, render::mesh_functions};

@group(constants::MATERIAL_BIND_GROUP) @binding(3) var sheet: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var sheet_sampler: sampler;
// One in x for a card blended over what is behind it.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var<uniform> blend: vec4<f32>;
// Two texels a card: the turn's two columns; then the shift, the tint as four
// sRGB bytes, and the cuts.
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var table: texture_2d<u32>;

struct Row {
    turn: vec4<f32>,
    shift: vec2<f32>,
    tint: vec4<f32>,
    cuts: u32,
}

fn srgb_to_linear(c: f32) -> f32 {
    return select(pow((c + 0.055) / 1.055, 2.4), c / 12.92, c <= 0.04045);
}

fn row_of(slot: u32) -> Row {
    let at = slot * 2u;
    let x = i32(at % TABLE_WIDE);
    let y = i32(at / TABLE_WIDE);
    let a = textureLoad(table, vec2<i32>(x, y), 0);
    let b = textureLoad(table, vec2<i32>(x + 1, y), 0);
    let srgb = unpack4x8unorm(b.z);
    var row: Row;
    row.turn = bitcast<vec4<f32>>(a);
    row.shift = bitcast<vec2<f32>>(b.xy);
    row.tint = vec4<f32>(
        srgb_to_linear(srgb.r),
        srgb_to_linear(srgb.g),
        srgb_to_linear(srgb.b),
        srgb.a,
    );
    row.cuts = b.w;
    return row;
}

const MOST: u32 = 8u;

// A figure's cell is 64 pixels tall; a smaller one's cuts are drawn smaller.
const FIGURE: f32 = 64.0;

// Where on a cell a cut may fall: the trunk of a figure stood in it.
const ACROSS: vec2<f32> = vec2<f32>(0.37, 0.63);
const DOWN: vec2<f32> = vec2<f32>(0.42, 0.76);

// Red, ichor and black, fresh and dried.
const RED_WET: vec3<f32> = vec3<f32>(0.32, 0.008, 0.014);
const RED_DRY: vec3<f32> = vec3<f32>(0.16, 0.02, 0.01);
const ICHOR_WET: vec3<f32> = vec3<f32>(0.12, 0.36, 0.016);
const ICHOR_DRY: vec3<f32> = vec3<f32>(0.05, 0.10, 0.01);
const BLACK_WET: vec3<f32> = vec3<f32>(0.10, 0.006, 0.05);
const BLACK_DRY: vec3<f32> = vec3<f32>(0.035, 0.006, 0.018);

fn mixed(seed: u32) -> u32 {
    var z = seed;
    z = (z ^ (z >> 16u)) * 0x85ebca6bu;
    z = (z ^ (z >> 13u)) * 0xc2b2ae35u;
    return z ^ (z >> 16u);
}

fn unit(seed: u32) -> f32 {
    return f32(mixed(seed) >> 8u) / 16777216.0;
}

fn seeded(tag: u32, i: u32) -> u32 {
    return ((tag >> 8u) & 0xfffu) * 4u + i * 0x9e3779b9u;
}

// In pixels of the cell: on the trunk of a figure stood still in it, or,
// anchored, on this frame's chest.
fn centre_of(cell: vec2<f32>, tag: u32, i: u32) -> vec2<f32> {
    let at = seeded(tag, i);
    if ((tag >> 20u) & 1u) == 1u {
        let scale = max(cell.y / FIGURE, 0.5);
        let across = f32(bitcast<i32>(tag << 6u) >> 27u);
        let chest = f32(tag >> 26u);
        return floor(vec2<f32>(
            0.5 * cell.x + across + mix(-3.0, 3.0, unit(at)) * scale,
            chest + mix(0.0, 9.0, unit(at + 1u)) * scale,
        )) + 0.5;
    }
    return floor(vec2<f32>(
        mix(ACROSS.x, ACROSS.y, unit(at)),
        mix(DOWN.x, DOWN.y, unit(at + 1u)),
    ) * cell) + 0.5;
}

const NUDGES: array<vec2<f32>, 5> = array<vec2<f32>, 5>(
    vec2<f32>(0.0, 0.0),
    vec2<f32>(2.0, 0.0),
    vec2<f32>(-2.0, 0.0),
    vec2<f32>(0.0, 2.0),
    vec2<f32>(0.0, -2.0),
);

fn solid(at: vec2<f32>) -> bool {
    return textureSampleLevel(sheet, sheet_sampler, at, 0.0).a >= 0.5;
}

fn on_sheet(uv: vec2<f32>, turn: vec4<f32>, shift: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(turn.x * uv.x + turn.z * uv.y, turn.y * uv.x + turn.w * uv.y) + shift;
}

// Past nought inside.
fn cut(pixel: vec2<f32>, cell: vec2<f32>, centre: vec2<f32>, tag: u32, i: u32) -> f32 {
    let at = seeded(tag, i);
    let scale = max(cell.y / FIGURE, 0.5);
    let size = max(mix(1.2, 2.6, unit(at + 2u)) * scale, 0.8);
    let off = (pixel - centre) / vec2<f32>(1.0, 1.25);
    var deep = 1.0 - length(off) / size;
    let drip = unit(at + 3u);
    let down = pixel.y - centre.y;
    let long = mix(2.0, 7.0, fract(drip * 7.0)) * scale;
    if drip > 0.45 && abs(pixel.x - centre.x) < 0.5 && down > 0.0 && down < long {
        deep = max(deep, 0.15 + 0.5 * (1.0 - down / long));
    }
    return deep;
}

fn wounded(rgb: vec3<f32>, uv: vec2<f32>, tag: u32, turn: vec4<f32>, shift: vec2<f32>) -> vec3<f32> {
    let count = min(tag & 15u, MOST);
    let kind = min((tag >> 4u) & 3u, 2u);
    let age = f32((tag >> 6u) & 3u) / 3.0;
    let cell = vec2<f32>(length(turn.xy), length(turn.zw)) * vec2<f32>(textureDimensions(sheet));
    let pixel = floor(uv * cell) + 0.5;
    var deep = -1.0;
    for (var i = 0u; i < MOST; i += 1u) {
        // Nudged onto the body when just off it: a swung arm leaves a gap.
        var centre = centre_of(cell, tag, i);
        var on_body = false;
        var nudges = NUDGES;
        for (var n = 0u; n < 5u; n += 1u) {
            let tried = centre + nudges[n];
            if !on_body && solid(on_sheet(tried / cell, turn, shift)) {
                centre = tried;
                on_body = true;
            }
        }
        deep = select(deep, max(deep, cut(pixel, cell, centre, tag, i)), i < count && on_body);
    }
    deep += (unit(mixed(bitcast<u32>(pixel.x) ^ (bitcast<u32>(pixel.y) * 0x27d4eb2du))) - 0.5) * 0.3;
    if deep <= 0.0 {
        return rgb;
    }
    let wet = select(select(RED_WET, ICHOR_WET, kind == 1u), BLACK_WET, kind == 2u);
    let dry = select(select(RED_DRY, ICHOR_DRY, kind == 1u), BLACK_DRY, kind == 2u);
    let blood = mix(wet, dry, age);
    let lit = 0.55 + 1.2 * dot(rgb, vec3<f32>(0.3, 0.59, 0.11));
    return blood * lit * select(1.0, 0.7, deep > 0.5);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let row = row_of(mesh_functions::get_tag(in.instance_index));
    let turn = row.turn;
    let uv = on_sheet(in.uv, turn, row.shift);
    var colour = textureSampleLevel(sheet, sheet_sampler, uv, 0.0) * row.tint;
    if blend.x < 0.5 {
        if colour.a < 0.5 {
            discard;
        }
        colour.a = 1.0;
    }
    if row.cuts != 0u && colour.a >= 0.5 {
        colour = vec4<f32>(wounded(colour.rgb, in.uv, row.cuts, turn, row.shift), colour.a);
    }
    return colour;
}
