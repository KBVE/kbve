// A planet seen from out of the air (`space.rs`), drawn from its `Surface`:
// land from the map's picture or from noise, seas or none, cloud or dust,
// craters, ice, and its air's glow round the rim. Drawn twice: the ball, and
// a shell a little wider for the air past its edge.

import bevy_pbr::{
    render::forward_io::VertexOutput,
    render::mesh_view_bindings::{view, globals},
    render::view_transformations::depth_ndc_to_view_z,
    prepass::utils::prepass_depth,
};
import package::rentearth::cloud_map::{over, over_from, holds, broken, turned, lump, reddened, meets};
import package::rentearth::terrain::land_afar::{WIDEST, STOOD, SLOPED, SOUNDED, whole_at, uphill, breakup, rugged_of, mottled, sea_wind, sea_slope2, ruffled, glint};

struct Look {
    // Middle and drawn radius; the world's axes along the planet's, with
    // how high the eye is over it, if it is near, the light of its night side,
    // and metres off from which it is drawn whatever the last says; toward the
    // sun with its lux; x: land picture in, y: this is the shell, z: the
    // sky's own air (`sky.rs`) is drawn round this one, so its glow is not;
    // w: under one, laid that much at least over the world's ground.
    centre: vec4<f32>,
    east: vec4<f32>,
    up: vec4<f32>,
    north: vec4<f32>,
    sun: vec4<f32>,
    flags: vec4<f32>,
    // Toward the moon, with its lux.
    moon: vec4<f32>,
}

struct Surface {
    // x: seas, y: craters, z: canyons, w: seed.
    kind: vec4<f32>,
    // Lowland, highland and canyon floor; w unused.
    low: vec4<f32>,
    high: vec4<f32>,
    accent: vec4<f32>,
    deep: vec4<f32>,
    shallows: vec4<f32>,
    // w: |latitude's sine| the caps start at.
    ice: vec4<f32>,
    // w: how thick the air glows.
    air: vec4<f32>,
    dusk: vec4<f32>,
    // w: cover's threshold, higher for less.
    cloud: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> look: Look;
// The land's picture: longitude across from the west, latitude down from the
// north pole; alpha the height about the sea, the shore at a half.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var whole: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var whole_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> surface: Surface;
// The planet's cloud map, and the frame's word on it (`cloud_map.rs`).
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var clouds: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var clouds_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var<storage, read> overhead: array<vec4<f32>, 9>;
// The layer seen from above, by cover and kind (`cloud_map::seen`): how much
// ground it hides, how much light it stops there, and the fine noise's level
// that hides as much.
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var seen: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var seen_sampler: sampler;
// The land about the point under the eye (`afar.rs`): the pictures, colour
// as the whole's over slope along their right and up, and where each lies.
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var near_one: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var near_two: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var near_three: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(12) var near_four: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(13) var near_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(14) var<storage, read> nearby: array<vec4<f32>, 12>;

const PI: f32 = 3.14159265;
const SHELL: f32 = 0.025;
// How much of the air there is the haze before the ball is drawn with.
const HAZED: f32 = 0.95;
const NIGHT_TINT: vec3<f32> = vec3(0.6, 0.75, 1.0);
// Metres off the eye within which what the world draws stands in front of
// the ball laid over it: the ship, the city's towers.
const KEEP: f32 = 5000.0;
// Metres to a pixel over which a planet's clouds give way to its weather.
const AFAR_FROM: f32 = 600.0;
const AFAR_TO: f32 = 2000.0;
// So no octave of noise lies along the last's lattice.
const TURN: mat3x3<f32> = mat3x3(0.36, 0.48, -0.8, -0.8, 0.6, 0.0, 0.48, 0.64, 0.6);
// The mapped planet's true radius: its picture is of it alone.
const EARTH: f32 = 6371000.0;

fn hash(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3(127.1, 311.7, 74.7))) * 43758.5453);
}

