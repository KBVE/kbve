// Clouds: a shadow over the picture and a body seen only in the water. One
// field for both, so a cloud that drifts off a pond carries its shadow up the
// bank with it. `TO_SUN`, `WIND`, `AWAY` and `SQUASH` are put in front of this;
// see `world::clouds`.

// Above the ground, in world pixels.
const HEIGHT: f32 = 96.0;

// Ground run per pixel of height from a cloud to its shadow.
const SUN_SLANT: f32 = 0.8;

// World pixels a second.
const DRIFT: f32 = 9.0;

// At most one cloud to a cell, so a pixel asks only its own cell and the eight
// around it. Every cloud must fit inside a cell and a quarter of one. Two
// layers, banks and puffs, because one size of cloud dealt over a grid reads as
// a pattern however it is jittered.
const BANK_CELL: f32 = 900.0;
const BANK_COVERAGE: f32 = 0.65;
const BANK_HEAP: f32 = 120.0;
const BANK_SPAN: f32 = 150.0;
const BANK_PUFFS: i32 = 44;

const PUFF_CELL: f32 = 380.0;
const PUFF_COVERAGE: f32 = 0.45;
const PUFF_HEAP: f32 = 44.0;
const PUFF_SPAN: f32 = 50.0;
const PUFF_PUFFS: i32 = 16;
// Lower and lighter, so they overtake the banks.
const PUFF_DRIFT: f32 = 1.3;

// How much the share of cells holding a cloud swings between banks and clear
// sky.
const BANKING: f32 = 0.6;

// The heap peaks somewhere along its length, this far from the middle at most,
// and runs out to thin wisps along the base either side.
const PEAK_WANDER: f32 = 0.4;
const WISP: f32 = 0.55;

// A cloud is cut flat underneath, along a line this far below its backbone in
// heights of its heap, wandering by this much: a round bottom reads as a pebble.
const BASE: f32 = 0.38;
const BASE_WANDER: f32 = 0.12;

// The outline is pushed about by noise this coarse and this far: coarse, or it
// reads as fuzz rather than as a cloud that is not quite symmetrical.
const WARP_SCALE: f32 = 0.012;
const WARP: f32 = 16.0;

// Drawn on a level, a puff is foreshortened up the screen to a disc lying flat.
// Stretched this much away from the camera it reads round, as a heap with some
// height to it rather than a patch on a pane of glass.
const VOLUME: f32 = 1.65;

// A mound's height at which the cloud starts.
const CUT: f32 = 0.18;

const SEED: i32 = 393;

// Which way the field is asked: the cloud as it stands, as the water turns it
// over, or as it falls on the ground. A taller part's shadow lands further
// from the sun, which is down the screen, so the shadow is turned over too;
// and it is the cloud's footprint, which has no flat underside.
const UPRIGHT: u32 = 0u;
const MIRRORED: u32 = 1u;
const CAST: u32 = 2u;

// A multiplier, blue rather than grey: the same reason the night is blue.
const SHADE: vec3<f32> = vec3<f32>(0.30, 0.36, 0.55);
const SHADE_STRENGTH: f32 = 0.6;

// The body, sunlit to its underside, in the sunny sky's four: #fdfeea #c2e2f2
// #8ebbe1 #517cbb. Warm where the sun is and cool where it is not, with hard
// steps between them as the art has. Most of a cloud is the warm one.
const LIT: vec3<f32> = vec3<f32>(0.982, 0.991, 0.823);
const BRIGHT: vec3<f32> = vec3<f32>(0.539, 0.761, 0.888);
const SHADOWED: vec3<f32> = vec3<f32>(0.270, 0.497, 0.753);
const UNDER: vec3<f32> = vec3<f32>(0.082, 0.202, 0.497);

// World pixels up from the base drawn in the underside's colour, and over
// which the underside lightens into the body.
const BASE_BAND: f32 = 2.5;
const BASE_FADE: f32 = 14.0;

