// The cloud layer marched for one pixel of each four by four of the
// picture, a different one each frame (`cloud_pass.rs`).

import package::rentearth::cloud_map::ray;
import package::rentearth::cloud_march::{frame, march, shadow_of};

@fragment
fn fragment(@builtin(position) at: vec4<f32>, @location(2) uv: vec2<f32>) -> @location(0) vec4<f32> {
    // The shadow's sheet (`cloud_pass::spawn`).
    if uv.x < 0.0 {
        if uv.x < -1.5 {
            return vec4(shadow_of(at.xy, frame[16].xyz, frame[16].w), 0.0, 0.0, 1.0);
        }
        return vec4(shadow_of(at.xy, frame[15].xyz, frame[12].w), 0.0, 0.0, 1.0);
    }
    let stride = frame[10].w;
    let pixel = floor(at.xy) * stride + frame[9].zw + 0.5;
    let world_from_clip = mat4x4(frame[0], frame[1], frame[2], frame[3]);
    let eye = frame[8].xyz;
    let dir = ray(world_from_clip, pixel / frame[9].xy);
    // Each march starts a little further along than its neighbour's, so the
    // steps do not show as bands, and each frame somewhere else again. Dealt
    // by the marched cell, not the pixel: read every fourth pixel, the
    // pixel's pattern folded into diagonal stripes.
    let cell = floor(at.xy);
    // Each pixel comes round every sixteenth frame, and its own turns must
    // fall far apart too.
    let turns = floor(frame[10].x / 16.0) + frame[10].x % 16.0;
    let jitter = fract(52.9829189 * fract(dot(cell, vec2(0.06711056, 0.00583715))) + (turns % 1024.0) * 0.61803399);
    return march(eye, dir, jitter);
}