fn hash3(p: vec3<f32>) -> vec3<f32> {
    return vec3(hash(p), hash(p + vec3(19.1, 7.3, 3.7)), hash(p + vec3(5.9, 41.3, 23.1)));
}

fn noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(mix(hash(i), hash(i + vec3(1.0, 0.0, 0.0)), u.x),
                mix(hash(i + vec3(0.0, 1.0, 0.0)), hash(i + vec3(1.0, 1.0, 0.0)), u.x), u.y);
    let b = mix(mix(hash(i + vec3(0.0, 0.0, 1.0)), hash(i + vec3(1.0, 0.0, 1.0)), u.x),
                mix(hash(i + vec3(0.0, 1.0, 1.0)), hash(i + vec3(1.0, 1.0, 1.0)), u.x), u.y);
    return mix(a, b, u.z);
}

fn fbm(p: vec3<f32>) -> f32 {
    return fbm_of(p, 5);
}

fn fbm_of(p: vec3<f32>, octaves: i32) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var q = p;
    for (var n = 0; n < octaves; n++) {
        sum += noise(q) * amp;
        q = q * 2.03 + vec3(17.0, 31.0, 7.0);
        amp *= 0.5;
    }
    return sum;
}

fn planetward(n: vec3<f32>) -> vec3<f32> {
    return normalize(look.east.xyz * n.x + look.up.xyz * n.y - look.north.xyz * n.z);
}

// The cloud over `way`: x how much of the light it stops, y how thick it is.
fn cloud(way: vec3<f32>, foot: f32, faces: f32) -> vec2<f32> {
    let metres = foot * overhead[3].w;
    let afar = smoothstep(AFAR_FROM, AFAR_TO, metres);
    var read = vec2(0.0);
    if afar < 1.0 {
        read = cloud_near(way, foot, faces);
    }
    if afar > 0.0 {
        read = mix(read, cloud_afar(way, foot), afar);
    }
    // Round the player the layer flown through draws this same cloud, and
    // the ball's own would lie flat under it.
    let layer = overhead[7];
    if look.flags.z > 0.5 && layer.z > 0.0 {
        read.x *= mix(1.0, smoothstep(layer.x, layer.y, length(way - overhead[1].xyz) * overhead[3].w), layer.z);
        read.x *= 1.0 - layer.w;
    }
    return read;
}

// The weather of the planet as a whole, where a pixel is too wide for its
// clouds one by one: the map's, torn finer as far as the pixel can hold.
fn cloud_afar(way: vec3<f32>, foot: f32) -> vec2<f32> {
    let here = select(0.0, overhead[1].w, look.flags.z > 0.5);
    let wide = log2(max(foot * f32(textureDimensions(clouds).x) / (0.5 * PI), 1.0));
    let mapped = over_from(clouds, clouds_sampler, way, overhead[0], vec4(overhead[1].xyz, here), overhead[2], overhead[3].w, wide);
    var q = way * vec3(1.0, 1.6, 1.0) * 130.0 + surface.kind.w;
    var torn = 0.0;
    var freq = 130.0;
    var amp = 0.5;
    for (var n = 0; n < 6; n++) {
        let shown = 1.0 - smoothstep(0.2, 0.6, foot * freq);
        if shown <= 0.0 {
            break;
        }
        torn += (noise(q + torn * 2.0) - 0.5) * amp * shown;
        q = TURN * q * 2.07;
        freq *= 2.07;
        amp *= 0.7;
    }
    let full = mapped.x + torn * (0.2 + 1.8 * mapped.x * (1.0 - mapped.x)) * smoothstep(0.0, 0.1, mapped.x);
    let cover = smoothstep(0.32, 0.82, full) * 0.96;
    return vec2(cover, cover * (0.45 + 0.55 * smoothstep(0.35, 1.15, full + torn * 0.4)));
}