const BODY_ALPHA: f32 = 1.0;

// Cooler toward the bottom of the heap as a whole, warmer toward its top.
const MASS: f32 = 0.25;

// Neighbouring puffs fuse over this much height where they meet, rather than
// meeting in a crease: a smooth maximum, the union of distance fields.
const BLEND: f32 = 0.35;

// Schneider's erosion: coarse noise taken off the heap, hardest where it is
// thin, so the edge billows and the core stays whole. World pixels to a cell of
// it, and the most it takes.
const ERODE_SCALE: f32 = 0.055;
const EROSION: f32 = 0.4;

// Light, from what lies between a point and the sun. A step toward the sun
// gives the slope (Quilez's directional derivative); a few more walk on and
// add up what the ray, climbing at `SUN_CLIMB` heap heights a world pixel,
// passes under (Beer-Lambert, with Schneider's powder for the thin edges).
const DERIVE_STEP: f32 = 4.0;
const DERIVE: f32 = 2.5;
const SUN_STEPS: array<f32, 3> = array<f32, 3>(10.0, 22.0, 40.0);
const SUN_CLIMB: f32 = 0.018;
const ABSORB: f32 = 2.0;
const POWDER: f32 = 0.5;
const AMBIENT: f32 = 0.3;

// Light at which a pixel is drawn warm, or the light blue; below, the mid blue.
const LIT_FROM: f32 = 0.8;
const BRIGHT_FROM: f32 = 0.62;

struct Sky {
    // How much cloud is here, how far above its cloud's base this is, and that
    // in heights of its heap.
    h: f32,
    rise: f32,
    up: f32,
}

fn hash(k: vec3<i32>) -> f32 {
    let u = bitcast<vec3<u32>>(k);
    var h = (u.x * 0x9E3779B9u) ^ (u.y * 0x85EBCA6Bu) ^ (u.z * 0xC2B2AE35u);
    h ^= h >> 15u;
    h = h * 0x2545F491u;
    h ^= h >> 13u;
    h = h * 0x27D4EB2Du;
    h ^= h >> 16u;
    return f32(h >> 8u) / 16777216.0;
}

fn noise(p: vec2<f32>, salt: i32) -> f32 {
    let cell = floor(p);
    let f = p - cell;
    let w = f * f * (3.0 - 2.0 * f);
    let i = vec2<i32>(cell);
    let bottom = mix(hash(vec3(i, salt)), hash(vec3(i + vec2(1, 0), salt)), w.x);
    let top = mix(hash(vec3(i + vec2(0, 1), salt)), hash(vec3(i + vec2(1, 1), salt)), w.x);
    return mix(bottom, top, w.y);
}

fn smax(a: f32, b: f32, k: f32) -> f32 {
    let h = max(k - abs(a - b), 0.0) / k;
    return max(a, b) + h * h * k * 0.25;
}

// An ellipse's mound, `a * sqrt(1 - d^2)`, fused into what is already here.
fn mound(prior: Sky, at: vec2<f32>, axis: vec2<f32>, radius: vec2<f32>, a: f32) -> Sky {
    let across = vec2<f32>(-axis.y, axis.x);
    let u = vec2<f32>(dot(at, axis), dot(at, across)) / radius;
    let s = 1.0 - dot(u, u);
    // Outside it, nothing: a smooth maximum of two zeroes is not zero.
    if s <= 0.0 {
        return prior;
    }
    var out = prior;
    out.h = smax(prior.h, a * sqrt(s), BLEND);
    return out;
}

