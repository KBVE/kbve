// Each habitat's lawn in its season, for the lawn and the turf over a lip.
// Binds the habitats' colours at 24 and `iso::globals` at 25.

import rareicon::built_shade;

// What the lawn and its tufts are baked in, and each habitat's own colours for
// them in the same order, then its spring, autumn and winter tints, their
// share in `w`; in bytes. See `iso::ground::Lawns`.
const BAKED: i32 = 7;
const HABITAT_COLOURS: i32 = 10;
struct Lawns {
    baked: array<vec4<f32>, 7>,
    habitats: array<vec4<f32>, 80>,
};
@group(constants::MATERIAL_BIND_GROUP) @binding(24) var<uniform> lawns: Lawns;
// `iso::globals`: texel 2 how far into spring, autumn and winter the year is.
@group(constants::MATERIAL_BIND_GROUP) @binding(25) var iso_globals: texture_2d<f32>;

// Tiles a lawn's pixel reads its habitat from, off where it stands: so one
// biome's grass gives into the next as a scatter of pixels over a tile or so,
// rather than at the line, or in squares where the line is ragged.
const REACH: f32 = 0.9;

fn globals(texel: i32) -> vec4<f32> {
    return textureLoad(iso_globals, vec2<i32>(texel, 0), 0);
}

fn season() -> vec3<f32> {
    return globals(2).xyz;
}

// A fixed scatter in nought to one, per pixel of the ground and held there.
fn scatter(pixel: vec2<f32>) -> vec2<f32> {
    let a = fract(sin(dot(pixel, vec2<f32>(12.9898, 78.233))) * 43758.547);
    let b = fract(sin(dot(pixel, vec2<f32>(39.346, 11.135))) * 24634.635);
    return vec2<f32>(a, b);
}

fn to_bytes(linear: vec3<f32>) -> vec3<f32> {
    let low = linear * 12.92;
    let high = 1.055 * pow(max(linear, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, low, linear <= vec3<f32>(0.0031308)) * 255.0;
}

fn from_bytes(bytes: vec3<f32>) -> vec3<f32> {
    let c = bytes / 255.0;
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

// The `baked`th colour as `habitat` grows it in this season, in bytes.
fn grown(habitat: i32, baked: i32, season: vec3<f32>) -> vec3<f32> {
    let row = habitat * HABITAT_COLOURS;
    var colour = lawns.habitats[row + baked].rgb;
    for (var k = 0; k < 3; k += 1) {
        let tint = lawns.habitats[row + BAKED + k];
        colour = mix(colour, tint.rgb, tint.w * season[k]);
    }
    return colour;
}

// The habitat a lawn's pixel at `ground` is grown as; less than nought off
// the field.
fn habitat_at(ground: vec2<f32>) -> i32 {
    let pixel = floor(ground * 16.0);
    let off = (scatter(pixel) * 2.0 - 1.0) * REACH;
    let habitat = built_shade::habitat(ground + off);
    return select(habitat, built_shade::habitat(ground), habitat < 0);
}

// A texel of the grassland's lawn as the habitats round `ground` grow it;
// anything else -- earth, water's edge, a path -- as it was laid.
fn repainted(linear: vec3<f32>, ground: vec2<f32>) -> vec3<f32> {
    let bytes = to_bytes(linear);
    var baked = -1;
    for (var k = 0; k < BAKED; k += 1) {
        if all(abs(bytes - lawns.baked[k].rgb) < vec3<f32>(0.6)) {
            baked = k;
        }
    }
    if baked < 0 {
        return linear;
    }
    let habitat = habitat_at(ground);
    if habitat < 0 {
        return linear;
    }
    return from_bytes(grown(habitat, baked, season()));
}
