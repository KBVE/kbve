// The cloud layer's bindings and its march (`clouds.rs`), read by the pass
// that marches it (`cloud_trace.wesl`) and the dome that lays it over the
// picture (`clouds.wesl`).
//
// Their shape is Schneider's (*The Real-time Volumetric Cloudscapes of
// Horizon Zero Dawn*, 2015; *Nubis*, 2017), their light Hillaire's
// (*Physically Based Sky, Atmosphere and Cloud Rendering in Frostbite*,
// 2016) with Wrenninge's octaves for light scattered more than once.

import package::rentearth::cloud_map::{over, broken, meets, through_air, holds};

// What the layer is lit by (`clouds::Shone`): the light's colour and
// strength, with how much of a night it is; the axis the night sky turns
// about and how far round; toward the light, with the share of the sky that
// is cloud; the weather's kind of cloud, how dark its base, how soft its
// edges, and out of the air past how far what is drawn is not in front of
// the layer; toward the moon, with how bright the stars are for the eye's
// height; toward what lights the moon's face; what colour the cloud is of
// the light, a dry world's dust; the light as it is out of the air, with how
// much of the horizon's layer is the march's to draw (`clouds::horizon`).
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> shone: array<vec4<f32>, 8>;
// The sky's light, and the time in seconds.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<storage, read> sky: vec4<f32>;
// The layer's floor and ceiling over the sea, and how far the wind has
// carried it; then the planet's middle in the world, as the eye truly stands
// to it, and its radius.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<storage, read> layer: array<vec4<f32>, 2>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var noise: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var noise_sampler: sampler;
// The planet's cloud map, and the frame's word on it (`cloud_map.rs`): in
// 4 to 6 the planet's east (and `cloud_map::scrappy`), up and north; in 8 the held weather's rain,
// storm and softness, and how high its middle stands.
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var map: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(12) var map_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(13) var<storage, read> overhead: array<vec4<f32>, 9>;
// The layer as it is seen from above, by cover and kind (`cloud_map::seen`).
@group(constants::MATERIAL_BIND_GROUP) @binding(20) var seen_table: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(21) var seen_table_sampler: sampler;
// The frame (`cloud_pass::FRAME`): the eye's world from clip, the last
// frame's clip from world, the eye and exposure, the picture's size and
// which pixel of each four by four is marched, the frame's number, which
// history is written, whether there is one to read and the pixels a side
// of what is marched; how far the layer has been carried since; then the
// shadow's square (`cloud_pass::SHADOW`): toward the light and how far it
// reaches, across it and its texels a side, along it, and its middle; the
// far shadow's middle and how far it reaches.
@group(constants::MATERIAL_BIND_GROUP) @binding(14) var<storage, read> frame: array<vec4<f32>, 17>;
// How wide the moon stands, as an angle from its middle to its edge: half
// as wide again as the real one, to be seen for what it is at a glance.
const MOON: f32 = 0.0075;

const PI: f32 = 3.14159265;
// How brightly a cloud gives back the light thrown through it.
const SUNLIT: f32 = 10.5;
// Steps along the line of sight, and toward the light from each.
const STEPS: i32 = 34;
// How bright lightning lights the cloud round it, in lux.
const LIGHTNING: f32 = 6000.0;
// Metres between the places along a line the weather is read at: its finest
// field is 8.5 km across, and reading it is most of what a step costs.
const WEATHER_EVERY: f32 = 1200.0;
// Steps through the rain under the layer, and how thick a shaft is a metre.
const SHAFTS: i32 = 16;
const RAIN: f32 = 0.0005;
const SHADES: i32 = 5;
// Fine steps that find no cloud before the march goes coarse again.
const SETTLES: i32 = 4;
// Metres the base shape's tile and the detail's cover.
const SHAPE: f32 = 4600.0;
const DETAIL: f32 = 430.0;
// How much light a metre of full cloud takes out.
const THICK: f32 = 0.034;
// Metres off between which a cloud's finest wearing is let go, and its
// middling.
const FINE_TO: f32 = 16000.0;
const FINE_GONE: f32 = 30000.0;
const WORN_TO: f32 = 42000.0;
const WORN_GONE: f32 = 64000.0;
// Past this the layer is lost in the air.
const FAR: f32 = 85000.0;
// Metres of the air a kilometre up that hide a cloud all but a third, and
// metres up over which the haze thins by as much.
const HAZE_FAR: f32 = 26000.0;
const HAZE_HIGH: f32 = 5000.0;
// How much of a cloud lost in the haze lets through what is behind it, the
// sky drawn there being the haze's own colour.
const HAZE_SHOWS: f32 = 0.7;
// How high `p` stands over the sea of a round world.
fn above_sea(p: vec3<f32>) -> f32 {
    return length(p - layer[1].xyz) - layer[1].w;
}

