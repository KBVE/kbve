// The land as the ball (`globe.wesl`) paints it: the whole planet's picture
// (`relief::whole`) and the breakup finer than it.

const RADIUS: f32 = 6371000.0;
const PI: f32 = 3.14159265;
// The coarsest made-up relief's wavelength.
const WIDEST: f32 = 24000.0;
const OCTAVES: i32 = 10;
// The picture's slopes stood up for the light: averaged over a texel some
// ten kilometres across, true ones barely shade.
const STOOD: f32 = 3.0;
// As `relief::SLOPED` and `relief::SOUNDED`.
const SLOPED: f32 = 2.0;
const SOUNDED: f32 = 16.0;
// The sun's brightest on the sea, of white ground's.
const GLINT: f32 = 1.5;

fn pcg(v0: vec3<u32>) -> u32 {
    var v = v0 * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3(16u);
    v.x += v.y * v.z;
    return v.x;
}

fn hash(c: vec3<i32>) -> f32 {
    return f32(pcg(bitcast<vec3<u32>>(c)) >> 8u) / 16777215.0;
}

fn noise(p: vec3<f32>, salt: i32) -> f32 {
    let cell = floor(p);
    let f = p - cell;
    let i = vec3<i32>(cell) + vec3(salt * 7919, salt * 104729, salt * 1299709);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(mix(hash(i), hash(i + vec3(1, 0, 0)), u.x),
                mix(hash(i + vec3(0, 1, 0)), hash(i + vec3(1, 1, 0)), u.x), u.y);
    let b = mix(mix(hash(i + vec3(0, 0, 1)), hash(i + vec3(1, 0, 1)), u.x),
                mix(hash(i + vec3(0, 1, 1)), hash(i + vec3(1, 1, 1)), u.x), u.y);
    return mix(a, b, u.z);
}

// `noise`, with how it changes with `p` in the last three.
fn sloped_noise(p: vec3<f32>, salt: i32) -> vec4<f32> {
    let cell = floor(p);
    let f = p - cell;
    let i = vec3<i32>(cell) + vec3(salt * 7919, salt * 104729, salt * 1299709);
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let a = hash(i);
    let b = hash(i + vec3(1, 0, 0));
    let c = hash(i + vec3(0, 1, 0));
    let d = hash(i + vec3(1, 1, 0));
    let e = hash(i + vec3(0, 0, 1));
    let g = hash(i + vec3(1, 0, 1));
    let h = hash(i + vec3(0, 1, 1));
    let k = hash(i + vec3(1, 1, 1));
    let x = mix(vec4(a, c, e, h), vec4(b, d, g, k), u.x);
    let near = mix(x.x, x.y, u.y);
    let far = mix(x.z, x.w, u.y);
    let across = mix(mix(b - a, d - c, u.y), mix(g - e, k - h, u.y), u.z);
    return vec4(mix(near, far, u.z), vec3(across, mix(x.y - x.x, x.w - x.z, u.z), far - near) * du);
}

struct Whole {
    // Unlit.
    colour: vec3<f32>,
    // Metres over the sea, told apart only within `SOUNDED` of it.
    over: f32,
    // Metres a metre up east and south.
    slope: vec2<f32>,
}

// The picture along `way` for a pixel `foot` metres across, read over about
// a texel round it: read at a point, every texel's own colour and coast
// showed as a speckle.
fn whole_at(picture: texture_2d<f32>, picture_sampler: sampler, way: vec3<f32>, foot: f32) -> Whole {
    let size = vec2<f32>(textureDimensions(picture)) * vec2(1.0, 0.5);
    let uv = vec2(atan2(way.z, way.x) / (2.0 * PI) + 0.5, acos(clamp(way.y, -1.0, 1.0)) / PI);
    let finest = 2.0 * PI * RADIUS / size.x;
    let level = clamp(log2(foot / finest), 0.0, f32(textureNumLevels(picture) - 1u));
    let texel = 0.7 * exp2(level) / size;
    let edge = 0.5 * exp2(ceil(level)) / size.y;
    var colour = vec4(0.0);
    var slope = vec2(0.0);
    let about = array(vec2(0.5, 0.25), vec2(-0.25, 0.5), vec2(-0.5, -0.25), vec2(0.25, -0.5));
    for (var k = 0; k < 4; k++) {
        let at = uv + texel * about[k];
        let y = clamp(at.y, edge, 1.0 - edge) * 0.5;
        colour += textureSampleLevel(picture, picture_sampler, vec2(at.x, y), level);
        slope += textureSampleLevel(picture, picture_sampler, vec2(at.x, y + 0.5), level).xy;
    }
    colour *= 0.25;
    var out: Whole;
    out.colour = colour.rgb * colour.rgb;
    out.over = (colour.a - 0.5) * 2.0 * SOUNDED;
    out.slope = (slope * 0.25 - 0.5) * SLOPED;
    return out;
}

