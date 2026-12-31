// The view's constants are put in front of this; see `iso::shader_constants`.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import rareicon::clouds;

struct Grid {
    // The iso camera's place in the scene, and canvas texels to an art pixel.
    eye: vec4<f32>,
    // The grid in texels, art pixels to a texel, and the time.
    size: vec4<f32>,
}

@group(0) @binding(0) var<uniform> grid: Grid;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let art = (in.position.xy - grid.size.xy * 0.5) * grid.size.z;
    let on_the_view = grid.eye.xyz + (ACROSS * art.x - UPWARD * art.y) / ISO_K;
    let ground = on_the_view - BACK * (on_the_view.y / BACK.y);
    let p = vec2<f32>(ground.x, -ground.z) * ISO_TILE;
    let h = clouds::sky(clouds::ray_from(p), grid.size.w, clouds::CAST).h;
    return vec4<f32>(clouds::pack_height(h), 0.0, 1.0);
}