// How much of what stands `dist` along `dir` from `eye` the haze hides:
// thick low down and next to none high up, so from high over it the layer
// is seen clear and only a long low line of sight greys it.
fn hazed(eye: vec3<f32>, dir: vec3<f32>, dist: f32) -> f32 {
    var thick = 0.0;
    for (var n = 0; n < 5; n++) {
        let h = above_sea(eye + dir * (dist * f32(n) * 0.25));
        thick += exp(-max(h - 1000.0, -1000.0) / HAZE_HIGH) * select(0.25, 0.125, n == 0 || n == 4);
    }
    return 1.0 - exp(-dist / HAZE_FAR * thick);
}

// How much of the layer at `p` the march draws, `off` metres from `eye`:
// in the air out to its reach, past which `past` draws it; out of it, as the
// ball lets its own cloud go round under the eye (`globe::cloud`).
fn marched_share(eye: vec3<f32>, p: vec3<f32>, off: f32) -> f32 {
    let by_eye = 1.0 - smoothstep(FAR * 0.7, FAR, off);
    let under = normalize(eye - layer[1].xyz);
    let round = layer[1].w * asin(min(length(cross(under, normalize(p - layer[1].xyz))), 1.0));
    let by_ball = 1.0 - smoothstep(overhead[7].x, overhead[7].y, round);
    return mix(by_ball, by_eye, shone[7].w);
}

fn remap(v: f32, lo: f32, hi: f32) -> f32 {
    return clamp((v - lo) / max(hi - lo, 1e-4), 0.0, 1.0);
}

// How full a cloud of a kind may be at each height of the layer, nought at
// its floor to one at its ceiling: `kind` nought is a low flat sheet, a half
// the lumpy middle sort, one a cumulus that towers (Schneider's three
// gradients, run into one another).
fn stands(h: f32, kind: f32) -> f32 {
    // A base is level but not ruled: the cloud comes on over the first
    // tenth and more of the layer. Over less, the undersides were slabs.
    let sheet = smoothstep(0.0, 0.09, h) * (1.0 - smoothstep(0.12, 0.22, h));
    let lumpy = smoothstep(0.0, 0.15, h) * (1.0 - smoothstep(0.28, 0.5, h));
    let towering = smoothstep(0.0, 0.16, h) * (1.0 - smoothstep(0.55, 1.0, h));
    return mix(mix(sheet, lumpy, clamp(kind * 2.0, 0.0, 1.0)), towering, clamp(kind * 2.0 - 1.0, 0.0, 1.0));
}

// The light as it comes to `p` through the air: a cloud far round the
// planet, or high, has the sun higher over its horizon, and the tops stay
// red after the ground has gone into the night.
fn lamp_at(p: vec3<f32>, to_light: vec3<f32>) -> vec3<f32> {
    let dip = sqrt(2.0 * max(above_sea(p), 0.0) / layer[1].w);
    return shone[7].rgb * through_air(dot(to_light, normalize(p - layer[1].xyz)) + dip);
}

// The way out from the planet's middle through `p`.
fn way_of(p: vec3<f32>) -> vec3<f32> {
    let off = p - layer[1].xyz;
    return normalize(overhead[4].xyz * off.x + overhead[5].xyz * off.y - overhead[6].xyz * off.z);
}

// The weather over a place: how much of the sky is cloud there, and of what
// kind (`cloud_map::broken`); and how wet it is, a storm's towers the wettest.
fn weather_at(p: vec3<f32>, q: vec3<f32>) -> vec4<f32> {
    let way = way_of(p);
    let mapped = over(map, map_sampler, way, overhead[0], overhead[1], overhead[2], overhead[3].w);
    let held = holds(way, overhead[1], overhead[2], overhead[3].w);
    let rain = max(mapped.z, overhead[8].x * held);
    let storm = max(mapped.w, overhead[8].y * held);
    let broad = textureSampleLevel(noise, noise_sampler, vec3(q.x / 31000.0, 0.37, q.z / 31000.0), 0.0);
    let patchy = 1.0 - max(mapped.z, overhead[8].z * held);
    let fields = broken(mapped.xy, way, overhead[0], overhead[3].w, patchy);
    // Read from the same broad texel as the rest, and from its cells, which
    // change smoothly, or a field's floor steps at a line.
    let lift = broad.a * 0.1;
    // Thin cover is thinner, or far off its scraps close up into a lattice.
    let cover = fields.x - 0.13 * patchy * (1.0 - smoothstep(0.4, 0.75, fields.x));
    let scraps = clamp(mapped.x + 0.06 + (broad.r - 0.5) * 0.7 * patchy, 0.0, 1.0);
    return vec4(mix(max(cover, 0.0), max(cover, scraps), overhead[4].w), max(fields.y, storm), lift, max(rain, storm));
}

