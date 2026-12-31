// A ship robot's StandardMaterial as it is kept (`robot/look.rs`): the pack's
// grime and rust toned to clean steel and painted over, or, on its LCD disc,
// a face drawn in lit dots. The disc's UVs lie flat over it, u to the right
// as it is faced and v down.

import bevy_pbr::{
    render::pbr_fragment::pbr_input_from_standard_material,
    render::pbr_functions::alpha_discard,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@if(!PREPASS_PIPELINE)
import bevy_pbr::{
    render::forward_io::{VertexOutput, FragmentOutput},
    render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    render::pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};

@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

// rgb the paint (or the face's ink), a how much it covers (or how bright).
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> paint: vec4<f32>;
// x how clean, y roughness scaled, z the face (below 0 none), w eyes open.
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> look: vec4<f32>;

// Dots across the disc, and the share of each cell a dot fills.
const DOTS: f32 = 34.0;
const DOT: f32 = 0.38;

fn ring(p: vec2<f32>, c: vec2<f32>, r: f32, w: f32) -> bool {
    return abs(length(p - c) - r) < w;
}

fn bar(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, w: f32) -> bool {
    let ab = b - a;
    let t = clamp(dot(p - a, ab) / dot(ab, ab), 0.0, 1.0);
    return length(p - a - ab * t) < w;
}

fn eye(p: vec2<f32>, c: vec2<f32>, face: i32, open: f32) -> bool {
    let q = vec2(p.x - c.x, (p.y - c.y) / max(open, 0.12));
    // Happy: arches. Alert: wide, a pupil in each. Sleepy: lids down to a line.
    if face == 1 {
        return ring(p, c - vec2(0.0, 0.06), 0.15, 0.05) && p.y > c.y - 0.04;
    } else if face == 2 {
        return abs(length(q) - 0.19) < 0.05 || length(q) < 0.08;
    } else if face == 3 {
        return bar(p, c - vec2(0.15, 0.03), c + vec2(0.15, -0.03), 0.04);
    }
    return length(q) < 0.16;
}

fn mouth(p: vec2<f32>, face: i32) -> bool {
    if face == 1 {
        return ring(p, vec2(0.0, -0.14), 0.3, 0.05) && p.y < -0.3;
    } else if face == 2 {
        return ring(p, vec2(0.0, -0.42), 0.08, 0.04);
    } else if face == 3 {
        return bar(p, vec2(-0.08, -0.42), vec2(0.08, -0.42), 0.035);
    }
    return bar(p, vec2(-0.16, -0.4), vec2(0.16, -0.4), 0.04);
}

fn lit(uv: vec2<f32>) -> f32 {
    let p = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let cell = 2.0 / DOTS;
    let at = (floor(p / cell) + 0.5) * cell;
    if length(fract(p / cell) - 0.5) > DOT || length(at) > 0.95 {
        return 0.0;
    }
    let face = i32(look.z + 0.5);
    let open = look.w;
    let shown = eye(at, vec2(-0.36, 0.12), face, open) || eye(at, vec2(0.36, 0.12), face, open)
        || mouth(at, face);
    return select(0.03, 1.0, shown);
}

@fragment
fn fragment(vertex_output: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var in = vertex_output;
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);

    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );

    var uv = vec2(0.0);
@if(VERTEX_UVS_A)
    uv = in.uv;
    var colour = pbr_input.material.base_color.rgb;
    var rough = pbr_input.material.perceptual_roughness;
    var metal = pbr_input.material.metallic;
    if look.z < -0.5 {
        let luma = dot(colour, vec3(0.2126, 0.7152, 0.0722));
        let rust = clamp((colour.r - max(colour.g, colour.b)) / max(colour.r, 0.001) * 1.5, 0.0, 1.0);
        let steel = vec3(luma * 1.4 + 0.05);
        colour = mix(colour, steel, look.x * (0.4 + 0.6 * rust));
        colour = mix(colour, paint.rgb * (0.45 + 1.1 * luma), paint.a);
        rough = clamp(rough * look.y, 0.06, 1.0);
        metal = mix(metal, metal * 0.3, paint.a);
    } else {
        pbr_input.material.emissive = vec4(paint.rgb * paint.a * lit(uv), 1.0);
    }
    pbr_input.material.base_color = vec4(colour, pbr_input.material.base_color.a);
    pbr_input.material.perceptual_roughness = rough;
    pbr_input.material.metallic = metal;

@if(PREPASS_PIPELINE)
    let out = deferred_output(in, pbr_input);
@if(!PREPASS_PIPELINE)
    var out: FragmentOutput;
@if(!PREPASS_PIPELINE) {
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