fn layer(
    prior: Sky,
    q: vec2<f32>,
    time: f32,
    cell: f32,
    coverage: f32,
    heap: f32,
    span: f32,
    puffs: i32,
    seed: i32,
    view: u32,
) -> Sky {
    var out = prior;
    let home = vec2<i32>(floor(q / cell));
    for (var dy = -1; dy <= 1; dy += 1) {
        for (var dx = -1; dx <= 1; dx += 1) {
            let c = home + vec2<i32>(dx, dy);
            let bank = noise(vec2<f32>(c) * 0.33, seed + 77);
            if hash(vec3(c, seed + 1)) > coverage * mix(1.0, bank * 2.0, BANKING) {
                continue;
            }
            let centre = (vec2<f32>(c) + 0.25
                + 0.5 * vec2<f32>(hash(vec3(c, seed + 2)), hash(vec3(c, seed + 3)))) * cell;
            let scale = mix(0.5, 1.0, hash(vec3(c, seed + 4))) * mix(0.8, 1.2, bank);
            var rel = q - centre;
            // Room for the heap turned over below its base as well as above.
            let reach = (span * (1.0 + WISP * 1.4) + heap * 2.4) * scale;
            if dot(rel, rel) > reach * reach {
                continue;
            }
            // Strung across the screen, give or take, so it reads as one cloud
            // with a long flat-bottomed line to it rather than a stack.
            let level = vec2<f32>(AWAY.y, -AWAY.x);
            let turn = (hash(vec3(c, seed + 5)) - 0.5) * 0.5;
            let axis = vec2<f32>(
                level.x * cos(turn) - level.y * sin(turn),
                level.x * sin(turn) + level.y * cos(turn),
            );
            let across = vec2<f32>(-axis.y, axis.x);
            // Turned over about its base for the water, which shows it hanging
            // down from where it meets its reflection.
            if view != UPRIGHT {
                rel -= 2.0 * across * (dot(rel, across) + heap * scale * BASE);
            }
            let wander = (noise(vec2<f32>(dot(rel, axis) * 0.02, f32(c.x * 7 + c.y)), seed + 9) - 0.5) * 2.0;
            let rise = dot(rel, across) + heap * scale * (BASE + BASE_WANDER * wander);
            if rise < 0.0 && view != CAST {
                continue;
            }
            var own = Sky(0.0, rise, rise / (heap * scale));
            let floor_at = -heap * scale * BASE;
            for (var side = -1; side <= 1; side += 2) {
                let run = span * scale * WISP * mix(0.6, 1.2, hash(vec3(c, seed + 20 + side)));
                let at = rel - axis * f32(side) * (span * scale * 0.75 + run * 0.5)
                    - across * (floor_at + heap * scale * 0.26);
                own = mound(own, at, axis, vec2<f32>(run, heap * scale * 0.2), 0.32);
            }
            let peak = (hash(vec3(c, seed + 7)) - 0.5) * 2.0 * PEAK_WANDER;
            let n = puffs - i32(hash(vec3(c, seed + 6)) * f32(puffs / 3));
            for (var l = 0; l < n; l += 1) {
                let ls = seed + 100 + l * 31;
                let u = hash(vec3(c, ls)) * 2.0 - 1.0;
                // How tall the heap stands here: highest at the peak, run out to
                // nothing at the ends, so the outline is a mountain.
                let dome = pow(max(0.0, 1.0 - abs(u - peak) / (1.0 + abs(peak))), 0.8);
                let v = hash(vec3(c, ls + 1)) * dome;
                let breath = 1.0 + 0.05 * sin(time * 0.2 + 6.2831853 * hash(vec3(c, ls + 3)));
                let r = heap * scale * mix(0.28, 0.46, hash(vec3(c, ls + 2)))
                    * mix(1.0, 0.55, v) * mix(0.6, 1.0, dome) * breath;
                let at = rel - axis * u * span * scale - across * (floor_at + v * heap * scale + r * 0.6);
                // Lower puffs stand in front of the ones heaped behind them.
                own = mound(own, at, axis, vec2<f32>(r, r), mix(1.6, 1.0, v));
            }
            // Small puffs along the top of the heap, so its crown is edged in
            // bumps rather than a few big round tops.
            for (var k = 0; k < n / 2; k += 1) {
                let ks = seed + 3000 + k * 23;
                let u = hash(vec3(c, ks)) * 2.0 - 1.0;
                let dome = pow(max(0.0, 1.0 - abs(u - peak) / (1.0 + abs(peak))), 0.8);
                let r = heap * scale * mix(0.11, 0.19, hash(vec3(c, ks + 2))) * mix(0.6, 1.0, dome);
                let lift = dome * mix(0.55, 1.0, hash(vec3(c, ks + 1))) + 0.3;
                let at = rel - axis * u * span * scale - across * (floor_at + lift * heap * scale);
                own = mound(own, at, axis, vec2<f32>(r, r), 2.0);
            }
            let e = noise(rel * ERODE_SCALE / scale, seed + 40) * 0.65
                + noise(rel * ERODE_SCALE * 2.3 / scale, seed + 41) * 0.35;
            let thin = 1.0 - smoothstep(CUT, CUT + 0.7, own.h);
            let floor_by = e * EROSION * thin;
            own.h = max(own.h - floor_by, 0.0) / (1.0 - floor_by);
            if own.h > out.h {
                out = own;
            }
        }
    }
    return out;
}