// How many steps of `stride` metres lie between one reading of the weather
// and the next.
fn weather_steps(stride: f32) -> i32 {
    return max(i32(WEATHER_EVERY / max(stride, 1.0)), 1);
}

fn weather_on(p: vec3<f32>) -> vec4<f32> {
    return weather_at(p, carried(p));
}

// How much of a storm the weather `sky_here` is: wet towers.
fn storm_in(sky_here: vec4<f32>) -> f32 {
    return sky_here.w * smoothstep(0.85, 1.0, sky_here.y);
}

// A flash of lightning in the storm cell over `q`, now: most cells dark,
// one in fifty lit for most of a second, brightest at a point inside it. A
// flash is long and soft enough for the frames marched a sixteenth at a time
// to follow it; shorter, it was drawn in squares.
fn struck(q: vec3<f32>) -> f32 {
    let cell = floor(q.xz / 6000.0);
    let beat = sky.w * 1.2;
    let roll = dice3(vec3(cell, floor(beat)));
    if roll.x < 0.98 {
        return 0.0;
    }
    let at = (cell + 0.25 + roll.yz * 0.5) * 6000.0;
    let into = fract(beat);
    let fades = smoothstep(0.0, 0.15, into) * (1.0 - into) * (1.0 - into);
    return fades * exp(-dot(q.xz - at, q.xz - at) / (2200.0 * 2200.0));
}

// Where `p` lies in the drifting layer.
fn carried(p: vec3<f32>) -> vec3<f32> {
    return vec3(p.x - layer[0].z, p.y, p.z - layer[0].w);
}

// How much cloud there is at `p` under the weather `sky_here`, nought to one,
// to a `closeness`: two is the whole of it; one goes without the finest
// wearing of its edges, and nought without the middling too, which is all a
// step far toward the light has to know of the bulk in its way. Between
// them, each wearing comes on by degrees.
fn cloud(p: vec3<f32>, closeness: f32, sky_here: vec4<f32>) -> f32 {
    let q = carried(p);
    // Not all at one height: a field of cloud stands a little higher or
    // lower than the next, by up to a tenth of the layer. On one floor to
    // the horizon they were a ceiling.
    let h = (above_sea(p) - layer[0].x) / (layer[0].y - layer[0].x) - sky_here.z;
    if h <= 0.0 || h >= 1.0 {
        return 0.0;
    }
    // A storm's towers spread at the top of the layer into an anvil.
    let anvil = storm_in(sky_here) * smoothstep(0.72, 0.86, h) * (1.0 - smoothstep(0.93, 1.0, h));
    let room = max(stands(h, sky_here.y), anvil * 0.8);
    let cover = mix(sky_here.x, 1.0, anvil * 0.12);
    if room <= 0.0 || cover <= 0.0 {
        return 0.0;
    }
    // The shape is read as it rises through the noise, so a cloud swells
    // and thins as it goes rather than sliding by as one fixed thing.
    let rising = vec3(0.0, sky.w * 5.0, 0.0);
    // Schneider's base shape (`clouds::texel`), by how full a cloud of this
    // kind may be at this height.
    // Pushed about by the same noise read much broader and turned, or seen
    // from high over it tiles the whole floor in one pattern.
    let turned = vec3(q.x * 0.8 - q.z * 0.6, q.y * 0.5, q.x * 0.6 + q.z * 0.8);
    let broad = textureSampleLevel(noise, noise_sampler, turned / (SHAPE * 6.7) + vec3(0.31, 0.77, 0.13), 0.0);
    let bent = (broad.gba - 0.5) * SHAPE * 0.6;
    let read = textureSampleLevel(noise, noise_sampler, (q + rising + bent) / SHAPE, 0.0);
    let base = read.r * room * mix(1.0, 0.6 + 0.8 * broad.r, overhead[4].w);
    // And only what stands above the weather's level is cloud, thinner the
    // less cover there is.
    var d = remap(base, 1.0 - cover, 1.0) * cover;
    if d <= 0.0 {
        return 0.0;
    }
    // The edges are worn by cells at two sizes, each a third of the last:
    // into wisps low down, where the air is still, and into round billows
    // above, where it is rising (the cells turned inside out with height).
    // Thicker toward the top, where the droplets have had furthest to grow.
    let grown = mix(0.55, 1.25, smoothstep(0.0, 0.6, h));
    // Taken down to about what the wearing would have left of it: counted
    // whole, the bulk in the light's way is twice what is there.
    let bulk = smoothstep(0.0, 0.22, d * 0.42);
    if closeness <= 0.0 {
        return bulk * grown;
    }
    let drift = vec3(sky.w * 3.0, -sky.w * 8.0, 0.0);
    let middling = textureSampleLevel(noise, noise_sampler, (q + drift) / (DETAIL * 3.1) + vec3(0.17, 0.53, 0.71), 0.0).gba;
    let lumps = middling.x * 0.625 + middling.y * 0.25 + middling.z * 0.125;
    // Worn deep by the larger cells, so a cloud's side is knobs a hundred
    // metres across with clefts between.
    d = remap(d, mix(lumps, 1.0 - lumps, clamp(h * 4.0, 0.0, 1.0)) * 0.52 * (1.0 - 0.8 * shone[3].z), 1.0);
    if closeness > 1.0 && d > 0.0 {
        let small = textureSampleLevel(noise, noise_sampler, (q + drift * 1.7) / DETAIL, 0.0).gba;
        let wear = small.x * 0.625 + small.y * 0.25 + small.z * 0.125;
        d = remap(d, mix(wear, 1.0 - wear, clamp(h * 6.0, 0.0, 1.0)) * 0.3 * (1.0 - shone[3].z) * min(closeness - 1.0, 1.0), 1.0);
    }
    // A cloud has an edge: within a few metres of it the air is clear and
    // the cloud is cloud. In soft weather it comes on slowly.
    d = smoothstep(0.0, mix(0.22, 0.6, shone[3].z), d);
    return mix(bulk, d, min(closeness, 1.0)) * grown;
}

