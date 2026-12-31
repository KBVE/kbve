// The planet's cloud map (`cloud_map.rs`), as every shader that draws cloud
// reads it: the ball from space and the layer flown through.

// `p` turned about `axis` by `angle`.
fn turned(p: vec3<f32>, axis: vec3<f32>, angle: f32) -> vec3<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return p * c + cross(axis, p) * s + axis * dot(axis, p) * (1.0 - c);
}

// How far the weather of the hour holds at `way`, nought to one: `stamp` the
// way out to the player (w nought for nowhere), `stamped.zw` the metres it
// holds to and is gone by.
fn holds(way: vec3<f32>, stamp: vec4<f32>, stamped: vec4<f32>, radius: f32) -> f32 {
    let off = length(way - stamp.xyz) * radius;
    return stamp.w * (1.0 - smoothstep(stamped.z, stamped.w, off));
}

// Cover, kind, rain and storm over the way out `way`: the map's, carried by
// the wind (`drift`, axis and angle), under the weather of the hour where it
// holds (`stamped.xy` its cover and kind).
fn over(
    map: texture_cube<f32>,
    map_sampler: sampler,
    way: vec3<f32>,
    drift: vec4<f32>,
    stamp: vec4<f32>,
    stamped: vec4<f32>,
    radius: f32,
) -> vec4<f32> {
    return over_from(map, map_sampler, way, drift, stamp, stamped, radius, 0.0);
}

// `over` as read at `level`, of the map's sizes each half the last.
fn over_from(
    map: texture_cube<f32>,
    map_sampler: sampler,
    way: vec3<f32>,
    drift: vec4<f32>,
    stamp: vec4<f32>,
    stamped: vec4<f32>,
    radius: f32,
    level: f32,
) -> vec4<f32> {
    let read = textureSampleLevel(map, map_sampler, turned(way, drift.xyz, -drift.w), level);
    let k = holds(way, stamp, stamped, radius);
    return vec4(mix(read.r, stamped.x, k), mix(read.g, stamped.y, k), read.ba * (1.0 - k));
}

fn dice(c: vec3<i32>) -> f32 {
    var v = bitcast<vec3<u32>>(c) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3(16u);
    v.x += v.y * v.z;
    return f32(v.x >> 8u) / 16777215.0;
}

// Value noise, nought to one.
fn lump(p: vec3<f32>) -> f32 {
    let cell = floor(p);
    let f = p - cell;
    let i = vec3<i32>(cell);
    let u = f * f * (3.0 - 2.0 * f);
    let x = mix(
        vec4(dice(i), dice(i + vec3(0, 1, 0)), dice(i + vec3(0, 0, 1)), dice(i + vec3(0, 1, 1))),
        vec4(dice(i + vec3(1, 0, 0)), dice(i + vec3(1, 1, 0)), dice(i + vec3(1, 0, 1)), dice(i + vec3(1, 1, 1))),
        u.x,
    );
    let y = mix(x.xz, x.yw, u.y);
    return mix(y.x, y.y, u.z);
}

// The map's cover and kind `mapped` over `way`, broken into fields of cloud
// and open stretches finer than its texels: the ball and the layer flown
// through break it alike, so the one's clouds stand where the other's do.
// All of it where it is `patchy`, and none under one wet deck.
fn broken(mapped: vec2<f32>, way: vec3<f32>, drift: vec4<f32>, radius: f32, patchy: f32) -> vec2<f32> {
    let q = turned(way, drift.xyz, -drift.w) * vec3(1.0, 1.5, 1.0) * radius;
    let bent = (lump(q / 70000.0 + 5.3) - 0.5) * 1.6;
    let fields = lump(q / 110000.0 + bent) * 0.22 + lump(q / 45000.0 + bent + 11.0) * 0.28
        + lump(q / 19000.0 + bent * 2.0 + 23.0) * 0.28 + lump(q / 8500.0 + bent * 3.0 + 37.0) * 0.22;
    let cover = clamp(mapped.x + (fields - 0.5) * 3.6 * patchy, 0.0, 1.0);
    // In a broken sky never quite the flat sheet, whose level top and floor
    // are two ruled lines seen from the side.
    let least = 0.42 - 0.32 * clamp((mapped.x - 0.7) / 0.25, 0.0, 1.0);
    return vec2(cover, clamp(mapped.y + (lump(q / 60000.0 + 71.0) - 0.5) * 1.6 * patchy, least, 1.0));
}

// Where a line of sight from an eye `rise` metres off the middle of a world
// of `radius`, at `mu` the cosine of its angle from straight up, meets a
// sphere `over` metres above the sea, the eye standing `above` metres over
// it: the two roots, nearer first, and whether it meets it at all. The
// constant is formed from heights, not squared radii of millions of metres,
// and the root that would cancel is taken by Vieta's.
fn meets(rise: f32, mu: f32, above: f32, over: f32, radius: f32) -> vec3<f32> {
    let b = rise * mu;
    let c = (above - over) * (rise + radius + over);
    let under = b * b - c;
    if under < 0.0 {
        return vec3(0.0, 0.0, 0.0);
    }
    let q = -(b + select(-sqrt(under), sqrt(under), b >= 0.0));
    if abs(q) < 1e-6 {
        return vec3(0.0, 0.0, 1.0);
    }
    let two = c / q;
    return vec3(min(q, two), max(q, two), 1.0);
}

// What colour the light comes through the air in, the light `elevation`
// (its sine) over the horizon of where it falls: red low down (`clouds::lit`).
fn reddened(elevation: f32) -> vec3<f32> {
    let clear = clamp(elevation / 0.4, 0.0, 1.0);
    return mix(vec3(1.0, 0.42, 0.18), vec3(1.0), clear * clear * (3.0 - 2.0 * clear));
}

// The light come through the air, of what it was out of it: reddened, and
// gone a little under the horizon.
fn through_air(elevation: f32) -> vec3<f32> {
    let up = clamp((elevation + 0.06) / 0.2, 0.0, 1.0);
    return reddened(elevation) * up * up;
}

// How far along `dir` from `eye` the line of sight comes to the layer from
// `base` to `top` over a world of `radius` about `middle`: nought from inside
// it, and a billion metres where the ground or nothing comes first.
fn reached(eye: vec3<f32>, dir: vec3<f32>, middle: vec3<f32>, radius: f32, base: f32, top: f32) -> f32 {
    let from_middle = eye - middle;
    let rise = length(from_middle);
    let above = rise - radius;
    let mu = dot(dir, from_middle / rise);
    if above < base {
        let ground = meets(rise, mu, above, 0.0, radius);
        if ground.z > 0.0 && ground.x > 0.0 {
            return 1.0e9;
        }
        return meets(rise, mu, above, base, radius).y;
    }
    if above > top {
        let t = meets(rise, mu, above, top, radius);
        return select(1.0e9, t.x, t.z > 0.0 && t.y >= 0.0);
    }
    return 0.0;
}

// The line of sight through `uv` of a picture, by the eye's world from clip
// as turned, not moved: a point a tenth of a metre off an eye kilometres
// from the world's middle, less the eye, kept a hundredth of its way.
fn ray(turned_from_clip: mat4x4<f32>, uv: vec2<f32>) -> vec3<f32> {
    let near = turned_from_clip * vec4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0, 1.0);
    return normalize(near.xyz / near.w);
}