// The picture's slope as the way up the land, along the planet's axes, in
// metres a metre, stood up for the light.
fn uphill(way: vec3<f32>, slope: vec2<f32>) -> vec3<f32> {
    let east = normalize(vec3(-way.z, 0.0, way.x) + vec3(1e-6, 0.0, 0.0));
    let north = cross(east, way);
    return (east * slope.x - north * slope.y) * STOOD;
}

struct Breakup {
    // Metres about the ground, as the relief's waves sum.
    height: f32,
    // The way up them, along the planet's axes, in metres a metre.
    uphill: vec3<f32>,
    // About nought, the colour's mottling.
    tone: f32,
    // Nought to one, the courses water has cut.
    drain: f32,
    // Metres the coast is moved by, ragged at every scale.
    coast: f32,
}

// Relief from what a picture of texels `texel` metres across is too coarse
// to hold down to what three pixels `foot` metres across hold: ridged, as
// ground worn by water is, and warped so it winds rather than sitting in
// round blots.
fn breakup(way: vec3<f32>, foot: f32, texel: f32) -> Breakup {
    let widest = min(texel * 6.0, WIDEST);
    var out: Breakup;
    if foot * 4.0 > widest * 3.0 {
        return out;
    }
    let broad = way * (RADIUS / (WIDEST * 3.0));
    let warp = vec3(noise(broad, 41), noise(broad, 42), noise(broad, 43)) - 0.5;
    var q = way * (RADIUS / WIDEST) + warp * 1.4;
    var wave = WIDEST;
    // A course's crease drawn from near is a line round every hill.
    let courses = smoothstep(500.0, 2000.0, foot);
    var bend = 11.0;
    for (var n = 0; n < OCTAVES; n++) {
        let shown = (1.0 - smoothstep(1.5, 3.0, foot / wave * 4.0)) * smoothstep(2.0, 1.0, wave / widest);
        if wave < foot * 1.4 {
            break;
        }
        if shown > 0.0 {
            let read = sloped_noise(q, n);
            let v = read.x;
            let across = v * 2.0 - 1.0;
            // Rounded at the crest, or it stood as a thin line.
            let round = sqrt(across * across + 0.2);
            out.coast += (v - 0.5) * shown * bend;
            out.height += (0.5 - round) * wave * 0.05 * shown;
            out.uphill -= read.yzw * (2.0 * across / round * 0.05 * shown);
            out.tone += (v - 0.5) * shown * select(select(0.3, 0.12, n == 0), 0.2, n > 3);
            // Valleys branch where a second field crosses its middle.
            if n >= 1 && n <= 3 && courses > 0.0 {
                let cut = sloped_noise(q * 0.9 + vec3(5.1, 2.3, 7.7), n + 50);
                let course = 1.0 - abs(cut.x * 2.0 - 1.0);
                let deep = shown * courses * (1.2 - 0.25 * f32(n));
                let drain = pow(course, 10.0) * deep;
                if drain > out.drain {
                    out.drain = drain;
                    out.uphill += cut.yzw * sign(cut.x - 0.5) * 20.0 * pow(course, 9.0) * deep * (WIDEST * 0.012 * 0.9 / wave);
                }
            }
        }
        bend *= 0.7;
        q = q * 2.03 + vec3(0.37, 0.11, 0.73);
        wave *= 0.4926;
    }
    out.height -= out.drain * WIDEST * 0.012;
    return out;
}

// How many times its height the breakup stands, on ground as `steep`.
fn rugged_of(steep: f32) -> f32 {
    return 0.55 + 1.9 * clamp(0.15 + steep * 6.0, 0.15, 1.0);
}