// Henyey and Greenstein's lobe: how light is thrown round a droplet, mostly
// on the way it was going for `g` near one.
fn lobe(along: f32, g: f32) -> f32 {
    return (1.0 - g * g) / (4.0 * PI * pow(1.0 + g * g - 2.0 * g * along, 1.5));
}

// A cloud droplet throws light hard forward, a little back, and the rest all
// round: a narrow lobe for the glare round the sun, a broad one for the
// brightness of the whole sunward sky, and a back one.
fn thrown(along: f32, spread: f32) -> f32 {
    let narrow = lobe(along, 0.92 * spread);
    let broad = lobe(along, 0.6 * spread);
    let back = lobe(along, -0.3 * spread);
    return mix(back, mix(broad, narrow, 0.22), 0.72);
}

fn dice3(c: vec3<f32>) -> vec3<f32> {
    let h = vec3(
        dot(c, vec3(127.1, 311.7, 74.7)),
        dot(c, vec3(269.5, 183.3, 246.1)),
        dot(c, vec3(113.5, 271.9, 124.6)),
    );
    return fract(sin(h) * 43758.5453);
}

// The night sky along `dir`: stars, a few bright and most faint, each with a
// colour and a twinkle of its own, and the Milky Way as a faint band of
// uneven light. They turn with the hours about the axis the sun goes round.
fn night_sky(dir: vec3<f32>) -> vec3<f32> {
    // Deep space's own (`backdrop.wesl`) takes its place out of the air.
    let shine = max(shone[0].w, shone[4].w) * (1.0 - shone[5].w);
    if shine <= 0.0 {
        return vec3(0.0);
    }
    // Rodrigues: `dir` turned back about the axis by how far the sky has
    // gone round, so the stars are fixed to the sky and not to the ground.
    let axis = shone[1].xyz;
    let c = cos(-shone[1].w);
    let s = sin(-shone[1].w);
    let fixed = dir * c + cross(axis, dir) * s + axis * dot(axis, dir) * (1.0 - c);
    // One star to a cell of a lattice the sky is cut by, where the cell has
    // one at all.
    let cells = fixed * 150.0;
    let cell = floor(cells);
    let roll = dice3(cell);
    let place = cell + 0.25 + 0.5 * dice3(cell + 17.0);
    let off = length(cells - place);
    // Few bright, most faint: brightness falls off steeply down the roll.
    let bright = pow(roll.x, 14.0) * 1.6 + pow(roll.x, 5.0) * 0.12;
    let twinkle = 0.8 + 0.2 * sin(sky.w * (2.0 + 5.0 * roll.y) + roll.z * 40.0);
    let tint = mix(vec3(0.75, 0.84, 1.0), vec3(1.0, 0.86, 0.68), roll.z);
    let star = tint * bright * twinkle * (1.0 - smoothstep(0.05, 0.16, off));
    // The Milky Way: a band round the sky, brighter in clumps.
    let across = dot(fixed, normalize(vec3(0.42, 0.55, 0.72)));
    let clumps = textureSampleLevel(noise, noise_sampler, fixed * 1.3 + vec3(0.2, 0.6, 0.1), 0.0).r;
    let band = exp(-across * across * 22.0) * (0.25 + 0.75 * clumps * clumps);
    // Fainter low down, through more air.
    // High enough there is none to look through.
    let clear = max(smoothstep(0.0, 0.25, dir.y), saturate(max(shone[0].w, shone[4].w) / 40.0));
    // The band is not raised as the stars are out of the air: as bright as
    // they, it greyed the whole of space.
    return (star * 800.0 * shine + vec3(0.7, 0.78, 1.0) * band * 70.0 * min(shine, 6.0)) * clear;
}

