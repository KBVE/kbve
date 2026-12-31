// Blood on the ground, from the field `actor::blood` lays round the player:
// premultiplied colour and cover, read on the world's own pixels so a stain's
// edge is the art's, ragged and still under a walker. Every material over the
// ground binds the field at 22 and its view at 23; a storey's layer is laid
// above the one below it. `TILE` is put in front of this.

@group(constants::MATERIAL_BIND_GROUP) @binding(22) var blood_field: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(23) var<uniform> blood_view: vec4<f32>;

// The cover a texel's pixel needs, and how far the grain moves it: past the
// edge a stain is drawn darker, as it soaks in.
const EDGE: f32 = 0.45;
const GRAIN: f32 = 0.35;
const RIM: f32 = 0.18;
const RIM_DARK: f32 = 0.6;

// Nought outside the field, or above its highest storey: an unlaid one is a
// fallback image with no view.
fn texel(at: vec2<i32>, storey: i32) -> vec4<f32> {
    let side = i32(blood_view.w);
    let tall = i32(textureDimensions(blood_field).y);
    let above = storey * side;
    let inside = at.x >= 0 && at.y >= 0 && at.x < side && at.y < side && above + side <= tall;
    let read = clamp(at + vec2<i32>(0, above), vec2<i32>(0), vec2<i32>(max(side - 1, 0), max(tall - 1, 0)));
    return select(vec4<f32>(0.0), textureLoad(blood_field, read, 0), inside);
}

fn grain(pixel: vec2<f32>) -> f32 {
    let p = fract(pixel * vec2<f32>(0.1031, 0.1030));
    let q = p + dot(p, p.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}

// The floor's `rgb` at `p`, in world tiles, on `storey`, with what was
// spilled on it.
fn over(rgb: vec3<f32>, p: vec2<f32>, storey: i32) -> vec3<f32> {
    // No blood anywhere: a uniform, so every pixel takes the same branch.
    if blood_view.w == 0.0 {
        return rgb;
    }
    let pixel = floor(p * TILE);
    let f = ((pixel + 0.5) / TILE - blood_view.xy) * blood_view.z - 0.5;
    let low = vec2<i32>(floor(f));
    let t = fract(f);
    let s = mix(
        mix(texel(low, storey), texel(low + vec2<i32>(1, 0), storey), t.x),
        mix(texel(low + vec2<i32>(0, 1), storey), texel(low + vec2<i32>(1, 1), storey), t.x),
        t.y,
    );
    let cover = s.a + (grain(pixel) - 0.5) * GRAIN;
    let colour = s.rgb / max(s.a, 1e-3);
    let soaked = select(1.0, RIM_DARK, cover < EDGE + RIM);
    return select(rgb, colour * soaked * (0.75 + 0.5 * rgb), cover >= EDGE);
}