// Where is the map's; within a texel of it the fine breakup the map is too
// coarse to hold, as much of it and as thick as the layer flown through
// shows from above, down to what a pixel `foot` (in radii) can still show.
// More is hidden the less it `faces` the eye, seen through from the side.
fn cloud_near(way: vec3<f32>, foot: f32, faces: f32) -> vec2<f32> {
    let here = select(0.0, overhead[1].w, look.flags.z > 0.5);
    let mapped = over(clouds, clouds_sampler, way, overhead[0], vec4(overhead[1].xyz, here), overhead[2], overhead[3].w);
    let held = holds(way, vec4(overhead[1].xyz, here), overhead[2], overhead[3].w);
    let metres = foot * overhead[3].w;
    let read = broken(mapped.xy, way, overhead[0], overhead[3].w, 1.0 - max(mapped.z, overhead[8].z * held));
    let side = f32(textureDimensions(seen).x);
    let from_above = textureSampleLevel(seen, seen_sampler, (read * (side - 1.0) + 0.5) / side, 0.0);
    if from_above.y < 0.002 {
        return vec2(0.0);
    }
    // The lower the line of sight, the more of the gaps their height hides,
    // and the level the heaps below stand over for as much.
    let full = min(max(from_above.x, smoothstep(0.2, 0.65, read.x) * 0.85), 0.97);
    let share = 1.0 - pow(1.0 - full, pow(max(faces, 0.12), -0.7));
    let level = 0.469 + 0.065 * log((1.0 - share) / max(share, 0.002));
    // Heaps some kilometres across, as the layer flown through is seen in,
    // of as many sizes as a pixel can hold.
    let p = turned(way, overhead[0].xyz, -overhead[0].w) * overhead[3].w;
    let warp = vec3(lump(p / 9000.0 + 3.1), lump(p / 9000.0 + 17.7), lump(p / 9000.0 + 31.3)) - 0.5;
    var q = p / 3800.0 + warp * 1.6;
    var wave = 3800.0;
    var amp = 0.43;
    var fine = 0.0;
    for (var n = 0; n < 4; n++) {
        fine += (0.5 + (lump(q) - 0.5) * (1.0 - smoothstep(0.25, 0.6, metres / wave))) * amp;
        q = TURN * q * 2.07 + vec3(11.0, 5.0, 23.0);
        wave *= 0.483;
        amp *= 0.6;
    }
    // Short of the level by more than the billows below can add: clear.
    if metres < 700.0 && fine + 0.12 < level - 0.05 {
        return vec2(0.0);
    }
    q = p / 2600.0 + warp * 2.0;
    wave = 2600.0;
    amp = 0.075;
    // Billowed: heaped tops with creases between, as cumulus seen from above.
    for (var n = 0; n < 5; n++) {
        let shown = 1.0 - smoothstep(0.25, 0.6, metres / wave);
        if shown <= 0.0 {
            break;
        }
        fine += (abs(lump(q) * 2.0 - 1.0) - 0.28) * amp * shown;
        q = TURN * q * 2.07 + vec3(11.0, 5.0, 23.0);
        wave *= 0.483;
        amp *= 0.6;
    }
    let soft = 0.012 + clamp(foot * 40.0, 0.0, 0.03);
    // Too fine for the pixel, as much of it as there is.
    let lost = smoothstep(700.0, 2600.0, metres);
    let cover = mix(smoothstep(level - soft, level + soft, fine), share, lost) * from_above.y;
    return vec2(cover, from_above.y * mix(smoothstep(level - soft, level + 0.08, fine), share, lost));
}

// A way along the planet's axes, along the world's: `planetward` undone.
fn worldward(p: vec3<f32>) -> vec3<f32> {
    return vec3(dot(p, look.east.xyz), dot(p, look.up.xyz), -dot(p, look.north.xyz));
}

// `worldward` undone, for what is not a way.
fn planetspan(p: vec3<f32>) -> vec3<f32> {
    return look.east.xyz * p.x + look.up.xyz * p.y - look.north.xyz * p.z;
}