fn sky(p: vec2<f32>, time: f32, view: u32) -> Sky {
    let drifted = p - WIND * DRIFT * time;
    let q = drifted - AWAY * dot(drifted, AWAY) * (1.0 - 1.0 / VOLUME);
    let warped = q + WARP * vec2<f32>(
        noise(q * WARP_SCALE, 901) - 0.5,
        noise(q * WARP_SCALE, 907) - 0.5,
    ) * 2.0;
    var out = Sky(0.0, 0.0, 0.0);
    out = layer(out, warped, time, BANK_CELL, BANK_COVERAGE, BANK_HEAP, BANK_SPAN, BANK_PUFFS, SEED, view);
    out = layer(
        out,
        warped - WIND * DRIFT * (PUFF_DRIFT - 1.0) * time,
        time,
        PUFF_CELL,
        PUFF_COVERAGE,
        PUFF_HEAP,
        PUFF_SPAN,
        PUFF_PUFFS,
        SEED + 1384,
        view,
    );
    return out;
}

// 4x4 ordered dither, held still in the world.
fn bayer(p: vec2<f32>) -> f32 {
    let x = u32(i32(floor(p.x)) & 3);
    let y = u32(i32(floor(p.y)) & 3);
    let m = ((x ^ y) & 1u) * 8u + (y & 1u) * 4u + (((x ^ y) >> 1u) & 1u) * 2u + ((y >> 1u) & 1u);
    return (f32(m) + 0.5) / 16.0;
}

// None, a half, or all: two steps on the pixel grid, the way the foam meets
// the water, rather than a smooth fade the art has no pixels for.
fn cover(p: vec2<f32>, time: f32) -> f32 {
    return covered(p, sky(p, time, CAST).h);
}

// `cover` with the cloud's height at `p` already known.
fn covered(p: vec2<f32>, h: f32) -> f32 {
    let v = clamp((h - CUT + 0.04) / 0.10, 0.0, 1.0) * 2.0;
    let band = floor(v);
    return min(band + select(0.0, 1.0, bayer(p) < v - band), 2.0) * 0.5;
}

// How shaded a point `up` world pixels above the ground is.
fn shadow(p: vec2<f32>, up: f32, time: f32) -> f32 {
    return cover(ray(p, up), time);
}

// Where in the cloud field the sun's ray to `p`, `up` world pixels above the
// ground, passes through.
fn ray(p: vec2<f32>, up: f32) -> vec2<f32> {
    return floor(p) + TO_SUN * (HEIGHT - up) * SUN_SLANT;
}

// Where the sun's ray to the ground at `p` passes through the cloud field, with
// no pixel taken: what the shown view's height grid is sampled at.
fn ray_from(p: vec2<f32>) -> vec2<f32> {
    return p + TO_SUN * HEIGHT * SUN_SLANT;
}

