// The sky round the eye (`clouds.rs`): the stars and the moon, and over them
// the cloud layer as the pass that marches it left it (`cloud_pass.rs`).

import bevy_pbr::{
    render::forward_io::VertexOutput,
    render::mesh_view_bindings::view,
    render::view_transformations::depth_ndc_to_view_z,
    prepass::utils::prepass_depth,
};
import package::rentearth::cloud_map::{reached, meets};
import package::rentearth::cloud_march::{shone, layer, frame, overhead, night_sky, moon_disk, above_sea, marched_share, hazed};

// The layer, marched and carried over from frame to frame: one written each
// frame while the other is read.
@group(constants::MATERIAL_BIND_GROUP) @binding(15) var seen_one: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(16) var seen_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(17) var seen_two: texture_2d<f32>;
// How much of the light the layer lets through along it (`cloud_pass::SHADOW`).
@group(constants::MATERIAL_BIND_GROUP) @binding(18) var shadow: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(19) var shadow_far: texture_2d<f32>;

// Where `p` falls across the light in a shadow square about `middle`
// reaching `reach`, nought to one, and how much it is kept: let go toward
// the square's edge.
fn in_square(p: vec3<f32>, middle: vec3<f32>, reach: f32) -> vec3<f32> {
    let off = p - middle;
    let across = vec2(dot(off, frame[13].xyz), dot(off, frame[14].xyz)) / reach;
    let kept = 1.0 - smoothstep(0.8, 1.0, max(abs(across.x), abs(across.y)));
    return vec3(across * 0.5 + 0.5, kept);
}

// What of the light the layer lets through to `p`: read along the light from
// the near shadow square, the far one past it, and none taken from what
// stands over the layer.
fn shadowed(p: vec3<f32>) -> f32 {
    let near = in_square(p, frame[15].xyz, frame[12].w);
    let far = in_square(p, frame[16].xyz, frame[16].w);
    let under = 1.0 - smoothstep(layer[0].x, layer[0].y, above_sea(p));
    // Read over a texel round it: one at a point showed its square's edges.
    let texel = 0.75 / vec2<f32>(textureDimensions(shadow_far));
    let spread = (textureSampleLevel(shadow_far, seen_sampler, far.xy + texel * vec2(0.5, 0.25), 0.0).r
        + textureSampleLevel(shadow_far, seen_sampler, far.xy + texel * vec2(-0.25, 0.5), 0.0).r
        + textureSampleLevel(shadow_far, seen_sampler, far.xy + texel * vec2(-0.5, -0.25), 0.0).r
        + textureSampleLevel(shadow_far, seen_sampler, far.xy + texel * vec2(0.25, -0.5), 0.0).r) * 0.25;
    let wide = mix(1.0, spread, far.z);
    let close = textureSampleLevel(shadow, seen_sampler, near.xy, 0.0).r;
    return mix(1.0, mix(wide, close, near.z), under);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let eye = view.world_position;
    let dir = normalize(in.world_position.xyz - eye);
    // Out of the air the dome is the stars alone, all round, behind
    // whatever else is drawn: the planet is further off than the dome is.
    if shone[0].w > 1.5 {
        if prepass_depth(in.position, 0u) > 0.0 {
            return vec4(0.0);
        }
        return vec4(night_sky(dir) * view.exposure, 0.0);
    }
    // What is drawn already stands in front of the sky, and of any cloud
    // past it: a tower a kilometre off is further than the dome is.
    let drawn = prepass_depth(in.position, 0u);
    var solid = 1.0e9;
    if drawn > 0.0 {
        let ahead = -normalize(view.world_from_view[2].xyz);
        solid = -depth_ndc_to_view_z(drawn) / max(dot(dir, ahead), 1e-4);
        if shone[3].w > 0.0 && solid > shone[3].w {
            solid = 1.0e9;
        }
    }
    let uv = (in.position.xy - view.viewport.xy) / view.viewport.zw;
    var cloud = textureSampleLevel(seen_one, seen_sampler, uv, 0.0);
    if frame[10].y > 0.5 {
        cloud = textureSampleLevel(seen_two, seen_sampler, uv, 0.0);
    }
    // Higher up it gives way to the ball's own cloud, under it.
    cloud *= overhead[7].z;
    // Ground or a tower nearer than where the line of sight comes to the
    // layer hides it, and stands in the layer's shadow: the light, most of
    // what lights it by day, less what the cloud over it takes.
    var lets = 1.0;
    if drawn > 0.0 {
        let enter = reached(eye, dir, layer[1].xyz, layer[1].w, layer[0].x, layer[0].y);
        cloud *= smoothstep(enter, enter + 300.0, solid);
    }
    // The sea is drawn under the dome and leaves no depth: its face is met
    // as the planet's sphere at the sea.
    var ground = solid;
    let from_middle = eye - layer[1].xyz;
    let rise = length(from_middle);
    let sea = meets(rise, dot(dir, from_middle / rise), rise - layer[1].w, 0.0, layer[1].w);
    if rise > layer[1].w && sea.z > 0.0 && sea.x > 0.0 {
        ground = min(ground, sea.x);
    }
    // The moon stands in front of the stars, and the planet of both.
    var behind = vec3(0.0);
    if drawn <= 0.0 && ground > 1.0e8 {
        let lune = moon_disk(dir);
        behind = (night_sky(dir) * (1.0 - lune.a) + lune.rgb) * view.exposure;
    }
    if ground < 1.0e8 {
        // Seen from high over it, the sky's light fills a shadow as much
        // as the sun's own: a cloud's shadow there is a dimming, not a hole.
        // Less yet on the sea, most of whose light is the sky's, and the
        // haze before it is not in it. And only under cloud the march draws.
        let high = smoothstep(300.0, 12000.0, above_sea(eye));
        let water = select(0.0, 1.0, ground < solid);
        // And the lower the sun, the more of it.
        let sky_lit = mix(0.35, 1.0, water) * (1.0 - mix(1.0, 0.75, water) * smoothstep(0.05, 0.6, shone[2].y));
        let at = eye + dir * ground;
        let casts = marched_share(eye, at, ground);
        lets = mix(1.0, shadowed(at), (mix(0.8, 0.5, high) - 0.4 * clamp(shone[0].w, 0.0, 1.0))
            * casts * overhead[7].z * (1.0 - sky_lit) * (1.0 - 0.4 * hazed(eye, dir, ground)));
    }
    return vec4(cloud.rgb + behind * (1.0 - cloud.a), 1.0 - (1.0 - cloud.a) * lets);
}