// The moon along `dir`, with its phase: a ball lit from where `sun` stands,
// the dark of it faintly lit by the Earth. The fourth is how much of what
// lies behind it the moon hides.
fn moon_disk(dir: vec3<f32>) -> vec4<f32> {
    let to_moon = shone[4].xyz;
    let near = dot(dir, to_moon);
    if near < cos(MOON * 1.2) {
        return vec4(0.0);
    }
    // Where on the moon's face the line of sight lands, across and up, the
    // edge at one.
    let across = normalize(cross(vec3(0.0, 1.0, 0.0), to_moon));
    let up = cross(to_moon, across);
    let on = vec2(dot(dir, across), dot(dir, up)) / sin(MOON);
    let out = dot(on, on);
    let edge = 1.0 - smoothstep(0.92, 1.0, out);
    if edge <= 0.0 {
        return vec4(0.0);
    }
    // The face of a ball there, turned toward the eye.
    let faces = across * on.x + up * on.y - to_moon * sqrt(max(1.0 - out, 0.0));
    let sunlit = smoothstep(-0.02, 0.1, dot(faces, shone[5].xyz));
    // Its seas, darker.
    let seas = textureSampleLevel(noise, noise_sampler, vec3(on * 0.35 + 0.5, 0.21), 0.0).r;
    let ground = vec3(0.92, 0.9, 0.84) * mix(0.62, 1.0, smoothstep(0.3, 0.7, seas));
    return vec4(ground * (sunlit * 760.0 + 6.0) * edge, edge);
}


