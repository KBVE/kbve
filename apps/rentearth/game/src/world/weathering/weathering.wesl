// A StandardMaterial weathered (`weathering::Weathering`). Grime and rust are
// laid over the mesh's own UVs, never world space, so they stay put on a
// ship that flies; they gather where the occlusion map says the crevices are.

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

// x wear, y sheltered, z wetness, w snow.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> slots: vec4<f32>;

const RUST: vec3<f32> = vec3(0.23, 0.075, 0.025);
const GRIME: vec3<f32> = vec3(0.045, 0.04, 0.032);
const SNOW: vec3<f32> = vec3(0.85, 0.88, 0.92);

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2(1.0, 0.0));
    let c = hash(i + vec2(0.0, 1.0));
    let d = hash(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn patches(uv: vec2<f32>) -> f32 {
    return noise(uv * 6.0) * 0.6 + noise(uv * 23.0) * 0.3 + noise(uv * 71.0) * 0.1;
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

    let wear = slots.x;
    var uv = vec2(0.0);
@if(VERTEX_UVS_A)
    uv = in.uv;
@if(!PREPASS_PIPELINE)
    let n = normalize(pbr_input.world_normal);
    var colour = pbr_input.material.base_color.rgb;
    var rough = pbr_input.material.perceptual_roughness;
    var metal = pbr_input.material.metallic;

    if wear > 0.001 {
        let crevice = 1.0 - clamp(pbr_input.diffuse_occlusion.r, 0.0, 1.0);
        let field = patches(uv) + crevice * 0.6;
        // As wear climbs the threshold falls and the patches spread.
        let grime = smoothstep(1.05 - wear, 1.35 - wear, field) * min(wear * 1.6, 0.85);
        colour = mix(colour, colour * GRIME * 8.0, grime);
        rough = mix(rough, 0.95, grime);
        let eaten = smoothstep(1.25 - wear * 0.9, 1.4 - wear * 0.9, field + noise(uv * 140.0) * 0.25);
        let rust = eaten * metal * smoothstep(0.25, 0.7, wear);
        colour = mix(colour, RUST * (0.7 + 0.6 * noise(uv * 300.0)), rust);
        rough = mix(rough, 0.9, rust);
        metal = mix(metal, 0.1, rust);
    }

// Drawn deferred, it is wet and snowed on with all else (`soak.wesl`).
@if(!PREPASS_PIPELINE)
    if slots.y < 0.5 {
        let wet = slots.z;
        colour *= mix(1.0, 0.55 + 0.45 * metal, wet);
        rough = mix(rough, rough * 0.25 + 0.05, wet);
        let lying = smoothstep(0.35, 0.85, n.y) * slots.w;
        let snow = smoothstep(0.2, 0.6, lying + (noise(uv * 40.0) - 0.5) * 0.4) * lying;
        colour = mix(colour, SNOW, snow);
        rough = mix(rough, 0.85, snow);
        metal = mix(metal, 0.0, snow);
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
