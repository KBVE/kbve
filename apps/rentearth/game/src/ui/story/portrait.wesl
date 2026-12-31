// Someone on stage: a picture cut from their sprite, and those that stand in
// for parts of it. Laid over each other instead, they would show through each
// other while the actor fades.

import bevy_ui_render::ui_vertex_output::UiVertexOutput;

struct Portrait {
    // Left, top, right and bottom, in shares of the whole sprite.
    base: vec4<f32>,
    patch_box: vec4<f32>,
    lids: vec4<f32>,
    mouth: vec4<f32>,
    light: vec4<f32>,
    // Turned round, where over nought.
    turned: vec4<f32>,
}

@group(1) @binding(0) var<uniform> portrait: Portrait;
@group(1) @binding(1) var base: texture_2d<f32>;
@group(1) @binding(2) var base_sampler: sampler;
@group(1) @binding(3) var patched: texture_2d<f32>;
@group(1) @binding(4) var patched_sampler: sampler;
@group(1) @binding(5) var lids: texture_2d<f32>;
@group(1) @binding(6) var lids_sampler: sampler;
@group(1) @binding(7) var mouth: texture_2d<f32>;
@group(1) @binding(8) var mouth_sampler: sampler;

fn within(at: vec2<f32>, where_: vec4<f32>) -> bool {
    return all(at >= where_.xy) && all(at < where_.zw);
}

fn across(at: vec2<f32>, where_: vec4<f32>) -> vec2<f32> {
    return (at - where_.xy) / max(where_.zw - where_.xy, vec2(1e-6));
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    var at = in.uv;
    if portrait.turned.x > 0.0 {
        at.x = 1.0 - at.x;
    }
    var colour = vec4(0.0);
    if within(at, portrait.mouth) {
        colour = textureSampleLevel(mouth, mouth_sampler, across(at, portrait.mouth), 0.0);
    } else if within(at, portrait.lids) {
        colour = textureSampleLevel(lids, lids_sampler, across(at, portrait.lids), 0.0);
    } else if within(at, portrait.patch_box) {
        colour = textureSampleLevel(patched, patched_sampler, across(at, portrait.patch_box), 0.0);
    } else if within(at, portrait.base) {
        colour = textureSampleLevel(base, base_sampler, across(at, portrait.base), 0.0);
    }
    return colour * portrait.light;
}