// A cloud's height, 0..4, spread over two channels so a filtering sampler
// interpolates it to sixteen bits from an eight-bit target.
fn pack_height(h: f32) -> vec2<f32> {
    let x = clamp(h * 0.25, 0.0, 1.0) * 255.0;
    let high = floor(x);
    return vec2<f32>(high / 255.0, x - high);
}

fn unpack_height(v: vec2<f32>) -> f32 {
    return (v.x + v.y / 255.0) * 4.0;
}

// Half the airship's shadow along its heading and across it, in world pixels:
// the balloon's, which is what stands between the sun and the ground.
const CRAFT_LONG: f32 = 140.0;
const CRAFT_WIDE: f32 = 56.0;

// How shaded `p` is by `craft`: where, in world pixels, which way in radians,
// and nought where nothing flies. Solid, with the same two steps on the pixel
// grid at the rim as a cloud's.
fn crafted(p: vec2<f32>, craft: vec4<f32>) -> f32 {
    if craft.w == 0.0 {
        return 0.0;
    }
    let along = vec2<f32>(cos(craft.z), sin(craft.z));
    let d = floor(p) - craft.xy;
    let r = length(vec2<f32>(dot(d, along) / CRAFT_LONG, dot(d, vec2<f32>(-along.y, along.x)) / CRAFT_WIDE));
    let v = clamp((1.0 - r) / 0.12, 0.0, 1.0) * 2.0;
    let band = floor(v);
    return min(band + select(0.0, 1.0, bayer(p) < v - band), 2.0) * 0.5;
}

fn shaded(colour: vec3<f32>, shade: f32) -> vec3<f32> {
    return mix(colour, colour * SHADE, shade * SHADE_STRENGTH);
}

// The cloud at `p` on its own level, and how much of what is behind it it
// hides; turned over, as the water shows it.
fn body(p: vec2<f32>, time: f32) -> vec4<f32> {
    return drawn(floor(p), time, UPRIGHT);
}

fn reflected(p: vec2<f32>, time: f32) -> vec4<f32> {
    return drawn(floor(p), time, MIRRORED);
}

fn drawn(at: vec2<f32>, time: f32, view: u32) -> vec4<f32> {
    let here = sky(at, time, view);
    if here.h < CUT {
        return vec4<f32>(0.0);
    }
    // A mirror keeps which side is lit: turned over, so is the sun.
    let sun = select(TO_SUN, TO_SUN_MIRRORED, view == MIRRORED);
    let toward = sky(at + sun * DERIVE_STEP, time, view).h;
    let facing = clamp(0.5 + (here.h - toward) * DERIVE, 0.0, 1.0);
    var depth = max(toward - here.h - DERIVE_STEP * SUN_CLIMB, 0.0);
    for (var i = 0; i < 3; i += 1) {
        let step = SUN_STEPS[i];
        let over = sky(at + sun * step, time, view).h - here.h - step * SUN_CLIMB;
        depth += max(over, 0.0);
    }
    let beer = exp(-depth * ABSORB);
    let powder = 1.0 - exp(-2.0 * here.h);
    var light = AMBIENT + (1.0 - AMBIENT) * beer * mix(1.0, powder, POWDER) * mix(0.4, 1.2, facing);
    light -= 0.2 * (1.0 - smoothstep(0.0, BASE_FADE, here.rise));
    light += MASS * (clamp(here.up, 0.0, 1.2) - 0.45);
    // A step's edge broken on the pixel grid rather than drawn as a contour.
    light += (bayer(at) - 0.5) * 0.06;
    var colour = SHADOWED;
    if here.rise < BASE_BAND {
        colour = UNDER;
    } else if light > LIT_FROM {
        colour = LIT;
    } else if light > BRIGHT_FROM {
        colour = BRIGHT;
    }
    return vec4<f32>(colour, BODY_ALPHA);
}
