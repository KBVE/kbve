// The whole picture of the cloud layer from the sixteenth marched this frame
// (`cloud_trace.wesl`) and the picture of the frame before, carried to
// where the layer it showed now stands (`cloud_pass.rs`).

import package::rentearth::cloud_map::{ray, reached};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var trace: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var trace_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var history: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var history_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<storage, read> frame: array<vec4<f32>, 17>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var<storage, read> layer: array<vec4<f32>, 2>;

// Where a point in the world stood in the frame before's clip space, the
// layer's own carry since taken off.
fn back(p: vec3<f32>) -> vec4<f32> {
    return mat4x4(frame[4], frame[5], frame[6], frame[7]) * vec4(p - frame[11].xyz, 1.0);
}

// The frame before at `uv`, by Catmull and Rom's curve in five reads (Jimenez,
// *Filmic SMAA*, 2016): carried on from frame to frame by straight lines, it
// blurred a little more each time the eye moved.
fn crisp(uv: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(history));
    let at = uv * size;
    let middle = floor(at - 0.5) + 0.5;
    let f = at - middle;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let p0 = (middle - 1.0) / size;
    let p12 = (middle + w2 / w12) / size;
    let p3 = (middle + 2.0) / size;
    var sum = textureSampleLevel(history, history_sampler, p12, 0.0) * (w12.x * w12.y);
    sum += textureSampleLevel(history, history_sampler, vec2(p12.x, p0.y), 0.0) * (w12.x * w0.y);
    sum += textureSampleLevel(history, history_sampler, vec2(p0.x, p12.y), 0.0) * (w0.x * w12.y);
    sum += textureSampleLevel(history, history_sampler, vec2(p3.x, p12.y), 0.0) * (w3.x * w12.y);
    sum += textureSampleLevel(history, history_sampler, vec2(p12.x, p3.y), 0.0) * (w12.x * w3.y);
    let whole = w12.x * w12.y + w12.x * w0.y + w0.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    return max(sum / whole, vec4(0.0));
}

@fragment
fn fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(trace));
    let px = vec2<i32>(floor(at.xy));
    let off = vec2<i32>(frame[9].zw);
    let stride = i32(frame[10].w);
    let cell = px / stride;
    let here = textureLoad(trace, clamp(cell, vec2(0), size - 1), 0);
    let marched = all(px % stride == off);
    // What the marched pixels round about span: the frame before is held
    // within it, so what has moved off leaves no ghost. Read between the marched
    // pixels: the same over a whole four by four, it shows as blocks.
    let fine = (at.xy - frame[9].zw - 0.5) / frame[10].w + 0.5;
    // Told by how they vary under a tent, which runs smoothly from pixel to
    // pixel: by the least and most of them, the bounds were blocks too.
    var soft = vec4(0.0);
    var square = vec4(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let t = textureSampleLevel(trace, trace_sampler, (fine + vec2(f32(x), f32(y))) / vec2<f32>(size), 0.0);
            let w = f32((2 - abs(x)) * (2 - abs(y))) / 16.0;
            soft += t * w;
            square += t * t * w;
        }
    }
    let varied = sqrt(max(square - soft * soft, vec4(0.0))) * 1.5 + 0.005;
    let least = soft - varied;
    let most = soft + varied;
    // Where what this pixel shows stood in the frame before: the layer is
    // taken to be where the line of sight comes to it.
    let eye = frame[8].xyz;
    let dir = ray(mat4x4(frame[0], frame[1], frame[2], frame[3]), at.xy / frame[9].xy);
    var far = reached(eye, dir, layer[1].xyz, layer[1].w, layer[0].x, layer[0].y);
    far = select(min(far, 1.0e6), 1500.0, far <= 0.0);
    let then = back(eye + dir * far);
    let was = then.xy / then.w * vec2(0.5, -0.5) + 0.5;
    let kept = frame[10].z < 0.5 && then.w > 0.0 && all(was >= vec2(0.0)) && all(was <= vec2(1.0));
    // How far the frame before's place moves if what is seen stood deeper
    // in the layer than where it is met, in pixels: nothing while the eye
    // only turns; inside the layer, where the depth is a guess, many.
    let nearer = back(eye + dir * far * 0.9);
    let further = back(eye + dir * (far + 2500.0));
    let unsure = length((nearer.xy / nearer.w - further.xy / further.w) * 0.5 * frame[9].xy);
    let trust = 1.0 - smoothstep(1.5, 6.0, unsure);
    if !kept {
        return soft;
    }
    let held = crisp(was);
    let before_held = clamp(held, least, most);
    // Held far outside what is marched round about, the frame before showed
    // something else: the smooth picture of this frame's march stands in,
    // where the clamped one was blocks of the marched pixels.
    let off_by = length(held - before_held) / max(length(most - least), 0.02);
    let before = mix(before_held, soft, max(smoothstep(0.1, 0.6, off_by), 1.0 - trust));
    // Each pixel is marched once in sixteen frames, its start jittered: less
    // than half of each new march, so the noise of one is evened out by the
    // next.
    // And little where the frame before is not to be trusted: one pixel of
    // sixteen unlike the rest is a lattice.
    let fresh = 0.4 * mix(0.1, 1.0, trust);
    return select(before, mix(before, here, select(fresh, 1.0, stride == 1)), marched);
}