struct Ground {
    colour: vec3<f32>,
    over: f32,
    // The way up the land, stood up for the light, and how steep it truly is.
    uphill: vec3<f32>,
    steep: f32,
    // Metres across a texel of what it is read from.
    texel: f32,
}

// Picture `k` of those nearby at `uv`, its layer `layer`.
fn picture(k: i32, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, layer: i32) -> vec4<f32> {
    switch k {
        case 0: { return textureSampleGrad(near_one, near_sampler, uv, layer, dx, dy); }
        case 1: { return textureSampleGrad(near_two, near_sampler, uv, layer, dx, dy); }
        case 2: { return textureSampleGrad(near_three, near_sampler, uv, layer, dx, dy); }
        default: { return textureSampleGrad(near_four, near_sampler, uv, layer, dx, dy); }
    }
}

// The land along `way`, which moves `dx` and `dy` across a pixel `foot`
// metres long: from the finest picture there is of it, each giving way to the
// next toward its edge.
fn land_at(way: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, foot: f32) -> Ground {
    var out: Ground;
    var left = 1.0;
    for (var n = 0; n < 4; n++) {
        let toward = nearby[n * 3];
        let right = nearby[n * 3 + 1];
        let up = nearby[n * 3 + 2];
        let ahead = dot(way, toward.xyz);
        if toward.w <= 0.0 || ahead <= 0.0 {
            continue;
        }
        let at = vec2(dot(way, right.xyz), dot(way, up.xyz)) / ahead;
        let rim = max(abs(at.x), abs(at.y)) / toward.w;
        let share = (1.0 - smoothstep(0.7, 0.97, rim)) * right.w * left;
        if share < 0.002 {
            continue;
        }
        let dux = (vec2(dot(dx, right.xyz), dot(dx, up.xyz)) - at * dot(dx, toward.xyz)) / ahead;
        let duy = (vec2(dot(dy, right.xyz), dot(dy, up.xyz)) - at * dot(dy, toward.xyz)) / ahead;
        let turn = vec2(0.5, -0.5) / toward.w;
        let uv = at * turn + 0.5;
        let k = i32(up.w);
        let colour = picture(k, uv, dux * turn, duy * turn, 0);
        let slope = (picture(k, uv, dux * turn, duy * turn, 1).xy - 0.5) * SLOPED;
        out.colour += share * colour.rgb * colour.rgb;
        out.over += share * (colour.a - 0.5) * 2.0 * SOUNDED;
        let texel = 2.0 * toward.w * EARTH / f32(textureDimensions(near_one).x);
        out.uphill += share * (right.xyz * slope.x + up.xyz * slope.y) * mix(2.2, STOOD, smoothstep(100.0, 1500.0, texel));
        out.steep += share * length(slope) * 0.4;
        out.texel += share * log2(texel);
        left -= share;
    }
    if left > 0.002 {
        let read = whole_at(whole, whole_sampler, way, foot);
        out.colour += left * read.colour;
        out.over += left * read.over;
        out.uphill += left * uphill(way, read.slope);
        out.steep += left * length(read.slope);
        out.texel += left * log2(WIDEST);
    }
    out.texel = exp2(out.texel);
    return out;
}

struct Haze {
    through: vec3<f32>,
    // Of white ground lit straight on.
    light: vec3<f32>,
}

// The air over `off` metres down to the sea from `up` metres over it: the
// sky's own (`sky::air`), which is not drawn over the ball.
fn haze(off: f32, up: f32, facing: f32, along: f32) -> Haze {
    let h = max(up, 1.0) / vec2(8000.0, 1200.0);
    let depth = off * (1.0 - exp(-h)) / h;
    let blue = vec3(5.802e-6, 13.558e-6, 33.1e-6) * depth.x;
    let white = vec3(4.44e-6) * depth.y;
    let held = HAZED * mix(1.0, 0.3, smoothstep(15000.0, 80000.0, up));
    var out: Haze;
    out.through = exp(-(blue + white) * held);
    let mie = 0.09 + 0.5 * pow(max(-along, 0.0), 8.0);
    let gives = (blue * 0.75 * (1.0 + along * along) * 0.25 + white * mie) / max(blue + white, vec3(1e-6));
    out.light = gives * (1.0 - out.through) * mix(reddened(facing), vec3(1.0), 0.6) * smoothstep(-0.08, 0.3, facing);
    return out;
}

