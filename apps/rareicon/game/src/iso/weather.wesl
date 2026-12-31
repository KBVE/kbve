// The weather over the shown picture; see `iso::weather`. Worked in art
// pixels laid on the world, so rain and mist stay put as the view pans and
// step a whole art pixel at a time like everything under them.

import bevy_pbr::render::forward_io::VertexOutput;

// `iso::globals`: texel 5 the rain, mist, overcast and seconds; 6 the window's
// top left on the world in art pixels, window pixels to one, and lightning;
// 7 the time of day's light.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var iso_globals: texture_2d<f32>;

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2<f32>(1.0, 0.0));
    let c = hash(i + vec2<f32>(0.0, 1.0));
    let d = hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Three octaves: one drifts as banks, the rest break their edges.
fn banks(p: vec2<f32>) -> f32 {
    return noise(p) * 0.57 + noise(p * 2.1 + 17.0) * 0.29 + noise(p * 4.3 + 41.0) * 0.14;
}

// Each drop has a spot on the ground it lands on, one to a `CELL` at most,
// laid on the world: it falls to that spot from `FALL` art pixels up, a
// streak slanting with the wind, and splashes there, on whatever is drawn
// at it -- a lawn, a roof, a wall's top. Falling to a fixed spot rather than
// down the screen is what lets the eye read the ground under the rain.
const CELL: vec2<f32> = vec2<f32>(9.0, 11.0);
const SLANT: f32 = 0.3;
const STREAK: f32 = 4.0;
const FALL: f32 = 34.0;
// A drop's share of its round falling, and of it splashing after.
const FALLS: f32 = 0.6;
const SPLASH: f32 = 0.12;
const DROPS: f32 = 0.32;

// How much of a drop or its splash is at `art`.
fn rain(art: vec2<f32>, seconds: f32, heavy: f32) -> f32 {
    var wet = 0.0;
    let reach = FALL + STREAK;
    let across = i32(ceil(reach * SLANT / CELL.x)) + 1;
    let down = i32(ceil(reach / CELL.y)) + 1;
    let first = floor(art / CELL);
    for (var j = 0; j <= down; j += 1) {
        for (var i = 0; i <= across; i += 1) {
            let c = first + vec2<f32>(f32(i), f32(j));
            if hash(c + 13.0) >= DROPS * (0.5 + heavy) {
                continue;
            }
            let lands = c * CELL + floor(vec2<f32>(hash(c), hash(c + 7.0)) * (CELL - 1.0));
            let round = 0.7 + 0.5 * hash(c + 3.0);
            let phase = fract(seconds / round + hash(c + 29.0));
            let up = lands.y - art.y;
            let off = art.x - lands.x;
            if phase < FALLS {
                let high = floor((1.0 - phase / FALLS) * FALL);
                let on = up >= high && up < high + STREAK && off == -floor(up * SLANT);
                wet = max(wet, select(0.0, 0.32, on));
            } else if phase < FALLS + SPLASH {
                // Two pixels thrown out either side, then a pixel higher
                // and further as the splash opens.
                let opened = select(1.0, 2.0, phase > FALLS + SPLASH * 0.5);
                let on = abs(off) == opened && up == opened - 1.0;
                wet = max(wet, select(0.0, 0.45, on));
            }
        }
    }
    return wet;
}

// `top` laid over `under`, each a colour and how much of it there is.
fn over(top: vec4<f32>, under: vec4<f32>) -> vec4<f32> {
    let a = top.a + under.a * (1.0 - top.a);
    if a <= 0.0 {
        return vec4<f32>(0.0);
    }
    let rgb = (top.rgb * top.a + under.rgb * under.a * (1.0 - top.a)) / a;
    return vec4<f32>(rgb, a);
}

const VEIL: vec3<f32> = vec3<f32>(0.32, 0.35, 0.40);
const DROP: vec3<f32> = vec3<f32>(0.74, 0.80, 0.90);
const MIST: vec3<f32> = vec3<f32>(0.80, 0.82, 0.84);
const FLASH: vec3<f32> = vec3<f32>(0.92, 0.94, 1.0);

// Art pixels across one bank of mist, and how fast the banks drift by.
const BANK: f32 = 96.0;
const DRIFT: vec2<f32> = vec2<f32>(0.018, 0.007);

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let look = textureLoad(iso_globals, vec2<i32>(5, 0), 0);
    let view = textureLoad(iso_globals, vec2<i32>(6, 0), 0);
    let art = floor(in.position.xy / view.z + view.xy);
    let seconds = look.w;
    let light = textureLoad(iso_globals, vec2<i32>(7, 0), 0).rgb;

    var drawn = vec4<f32>(VEIL * light, 0.07 * look.z);
    let wet = rain(art, seconds, look.x) * look.x;
    drawn = over(vec4<f32>(DROP * light, wet), drawn);
    // Banded in quarters, as the art is shaded in a few flat steps.
    let thick = floor(banks(art / BANK + seconds * DRIFT) * 4.0) / 4.0;
    let mist = look.y * (0.08 + 0.18 * thick);
    drawn = over(vec4<f32>(MIST * light, mist), drawn);
    // A storm's lightning, its own light and not the hour's.
    drawn = over(vec4<f32>(FLASH, 0.12 * view.w), drawn);
    return drawn;
}