// The layer along `dir` from `eye`, lit, as the picture shows it (exposed):
// what of the light from behind it lets through in alpha.
fn march(eye: vec3<f32>, dir: vec3<f32>, jitter: f32) -> vec4<f32> {
    if shone[0].w > 1.5 {
        return vec4(0.0);
    }
    // The layer is a shell round the world, so far off it comes down to the
    // horizon and a cloud there is seen from the side. From under it the
    // line of sight climbs into it; from over it, as from the city, it comes
    // down onto the tops; and from inside it starts where the eye is.
    let from_middle = eye - layer[1].xyz;
    let rise = length(from_middle);
    let above = rise - layer[1].w;
    let mu = dot(dir, from_middle / rise);
    let base = meets(rise, mu, above, layer[0].x, layer[1].w);
    let top = meets(rise, mu, above, layer[0].y, layer[1].w);
    var enter = 0.0;
    var out = 0.0;
    if above < layer[0].x {
        // Under it, a line of sight that meets the ground first never
        // climbs into it.
        let ground = meets(rise, mu, above, 0.0, layer[1].w);
        if ground.z > 0.0 && ground.x > 0.0 {
            return vec4(0.0);
        }
        enter = base.y;
        out = top.y;
    } else {
        if above > layer[0].y {
            if top.z <= 0.0 || top.y < 0.0 {
                return vec4(0.0);
            }
            enter = top.x;
        }
        // Out through the base, if the line of sight goes down to it, or
        // else up out of the top.
        out = select(top.y, base.x, base.z > 0.0 && base.x > 0.0);
    }
    if enter < 0.0 {
        return vec4(0.0);
    }
    let to_light = normalize(shone[2].xyz);
    let along = dot(dir, to_light);
    let haze = hazed(eye, dir, enter);
    // Toward the sun the air glows with it, low sun or high.
    let toward_sun = shone[0].rgb * (0.05 + 0.25 * pow(max(along, 0.0), 8.0));
    let air = (sky.rgb * 0.9 + toward_sun) / PI * mix(vec3(1.0), vec3(1.2, 1.1, 1.0), haze);
    let near = marched_share(eye, eye + dir * enter, enter);
    // Past the march's reach the layer goes on to the horizon, where the
    // ball does not draw it for the eye low in the air.
    var beyond = 0.0;
    var heaped = 0.5;
    if near < 1.0 && shone[7].w > 0.0 {
        let found = past(eye, dir, enter, out, to_light);
        beyond = shone[7].w * found.x;
        heaped = found.y;
    }
    // Seen from over it the far layer's tops are in the sun; from under it,
    // its grey base.
    var far_lit = vec3(0.0);
    if beyond > 0.0 {
        let sun_up = dot(normalize(eye + dir * enter - layer[1].xyz), to_light);
        let tops = lamp_at(eye + dir * enter, to_light) * 0.55 * max(sun_up, 0.0) * mix(0.45, 1.1, heaped) + sky.rgb * 0.6 / PI;
        let base = (sky.rgb * 0.55 + shone[0].rgb * 0.05 * max(sun_up, 0.0)) / PI;
        far_lit = select(base, tops, above > layer[0].y) * shone[6].rgb;
    }
    let far_seen = (far_lit * (1.0 - haze) + air * haze * (1.0 - HAZE_SHOWS)) * beyond;
    let far_shown = beyond * (1.0 - haze * HAZE_SHOWS);
    if near <= 0.0 {
        return vec4(far_seen * frame[8].w, far_shown);
    }
    let leave = min(out, enter + 14000.0);
    // Fewer steps, and fewer toward the light, the further off the cloud:
    // it is small in the picture there, and hazed.
    let afar = smoothstep(6000.0, 22000.0, enter);
    // Marched a sixteenth of the pixels a frame, it can take twice the steps.
    let steps = i32(mix(f32(STEPS), 16.0, afar) * max(frame[10].w * 0.5, 1.0));
    // How many steps toward the light is not a whole number: the last
    // counts for a part of itself, or each drop shows as a line across the
    // sky. And fewer still as the air between takes the shading away.
    let shades = mix(mix(f32(SHADES), 3.0, afar), 1.0, smoothstep(0.5, 0.9, haze));
    // And longer ones, to cross as much of the cloud in the fewer.
    let reach = mix(1.0, 3.0, afar);
    let stride = (leave - enter) / f32(steps);
    // How finely a cloud's edges are worn falls off the same way, the
    // finest wearing first.
    let closeness = 2.0 - smoothstep(FINE_TO, FINE_GONE, enter) - smoothstep(WORN_TO, WORN_GONE, enter);
    var through = 1.0;
    let begin = enter + jitter * stride;
    let span = f32(weather_steps(stride)) * stride;
    var t = begin;
    var lit = vec3(0.0);
    var clear_behind = false;
    // Which reading of the weather `from_here` is, by its place along the line.
    var reading = 0.0;
    var from_here = weather_on(eye + dir * begin);
    var to_there = weather_on(eye + dir * (begin + span));
    // Clear air is crossed at twice the stride by the bulk alone; a hit goes
    // back a stride and marches fine until `SETTLES` steps find nothing
    // (Schneider 2015).
    var fine_left = 0;
    for (var i = 0; i < steps * 2 && t < leave; i++) {
        let at = floor((t - begin) / span);
        if at != reading {
            if at == reading + 1.0 {
                from_here = to_there;
                to_there = weather_on(eye + dir * (begin + (at + 1.0) * span));
            } else if at == reading - 1.0 {
                to_there = from_here;
                from_here = weather_on(eye + dir * (begin + at * span));
            } else {
                from_here = weather_on(eye + dir * (begin + at * span));
                to_there = weather_on(eye + dir * (begin + (at + 1.0) * span));
            }
            reading = at;
        }
        // No cover nor storm at either end of the span: no cloud in it. Fine
        // marching is kept, or a cloud just past the span sends the coarse
        // step back into it again and again.
        let storms = max(from_here.w, to_there.w) > 0.0 && max(from_here.y, to_there.y) > 0.85;
        if max(from_here.x, to_there.x) <= 0.0 && !storms {
            t = begin + (at + 1.0) * span + stride * 0.01;
            clear_behind = true;
            continue;
        }
        var p = eye + dir * t;
        // The weather a step reads is the one toward the light reads too:
        // the light's steps stay within a texel of the map and the broad
        // noise.
        let here = mix(from_here, to_there, clamp((t - begin) / span - at, 0.0, 1.0));
        if fine_left == 0 {
            if cloud(p, 0.0, here) <= 0.0 {
                t += stride * 2.0;
                clear_behind = true;
                continue;
            }
            fine_left = SETTLES;
            t = max(t - stride, begin);
            continue;
        }
        t += stride;
        var d = cloud(p, closeness, here);
        if d <= 0.0 {
            fine_left -= 1;
            clear_behind = true;
            continue;
        }
        fine_left = SETTLES;
        // Come on out of the clear, the cloud's face stands somewhere in the
        // step behind: looked for half a step back, or it is speckled.
        if clear_behind {
            clear_behind = false;
            let face = p - dir * (stride * 0.5);
            let found = cloud(face, closeness, here);
            if found > 0.0 {
                p = face;
                d = found;
            }
        }
        let high = above_sea(p);
        let height = clamp((high - layer[0].x) / (layer[0].y - layer[0].x), 0.0, 1.0);
        let lamp = lamp_at(p, to_light);
        // How much cloud lies between here and the light: steps that
        // lengthen as they go, the first fine and near, the last a long
        // one for the shadow of the cloud's whole bulk.
        var shade = 0.0;
        var gone = 0.0;
        for (var s = 0; s < SHADES; s++) {
            let counts = clamp(shades - f32(s), 0.0, 1.0);
            if counts <= 0.0 {
                break;
            }
            let pace = 34.0 * reach * pow(1.95, f32(s));
            shade += cloud(p + to_light * (gone + pace * 0.5), select(0.0, min(closeness, 1.0), s < 2), here) * pace * counts;
            gone += pace;
        }
        let depth = shade * THICK * 0.8;
        // Light scattered once, and twice, and again: each time round it
        // has come through as if the cloud were thinner, counts for less,
        // and has forgotten more of which way it was going (Wrenninge's
        // octaves, as Hillaire has them).
        var scattered = 0.0;
        var thin = 1.0;
        var worth = 1.0;
        var keeps = 1.0;
        for (var o = 0; o < 3; o++) {
            scattered += worth * exp(-depth * thin) * thrown(along, keeps);
            thin *= 0.3;
            worth *= 0.56;
            keeps *= 0.55;
        }
        // The powder term: at an edge turned to the light there has been
        // little cloud yet to scatter light in toward the eye, so new
        // edges are darker than the body behind them, seen from the sun's
        // side, and creases show.
        let powder = 1.0 - exp(-(d * 3.0 + depth * 1.6));
        // Schneider's chance of light scattered in toward the eye (*Nubis*,
        // 2017): least in a top's thin skin and low in the base, so billows
        // and the creases between them read, not one flat white.
        let skin = 0.05 + pow(clamp(d, 0.0, 1.0), mix(0.5, 2.0, smoothstep(0.3, 0.85, height)));
        let lifted = pow(mix(0.1, 1.0, remap(height, 0.07, 0.14)), 0.8);
        let away = clamp(0.5 - along * 0.5, 0.0, 1.0);
        let sugared = mix(1.0, powder, 0.3 * away + 0.1) * mix(1.0, skin * lifted, 0.55 * away + 0.15);
        // The sky's own light: blue from above on their tops, and grey from
        // the ground and sea under their bases, less of either deep inside.
        let above = sky.rgb * mix(0.25, 1.0, height);
        let below = dot(sky.rgb, vec3(0.3, 0.5, 0.2)) * vec3(0.42, 0.44, 0.46) * (1.0 - height) * 0.95;
        let from_sky = (above + below) * 1.9 / PI * exp(-depth * 0.1);
        // A rain cloud's base is dark: it is thick with drops that take
        // light and give little back, darkest low down.
        let sodden = 1.0 - max(shone[3].y, here.w) * 0.72 * (1.0 - smoothstep(0.0, 0.7, height));
        // Lightning lights the cloud round it from inside.
        let flash = vec3(0.75, 0.8, 1.0) * LIGHTNING * storm_in(here) * struck(carried(p));
        let glow = (lamp * scattered * sugared * SUNLIT + from_sky) * sodden * shone[6].rgb + flash;
        // Hillaire's integration: what a step scatters, taken over the
        // step as the light dies through it, so thick cloud and long steps
        // do not come out too bright.
        let dies = d * THICK;
        let passes = exp(-dies * stride);
        lit += through * glow * (1.0 - passes);
        through *= passes;
        if through < 0.015 {
            through = 0.0;
            break;
        }
    }
    // Under the layer, rain falls in shafts from the wet cloud over the
    // last stretch before the line of sight reaches it, grey in the sky's
    // light, and stands in front of the cloud it falls from.
    if above < layer[0].x {
        let start = max(enter - 5000.0, 0.0);
        let shaken = 0.5;
        let pace = (enter - start) / f32(SHAFTS);
        let grey = vec3(dot(sky.rgb, vec3(0.3, 0.5, 0.2))) * 0.5 / PI * shone[6].rgb;
        var rained = vec3(0.0);
        var clear = 1.0;
        let apart = weather_steps(pace);
        var wet_here = vec4(0.0);
        var wet_there = weather_on(eye + dir * (start + shaken * pace));
        for (var r = 0; r < SHAFTS; r++) {
            if r % apart == 0 {
                wet_here = wet_there;
                wet_there = weather_on(eye + dir * (start + (f32(r + apart) + shaken) * pace));
            }
            let p = eye + dir * (start + (f32(r) + shaken) * pace);
            let q = carried(p);
            let here = mix(wet_here, wet_there, f32(r % apart) / f32(apart));
            if here.w <= 0.05 {
                continue;
            }
            // Rain falls only from cloud: what of it stands over this place,
            // low in the layer where the drops leave it.
            let up = normalize(p - layer[1].xyz);
            let base = layer[1].xyz + up * (layer[1].w + mix(layer[0].x, layer[0].y, 0.18));
            let over = cloud(base, 0.0, here);
            let streak = textureSampleLevel(noise, noise_sampler, vec3(q.x / 900.0, 0.71, q.z / 900.0), 0.0).r;
            let falls = here.w * smoothstep(0.05, 0.4, over) * mix(0.4, 1.0, streak);
            let passes = exp(-falls * RAIN * pace);
            rained += clear * grey * (1.0 - passes);
            clear *= passes;
        }
        lit = rained + clear * lit;
        through *= clear;
    }
    // Far off they take the colour of the air they are seen through, and at
    // the last are lost in it, the sky behind them standing for the haze.
    let cover = 1.0 - through;
    let seen = lit * (1.0 - haze) + air * cover * haze * (1.0 - HAZE_SHOWS);
    let shown = cover * (1.0 - haze * HAZE_SHOWS);
    return vec4((seen * near + far_seen * (1.0 - near)) * frame[8].w, shown * near + far_shown * (1.0 - near));
}