// Craters at one size: x the bowl's depth, y its rim.
fn craters(way: vec3<f32>, scale: f32) -> vec2<f32> {
    let p = way * scale;
    let cell = floor(p);
    var bowl = 0.0;
    var rim = 0.0;
    for (var x = -1; x <= 1; x++) {
        for (var y = -1; y <= 1; y++) {
            for (var z = -1; z <= 1; z++) {
                let c = cell + vec3(f32(x), f32(y), f32(z));
                let r = hash3(c + surface.kind.w);
                let size = 0.15 + 0.3 * r.z * r.z;
                let d = distance(p, c + r) / size;
                bowl = max(bowl, 1.0 - smoothstep(0.6, 0.9, d));
                rim = max(rim, smoothstep(0.75, 0.95, d) * (1.0 - smoothstep(0.95, 1.3, d)));
            }
        }
    }
    return vec2(bowl, rim);
}

// The height of a land made of noise, nought to one.
fn relief(way: vec3<f32>) -> f32 {
    let seed = surface.kind.w;
    let warp = fbm_of(way * 1.6 + seed, 3) * 1.2;
    return fbm_of(way * 2.2 + warp + seed * 0.37, 4);
}

// A land made of noise, its colour at the height `h` there.
fn noised(way: vec3<f32>, h: f32) -> vec3<f32> {
    var albedo = mix(surface.low.rgb, surface.high.rgb, smoothstep(0.38, 0.62, h));
    albedo *= 0.8 + 0.4 * fbm(way * 24.0 + surface.kind.w);
    // A long rift and its branches: ridged noise drawn thin, kept off the poles.
    let rift = (1.0 - smoothstep(0.0, 0.035, abs(fbm(way * 1.3 + 3.1) - 0.5)))
        * smoothstep(0.0, 0.25, 1.0 - abs(way.y));
    albedo = mix(albedo, surface.accent.rgb, rift * surface.kind.z);
    if surface.kind.y > 0.0 {
        let big = craters(way, 9.0);
        let small = craters(way, 31.0);
        albedo *= 1.0 - max(big.x, small.x * 0.7) * 0.25 * surface.kind.y;
        albedo += max(big.y, small.y * 0.6) * 0.06 * surface.kind.y;
    }
    return albedo;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let centre = look.centre.xyz;
    let radius = look.centre.w;
    let eye = view.world_position;
    let toward_sun = normalize(look.sun.xyz);
    let lit = look.sun.w / PI * view.exposure;
    let night = NIGHT_TINT * look.up.w / PI * view.exposure;
    let air = surface.air.w;

    if look.flags.y > 0.5 {
        let ray = normalize(in.world_position.xyz - eye);
        let to_middle = centre - eye;
        let along = dot(to_middle, ray);
        let closest = eye + ray * along;
        let height = (distance(closest, centre) - radius) / (radius * SHELL);
        let thick = select(exp(-max(height, 0.0) * 3.5), 0.15, height < 0.0);
        let up = normalize(closest - centre);
        let day = smoothstep(-0.25, 0.35, dot(up, toward_sun));
        let dusk = (1.0 - smoothstep(0.0, 0.3, abs(dot(up, toward_sun)))) * 0.6;
        let colour = mix(surface.air.rgb, surface.dusk.rgb, dusk) * thick * day * 0.35 * air * lit;
        return vec4(colour * (1.0 - look.flags.z), 0.0);
    }

    let over = look.flags.w < 1.0;
    let ray = normalize(in.world_position.xyz - eye);
    // Near, where the sphere itself is met: the mesh's faces lie hundreds of
    // metres inside it, and slide over the land as the eye goes.
    var off = distance(in.world_position.xyz, eye);
    var out = normalize(in.world_position.xyz - centre);
    // Where the eye meets the cloud, which stands over the land.
    var aloft = out;
    if look.east.w > 0.0 {
        let up = normalize(eye - centre);
        let rise = radius + look.east.w;
        let met = meets(rise, dot(ray, up), look.east.w, 0.0, radius);
        if met.z > 0.0 && met.x > 0.0 {
            off = met.x;
            out = normalize(up * rise + ray * off);
            aloft = out;
        }
        if look.flags.z > 0.5 && look.east.w > 9000.0 {
            let high = meets(rise, dot(ray, up), look.east.w, overhead[8].w, radius);
            if high.z > 0.0 && high.x > 0.0 {
                aloft = normalize(up * rise + ray * high.x);
            }
        }
    }
    // Across the pixel: taken here, where all of a quad's pixels still run
    // together.
    let dpx = dpdx(ray * off);
    let dpy = dpdy(ray * off);
    let foot = length(abs(dpx) + abs(dpy)) / radius;
    var alpha = 1.0;
    if over {
        var solid = off;
        let drawn = prepass_depth(in.position, 0u);
        if drawn > 0.0 {
            let ahead = -normalize(view.world_from_view[2].xyz);
            solid = min(off, -depth_ndc_to_view_z(drawn) / max(dot(ray, ahead), 1e-4));
        }
        if solid < KEEP {
            discard;
        }
        alpha = max(look.flags.w, 0.999 * smoothstep(look.north.w, look.north.w * 1.45 + 1.0, solid));
        if alpha < 0.004 {
            discard;
        }
    }

    // The way out, level for the air and cloud; the ground's own tips from it.
    var n = out;
    let way = planetward(n);
    let v = -ray;
    let seas = surface.kind.x > 0.5;
    // How far toward the sun the cloud is read again to shade it, and how
    // hard: gently where it is the weather, broad and low, that is seen.
    let leaning = mix(vec2(max(foot * 3.0, 0.00004), 6.0), vec2(max(foot * 5.0, 0.003), 2.2),
        smoothstep(AFAR_FROM, AFAR_TO, foot * overhead[3].w));

    var land = 1.0;
    var albedo = surface.low.rgb;
    if seas {
        land = 0.0;
        albedo = surface.deep.rgb;
    }
    if look.flags.x > 0.5 {
        // The pictures, and the breakup finer than their texels. A pixel seen
        // aslant is far longer than it is wide.
        let major = max(length(dpx), length(dpy));
        let minor = min(length(dpx), length(dpy));
        let metres = sqrt(major * max(minor, major * 0.1)) / radius * EARTH;
        let read = land_at(way, planetspan(dpx) / radius, planetspan(dpy) / radius, foot * EARTH);
        let b = breakup(way, metres, read.texel);
        let coast = read.over + b.coast;
        // Shallows narrow to a faint edge from far off, and less ragged than
        // the coast, or they stood round every island as an outline.
        let close = 1.0 - smoothstep(20.0, 200.0, metres);
        let shoal = smoothstep(mix(-4.0, -8.0, close), 0.0, read.over + b.coast * mix(0.35, 1.0, close)) * mix(0.45, 1.0, close);
        land = smoothstep(-2.0, 2.0, coast);
        albedo = mix(surface.deep.rgb, surface.shallows.rgb, shoal * shoal) * (1.0 + 0.3 * b.tone);
        if land > 0.0 {
            albedo = mix(albedo, mottled(read.colour, way, b, metres, read.steep), land);
            let tipped = out - worldward(read.uphill + b.uphill * rugged_of(read.steep));
            n = normalize(mix(out, normalize(tipped), land));
        }
    } else if !seas {
        let h = relief(way);
        albedo = noised(way, h);
        // Its normal tipped down the relief's slope, so the terminator shows it.
        let e = 0.004;
        let a = normalize(cross(n, select(vec3(0.0, 1.0, 0.0), vec3(1.0, 0.0, 0.0), abs(n.y) > 0.9)));
        let b = cross(n, a);
        let ha = relief(planetward(normalize(n + a * e)));
        let hb = relief(planetward(normalize(n + b * e)));
        n = normalize(n - (a * (ha - h) + b * (hb - h)) / e * 0.02);
    }
    let ice = smoothstep(surface.ice.w, surface.ice.w + 0.06, abs(way.y) + (fbm(way * 9.0) - 0.5) * 0.08);
    albedo = mix(albedo, surface.ice.rgb, ice);

    let facing = dot(out, toward_sun);
    let cloudward = planetward(aloft);
    let read = cloud(cloudward, foot, dot(out, v));
    let cover = read.x;
    // The layer's middle stands some 4 km up: its shadow falls that far
    // over, along the ground toward the sun, longer as the sun is lower.
    let sun_way = planetward(toward_sun);
    let level = sun_way - way * dot(sun_way, way);
    let shift = min(4000.0 / 6371000.0 / max(facing, 0.12), 0.006);
    if cover < 0.98 && facing > -0.02 {
        let shadowed = cloud(normalize(way + level * shift), foot * 3.0, 1.0).x;
        albedo *= 1.0 - shadowed * 0.5;
    }
    // Thick tops take the sun full on; the thin edges and the sides turned
    // from it are greyer.
    var relief = 0.5;
    if cover > 0.0 {
        let turned = cloud(normalize(cloudward + level * leaning.x), foot, dot(out, v)).y;
        relief = clamp(0.5 + (read.y - turned) * leaning.y, 0.0, 1.0);
    }
    // Sides turned from the sun are lit by the sky alone, and blue with it.
    let cloud_colour = surface.cloud.rgb * mix(0.7, 1.12, read.y)
        * mix(vec3(0.58, 0.64, 0.78), vec3(1.12), relief);
    albedo = mix(albedo, cloud_colour, cover);

    n = normalize(mix(out, n, smoothstep(-0.01, 0.12, facing)));
    let day = max(dot(n, toward_sun), 0.0);
    // Cloud tops stand high enough to hold the sun a little past the
    // terminator, and all of it comes in red through the air there.
    let reach = mix(day, max(facing + 0.035, 0.0), cover);
    var colour = albedo * reach * reddened(facing) * lit;
    let half_way = normalize(toward_sun + v);
    let sea = (1.0 - land) * (1.0 - ice) * (1.0 - cover);
    if sea > 0.0 {
        let nv = max(dot(n, v), 1e-3);
        let sun = glint(sea_slope2(sea_wind(way).y), dot(n, half_way), ruffled(way, foot * EARTH));
        colour += sun * day * reddened(facing) * sea * lit;
        let sky = 0.02 + 0.98 * pow(1.0 - nv, 5.0);
        colour += surface.air.rgb * sky * smoothstep(-0.1, 0.3, facing) * 0.12 * sea * lit;
    }
    let slant = pow(1.0 - max(dot(out, v), 0.0), 3.0);
    let dusk = (1.0 - smoothstep(0.0, 0.25, abs(facing))) * 0.7;
    colour += mix(surface.air.rgb, surface.dusk.rgb, dusk) * slant * smoothstep(-0.2, 0.3, facing) * 0.25 * air * lit
        * (1.0 - look.flags.z);
    colour += albedo * night;
    let moonlit = look.moon.w * smoothstep(-0.05, 0.1, dot(out, look.moon.xyz)) * max(dot(n, look.moon.xyz), 0.0);
    colour += albedo * NIGHT_TINT * moonlit / PI * view.exposure;
    if over && seas {
        let air = haze(off, look.east.w, facing, dot(v, toward_sun));
        // Less of it stands before the cloud, over the thickest.
        let before = 1.0 - 0.5 * cover;
        colour = colour * mix(vec3(1.0), air.through, before) + air.light * lit * before;
    }
    return vec4(colour, alpha);
}
