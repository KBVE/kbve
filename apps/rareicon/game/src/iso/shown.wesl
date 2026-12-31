// The view's constants are put in front of this; see `iso::shader_constants`.

import bevy_pbr::render::forward_io::VertexOutput;
import rareicon::{clouds, ground_shade};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> tint: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> eye: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> size: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var canvas: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var canvas_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var<uniform> craft: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var sky: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var sky_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var fog: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var fog_sampler: sampler;

// How unseen the ground at `p` is in a war, from the fog grid laid from
// `size.zw`: nought everywhere out of one, where the grid is a lit texel.
fn unseen(p: vec2<f32>) -> f32 {
    let cells = vec2<f32>(textureDimensions(fog));
    let uv = (p - size.zw) / (cells * FOG_CELL);
    return 1.0 - textureSampleLevel(fog, fog_sampler, uv, 0.0).r;
}

// The cloud shadow over the ground at `p`: the dithered rim per world pixel as
// `clouds::shadow` has it, from the cloud's height filtered off the grid
// `iso::shown` draws each frame rather than the whole field asked again for
// every pixel of the window.
fn cloud_shadow(p: vec2<f32>) -> f32 {
    let q = floor(p);
    let ground = vec3<f32>(q.x, 0.0, -q.y) / ISO_TILE - eye.xyz;
    let art = vec2<f32>(dot(ground, ACROSS), -dot(ground, UPWARD)) * ISO_K;
    let cells = vec2<f32>(textureDimensions(sky));
    let uv = (art / SKY_STEP + cells * 0.5) / cells;
    let h = clouds::unpack_height(textureSampleLevel(sky, sky_sampler, uv, 0.0).xy);
    return clouds::covered(clouds::ray(p, 0.0), h);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let colour = textureSample(canvas, canvas_sampler, in.uv);

    // Down the view onto one fixed level: a figure is shaded by the ground
    // behind it, which under a cloud hundreds of pixels across is the ground it
    // stands on. Not the camera's own level, which bobs as its follow settles
    // and slid the shadow against the ground under a running player.
    let texel = floor(in.uv * size.xy) + 0.5;
    let art = (texel - size.xy * 0.5) / eye.w;
    let on_the_view = eye.xyz + (ACROSS * art.x - UPWARD * art.y) / ISO_K;
    let ground = on_the_view - BACK * (on_the_view.y / BACK.y);
    let p = vec2<f32>(ground.x, -ground.z) * ISO_TILE;

    // The inside of a building cut open, flagged in the canvas alpha by the
    // kit: under its roof, whether or not the roof is drawn. The rest of the
    // kit carries the craft's shadow where it stands, not where the ground
    // behind it is: a tower beside a moored ship took the shadow on its wall.
    // Its streets carry a building's shade in the same, and the lawn carries
    // that just under one. Each is the most of the shades on it, never their
    // sum: a cloud over a house's shadow is one shade.
    let sheltered = colour.a < (ISO_SHELTERED + ISO_STANDING - ISO_STANDING_SHADE) * 0.5;
    let standing = colour.a < (1.0 + ISO_STANDING) * 0.5;
    let stood = round(clamp((ISO_STANDING - colour.a) / ISO_STANDING_SHADE, 0.0, 1.0) * 2.0) * 0.5;
    let grounded = max(clouds::crafted(p, craft), ground_shade::decoded(colour.a));
    let craft_shade = select(grounded, stood, standing);
    let shade = select(max(cloud_shadow(p), craft_shade), 0.0, sheltered);
    let shaded = clouds::shaded(colour.rgb, shade);
    // Greyed as well as darkened, or it reads as one more cloud's shadow.
    let grey = vec3<f32>(dot(shaded, vec3<f32>(0.3, 0.59, 0.11)));
    let seen = mix(shaded, mix(shaded, grey, 0.6) * FOG_DIM, unseen(p));
    return vec4<f32>(seen * tint.rgb, tint.a);
}