// How much of what is behind it the layer hides where a line of sight comes
// to it from `enter` to `out` past the march's reach, and how far what is
// seen there is heaped toward the light: as much as the weather there hides
// from above (`cloud_map::seen`), more for the long way through it seen from
// the side, and that in heaps and gaps as far off as a pixel can hold them.
fn past(eye: vec3<f32>, dir: vec3<f32>, enter: f32, out: f32, to_light: vec3<f32>) -> vec2<f32> {
    let p = eye + dir * enter;
    let q = carried(p);
    let here = weather_at(p, q);
    let side = f32(textureDimensions(seen_table).x);
    let share = textureSampleLevel(seen_table, seen_table_sampler, (here.xy * (side - 1.0) + 0.5) / side, 0.0).x;
    let through = clamp((out - enter) / (layer[0].y - layer[0].x), 1.0, 12.0);
    let hides = 1.0 - pow(1.0 - min(share, 0.98), pow(through, 0.3));
    let f = heap(q);
    let toward = heap(q + to_light * 1500.0);
    let cut = smoothstep(0.96 - hides, 1.2 - hides, f) * smoothstep(0.0, 0.05, hides);
    let blurred = smoothstep(FAR * 1.4, FAR * 3.0, enter);
    return vec2(mix(cut, hides, blurred), mix(clamp(0.5 + (f - toward) * 1.6, 0.0, 1.0), 0.5, blurred));
}