// Patches of one growth among another, nought to one: two octaves from
// `wave` metres, as far as a pixel of `foot` metres tells them.
fn patches(way: vec3<f32>, wave: f32, foot: f32, salt: i32) -> f32 {
    let shown = 1.0 - smoothstep(0.15, 0.5, foot / wave);
    if shown <= 0.0 {
        return 0.5;
    }
    let p = way * (RADIUS / wave);
    let fine = 1.0 - smoothstep(0.15, 0.5, foot / wave * 2.7);
    let v = noise(p, salt) + (noise(p * 2.7 + 3.1, salt + 1) - 0.5) * 0.6 * fine;
    return mix(0.5, smoothstep(0.36, 0.64, v), shown);
}

// Broken colour over a broad one: woods and dry meadow among the green, and
// rock bare where it is steep.
fn mottled(colour: vec3<f32>, way: vec3<f32>, b: Breakup, foot: f32, steep: f32) -> vec3<f32> {
    let hue = noise(way * (RADIUS / 90000.0), 31);
    var out = colour;
    let green = smoothstep(0.0, 0.25, (colour.g - max(colour.r, colour.b)) / max(colour.g, 1e-3));
    if green > 0.0 {
        let woods = patches(way, 5200.0, foot, 61) * 0.65 + patches(way, 16000.0, foot, 63) * 0.35;
        let dry = patches(way, 8500.0, foot, 65);
        out *= mix(vec3(1.0), mix(vec3(1.22, 1.16, 1.1), vec3(0.52, 0.64, 0.56), woods), green);
        out = mix(out, dot(out, vec3(0.3, 0.6, 0.1)) * vec3(1.5, 1.25, 0.72), green * dry * (1.0 - woods) * 0.6);
    }
    let bare = smoothstep(0.1, 0.3, steep + length(b.uphill) * 0.5) * 0.5;
    out = mix(out, dot(out, vec3(0.3, 0.6, 0.1)) * vec3(1.25, 1.12, 1.0), bare);
    out *= (0.86 + b.tone * 0.7) * mix(vec3(1.06, 0.98, 0.9), vec3(0.9, 1.02, 0.96), hue);
    // Hollows hold shade and growth, crests are bare and pale, and the
    // water's courses are lined with green.
    out *= 1.0 + clamp(b.height / (WIDEST * 0.05), -0.2, 0.18);
    out *= mix(vec3(1.0), vec3(0.62, 0.78, 0.55), b.drain * 0.8);
    return out;
}

// The wind over the sea at `way`: x its gusts, nought to one; y its speed in
// m/s, weather a few hundred kilometres across, gusts and lulls some tens.
fn sea_wind(way: vec3<f32>) -> vec2<f32> {
    let gusts = noise(way * (RADIUS / 60000.0) + noise(way * (RADIUS / 150000.0), 46) * 1.5, 47);
    let broad = noise(way * (RADIUS / 600000.0), 44);
    return vec2(gusts, mix(2.5, 13.0, smoothstep(0.15, 0.85, broad * 0.7 + gusts * 0.3)));
}

// How ruffled the sea is along `way`, about a half: catspaws and slicks from
// sixty kilometres across down to what a pixel `foot` metres across holds.
fn ruffled(way: vec3<f32>, foot: f32) -> f32 {
    var out = 0.5;
    var wave = 60000.0;
    var amp = 0.55;
    for (var n = 0; n < 5; n++) {
        let shown = 1.0 - smoothstep(0.15, 0.45, foot / wave);
        if shown <= 0.0 {
            break;
        }
        let q = way * vec3(1.0, 1.7, 1.0) * (RADIUS / wave);
        out += (noise(q, 70 + n) - 0.5) * amp * shown;
        wave *= 0.37;
        amp *= 0.8;
    }
    return clamp(out, 0.0, 1.0);
}

// The sun off a sea of mean square slope `slope2`, of what white ground sends
// the eye, where the waves that mirror it are leant from level by the angle
// whose cosine is `nh`: the slopes are near Gaussian, so it ends. Its height is
// kept to what the eye can hold, not the many times white it truly is.
fn glint(slope2: f32, nh: f32, ruffle: f32) -> f32 {
    let c2 = max(nh * nh, 1e-3);
    let off = (1.0 / c2 - 1.0) / (slope2 * (0.8 + 0.4 * ruffle));
    return GLINT * (0.7 + 0.6 * ruffle) * (0.22 * exp(-off / 0.4) + 0.78 * exp(-off / 0.1));
}

// Cox–Munk: the mean square slope of the sea at a wind of `speed` m/s.
fn sea_slope2(speed: f32) -> f32 {
    return 0.003 + 0.00512 * speed;
}
