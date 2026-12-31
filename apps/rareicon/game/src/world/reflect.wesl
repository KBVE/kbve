// A standing thing shown again in the water below it: the same sheet cell,
// turned over, laid on the surface, pulled about by it and cut off at the
// waterline. The view's constants, `TABLE_WIDE`, `MASK_SCALE`, `CHUNK_SPAN` and
// `MASK_MARGIN` are put in front of this; see `iso::shader_constants`.

import bevy_pbr::{
    render::mesh_functions,
    render::mesh_view_bindings::globals,
    render::view_transformations::position_world_to_clip,
};

// x: how far the surface pulls a row sideways, as a share of the cell's width.
// y: how fast. z: how strongly the reflection is drawn at all. w: how much of
// the water's own colour it takes.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> sway: vec4<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(3) var sheet: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var sheet_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var mask: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var mask_sampler: sampler;

// x: the layer's place in the figure's stack. y: one where `sheet` holds
// indices into `palette` rather than colours, as an `Indexed` card's does.
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var<uniform> rank: vec4<f32>;

// The quad's row of `iso::table`, found by its `MeshTag`: which cell of the
// sheet to read, origin in xy and size in zw in texture coordinates; then how
// far up the figure the water comes and the cell's lower left from the feet, in
// world pixels, and the chunk whose mask this is, sixteen signed bits a side.
// Its size is the quad's scale.
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var table: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var palette: texture_2d<f32>;

// What the water lends the reflection. The pond's own shallow colour: a
// reflection is the surface showing something, not the thing seen through it.
const WATER: vec3<f32> = vec3<f32>(0.220, 0.520, 0.560);

// How the turned-over figure is foreshortened as it lies on the water.
const SQUASH: f32 = 0.46;

// How much nearer the camera each layer is drawn, in tiles.
const RANK_DEPTH: f32 = 0.001;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) cell: vec4<f32>,
    @location(4) @interpolate(flat) surface: f32,
    // x: world pixels up from the feet. y: the cell's height.
    @location(5) up: vec2<f32>,
    // The mask's lower left corner, in world.
    @location(6) @interpolate(flat) corner: vec2<f32>,
};

// `position` is a unit square over the cell, which the scale sizes and the
// table's corner puts against the feet. It hangs from the point where the
// surface crosses the figure's card, down the screen along the water.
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
    var out: VertexOutput;
    out.uv = uv;
    out.cell = bitcast<vec4<f32>>(a);
    let chunk = vec2<i32>(bitcast<i32>(b.w << 16u), bitcast<i32>(b.w)) >> vec2<u32>(16u);
    out.corner = vec2<f32>(chunk) * CHUNK_SPAN - MASK_MARGIN;
    let surface = bitcast<f32>(b.x);
    out.surface = surface;
    let world_from_local = mesh_functions::get_world_from_local(instance_index);
    let size = vec2<f32>(length(world_from_local[0].xyz), length(world_from_local[1].xyz));
    let local = bitcast<vec2<f32>>(b.yz) + position.xy * size;
    out.up = vec2<f32>(local.y, size.y);
    let turned = surface - (local.y - surface) * SQUASH;
    let foot = world_from_local[3].xyz;
    let line = foot + UPWARD * (-foot.y / UPWARD.y);
    let down = surface - turned;
    let placed = line
        + ACROSS * (local.x / ISO_K)
        + TOWARD * (down / (ISO_K * ISO_SQUASH))
        + vec3<f32>(0.0, 0.02, 0.0)
        // Higher layers a hair nearer, along the view so nothing moves.
        + BACK * (rank.x * RANK_DEPTH);
    out.world_position = vec4<f32>(placed.x * ISO_TILE, -placed.z * ISO_TILE, 0.0, 1.0);
    out.position = position_world_to_clip(placed);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = floor(in.world_position.xy);

    // Only on water, not on the sand a figure is only standing near. Read
    // from the mask the surface itself was cut from, so the two
    // agree to the pixel.
    //
    // Flipped in y: the mask's rows run top-down and world y runs up. Read the
    // other way round it clips against the pond turned over, which puts a
    // reflection on the ground and none on the water.
    let uv = vec2<f32>(
        (p.x - in.corner.x) * MASK_SCALE,
        1.0 - (p.y - in.corner.y) * MASK_SCALE,
    );

    // Off the edge of the chunk this mask was made for: the sampler would
    // clamp to its border and take a stretch of bank for water.
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 {
        discard;
    }

    // `textureSampleLevel` and not `textureSample`, here and below: every read
    // in this shader happens after a `discard` or inside a branch, and WGSL
    // allows an implicit level of detail only in uniform control flow -- the
    // gradient it picks a mip from is not defined once neighbouring pixels have
    // taken different paths. Dawn enforces it and rejects the whole module, so
    // WebGPU quit on a validation error while WebGL2, whose translation does
    // not enforce it, ran fine. The mask has no mips, so level zero is the
    // level the implicit read was already taking.
    let here = textureSampleLevel(mask, mask_sampler, uv, 0.0);
    if here.a < 0.5 || here.b < 0.5 {
        discard;
    }

    // Each row is dragged sideways on its own, which is what a surface does to
    // what it shows and to what it is over: the further from the waterline, the
    // further pulled.
    let up = in.up.x;
    let depth = abs(up - in.surface) / in.up.y;
    let pull = sin(p.y * 0.35 + globals.time * sway.y) * sway.x * depth;
    let read = in.cell.xy + vec2<f32>(in.uv.x + pull, in.uv.y) * in.cell.zw;

    var texel = textureSampleLevel(sheet, sheet_sampler, read, 0.0);
    if rank.y > 0.5 {
        let size = vec2<f32>(textureDimensions(sheet));
        let at = clamp(vec2<i32>(floor(read * size)), vec2<i32>(0), vec2<i32>(size) - 1);
        let index = i32(round(textureLoad(sheet, at, 0).r * 255.0));
        texel = select(textureLoad(palette, vec2<i32>(index, 0), 0), vec4<f32>(0.0), index == 0);
    }
    // What is under the water is not also shown on it.
    if texel.a < 0.5 || up < in.surface {
        discard;
    }

    // Fading with distance from the waterline, taking the water's colour as
    // it goes.
    let gone = clamp(1.0 - depth, 0.0, 1.0);
    return vec4<f32>(mix(texel.rgb, WATER, sway.w), texel.a * sway.z * gone);
}