// How high the far layer is heaped over `q`, nought to one.
fn heap(q: vec3<f32>) -> f32 {
    let turned = vec2(q.x * 0.8 - q.z * 0.6, q.x * 0.6 + q.z * 0.8);
    return textureSampleLevel(noise, noise_sampler, vec3(turned.x / 21000.0, 0.63, turned.y / 21000.0), 0.0).r * 0.75
        + textureSampleLevel(noise, noise_sampler, vec3(q.x / 6700.0, 0.18, q.z / 6700.0), 0.0).r * 0.25;
}

// How much of the light the layer lets through along the line toward it
// that crosses the shadow's square at its texel `pixel`: the whole of the
// layer on that line, for what lies under it.
fn shadow_of(pixel: vec2<f32>, middle: vec3<f32>, reach: f32) -> f32 {
    let toward = frame[12].xyz;
    let across = (pixel / frame[13].w) * 2.0 - 1.0;
    let x = middle + (frame[13].xyz * across.x + frame[14].xyz * across.y) * reach;
    let up = normalize(x - layer[1].xyz);
    let climb = dot(toward, up);
    if climb < 0.03 || shone[0].w > 1.5 {
        return 1.0;
    }
    // Back down the line to under the layer, and up through it from there.
    let start = x - toward * max(above_sea(x) + 100.0, 0.0) / climb;
    let from_middle = start - layer[1].xyz;
    let rise = length(from_middle);
    let above = rise - layer[1].w;
    let mu = dot(toward, from_middle / rise);
    let enter = max(meets(rise, mu, above, layer[0].x, layer[1].w).y, 0.0);
    let leave = meets(rise, mu, above, layer[0].y, layer[1].w).y;
    if leave <= enter {
        return 1.0;
    }
    let steps = 12;
    let stride = (leave - enter) / f32(steps);
    var depth = 0.0;
    let every = weather_steps(stride);
    var from_here = vec4(0.0);
    var to_there = weather_on(start + toward * (enter + 0.5 * stride));
    for (var i = 0; i < steps; i++) {
        if i % every == 0 {
            from_here = to_there;
            to_there = weather_on(start + toward * (enter + (f32(i + every) + 0.5) * stride));
        }
        let p = start + toward * (enter + (f32(i) + 0.5) * stride);
        depth += cloud(p, 1.0, mix(from_here, to_there, f32(i % every) / f32(every))) * stride;
    }
    return exp(-depth * THICK * 0.8);
}
