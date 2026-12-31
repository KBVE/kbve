// The picture's finish, on the light before it is tonemapped: the sharpness
// TAA softens away, contrast, colour by how bright a place is, and a vignette.
// What each slot holds is `grade::Grade`'s to say.

struct Grade {
    shade: vec4<f32>,
    shine: vec4<f32>,
    lens: vec4<f32>,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(2) var<uniform> grade: Grade;

const GREY: f32 = 0.18;

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

// Light brought under one, so a spark next to dark does not ring.
fn at_pixel(px: vec2<i32>, last: vec2<i32>) -> vec3<f32> {
    let c = clamp(textureLoad(picture, clamp(px, vec2(0), last), 0).rgb, vec3(0.0), vec3(60000.0));
    return c / (1.0 + max(c.r, max(c.g, c.b)));
}

fn spread_out(c: vec3<f32>) -> vec3<f32> {
    return c / (1.0 - min(max(c.r, max(c.g, c.b)), 0.99998));
}

@fragment
fn fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(picture));
    let last = size - 1;
    let px = vec2<i32>(at.xy);
    let here = at_pixel(px, last);
    let up = at_pixel(px - vec2(0, 1), last);
    let down = at_pixel(px + vec2(0, 1), last);
    let left = at_pixel(px - vec2(1, 0), last);
    let right = at_pixel(px + vec2(1, 0), last);
    let least = min(here, min(min(up, down), min(left, right)));
    let most = max(here, max(max(up, down), max(left, right)));
    // Less where the edge is strong already.
    let room = sqrt(clamp(1.0 - (luma(most) - luma(least)) / max(luma(most), 1.0e-4), 0.0, 1.0));
    let crisp = here + (here - (up + down + left + right) * 0.25) * grade.lens.z * room;
    var c = spread_out(clamp(crisp, least * 0.97, most * 1.03));

    let out = (at.xy / vec2<f32>(size) - 0.5) * vec2(1.0, 0.8);
    let corner = smoothstep(0.1, 0.46, dot(out, out));
    c *= grade.lens.x * (1.0 - grade.lens.y * corner);

    // Stops over middle grey.
    let was = max(luma(c), 1.0e-6);
    let stops = log2(was / GREY);
    let firm = mix(grade.shade.w, grade.lens.w, smoothstep(-2.0, 1.0, stops));
    c *= GREY * exp2(stops * firm) / was;

    c *= mix(grade.shade.rgb, grade.shine.rgb, smoothstep(-3.5, 2.5, stops));

    // What is vivid already is made less more so.
    let l = luma(c);
    let most_of = max(c.r, max(c.g, c.b));
    let vivid = (most_of - min(c.r, min(c.g, c.b))) / max(most_of, 1.0e-6);
    c = max(mix(vec3(l), c, 1.0 + (grade.shine.w - 1.0) * (1.0 - 0.6 * vivid)), vec3(0.0));
    return vec4(c, textureLoad(picture, px, 0).a);
}
