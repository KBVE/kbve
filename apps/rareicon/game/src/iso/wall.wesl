// A wall where one tile stands above the next: a band of soil under the lip
// with the grass hanging over it, and rock below in courses, darker at the
// foot where the sky does not reach. Read from where on the wall a pixel is,
// so a wall runs on across tiles without a seam. Unlit, as the lawn is: the
// hour's light is laid over the canvas after.

import bevy_pbr::render::forward_io::VertexOutput;
import rareicon::lawn;

// `rock_face.png`: three sets of 128 pixels a side, grass and gravel, broken
// rock, slabs; red what a pixel is, green its tone, blue its height.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var rock_face: texture_2d<f32>;
// `rocks.png`: every boulder Blender grew, red its tone in steps of forty,
// five for the line round it, clear where there is none.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var rocks: texture_2d<f32>;
const FACE_SIDE: i32 = 384;
const EARTH: i32 = 0;
const GRASSY: i32 = 1;
const ROCKY: i32 = 2;
// Where a stone of the face meets the earth round it: drawn in the line.
const LINED: i32 = 3;
// The face is drawn twice as fine as the screen's art pixels, as the
// boulders are: the canvas holds at least two texels to one of those.
const FACE_FINE: f32 = 2.0;

struct Baked {
    kind: i32,
    tone: i32,
    height: f32,
}

fn wrapped(v: i32) -> i32 {
    return ((v % FACE_SIDE) + FACE_SIDE) % FACE_SIDE;
}

fn baked(texel: vec2<f32>, layer: i32) -> Baked {
    let p = vec2<i32>(floor(texel));
    let at = vec2<i32>(wrapped(p.x) + layer * FACE_SIDE, wrapped(p.y));
    let read = textureLoad(rock_face, at, 0);
    return Baked(i32(round(read.r * 255.0 / 80.0)), i32(round(read.g * 255.0 / 50.0)), read.b);
}

// Screen pixels to a tile of height, upright: K of `iso` by the cosine of
// the camera's pitch. A face's pixels along it come from the mesh, which knows
// which way it turns; so every pixel of a face is one of the screen's.
const TEXELS: f32 = 19.6;

// `terrain::PALETTE`: the lawn's own greens, dark to light, where no habitat
// is known; and the turf's underside, against the darkest.
const LAWN: array<vec3<f32>, 3> = array<vec3<f32>, 3>(
    vec3<f32>(90.0, 123.0, 80.0),
    vec3<f32>(118.0, 143.0, 93.0),
    vec3<f32>(150.0, 158.0, 96.0),
);
const UNDER: vec3<f32> = vec3<f32>(66.0 / 90.0, 92.0 / 123.0, 62.0 / 80.0);

// The ground under the turf a pixel of wall shows: half a tile back from it.
fn over_the_lip(in: VertexOutput) -> vec2<f32> {
    let n = normalize(in.world_normal);
    return vec2<f32>(in.world_position.x - n.x * 0.5, -in.world_position.z + n.z * 0.5);
}

// The lawn's greens as the habitat at `at` grows them now, in bytes.
fn turfs(at: vec2<f32>) -> array<vec3<f32>, 3> {
    let habitat = lawn::habitat_at(at);
    if habitat < 0 {
        return LAWN;
    }
    let season = lawn::season();
    return array<vec3<f32>, 3>(
        lawn::grown(habitat, 0, season),
        lawn::grown(habitat, 1, season),
        lawn::grown(habitat, 2, season),
    );
}
const SOIL: array<vec3<f32>, 3> = array<vec3<f32>, 3>(
    vec3<f32>(84.0, 66.0, 52.0),
    vec3<f32>(106.0, 85.0, 65.0),
    vec3<f32>(126.0, 104.0, 78.0),
);
// Toward the camera, which looks down 30 degrees from the south-east.
const TOWARD_EYE: vec3<f32> = vec3<f32>(0.612, 0.5, 0.612);
// Where a boulder is lit from: above, and the screen's left.
const SUN: vec3<f32> = vec3<f32>(-0.45, 0.8, 0.4);

// What `uv_b.y` says of a boulder, past any wall's face.
const BOULDER: f32 = 8.0;
// And of a flight of stairs, four steps to a tile.
const FLIGHT: f32 = 6.0;
const STEPS: f32 = 4.0;
// Twin of `FOOT_LIFT` in `ground.rs`: how far over its floor a boulder's foot
// shade is held, so its height off the ground is what is left.
const FOOT_LIFT: f32 = 0.3;

// `terrain::DIRT_SHADOW` and `DIRT_PEBBLE_SHADOW`: the scree the ground is
// painted with round a pile.
const SCREE: vec3<f32> = vec3<f32>(112.0, 101.0, 84.0);
const SCREE_PEBBLE: vec3<f32> = vec3<f32>(131.0, 112.0, 92.0);
// The grass pack's tufts, `assets/grass/tufts1.png`, root to tip.
const TUFT: array<vec3<f32>, 3> = array<vec3<f32>, 3>(
    vec3<f32>(40.0, 63.0, 28.0),
    vec3<f32>(73.0, 114.0, 46.0),
    vec3<f32>(146.0, 205.0, 97.0),
);

// Every ground of `docs/grounddb`, eighteen slots each, in the registry's
// order: rock in five tones, its line, earth in five, moss in two, then x its
// share of moss, then its face's bands from the lip down -- the layer, where
// it starts as a share of the drop and tiles more, and w one if it is there.
// Colours in bytes over a channel, as the rows write them.
const GROUND_COLOURS: i32 = 18;
const BANDS_AT: i32 = 14;
struct Grounds {
    colours: array<vec4<f32>, 144>,
};
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> grounds: Grounds;

// The ground this part stands in, off the high part of `uv_b.y`; the low part
// says what the part is.
const GROUND_STEP: f32 = 16.0;
var<private> ground: i32;

fn colour_of(at: i32) -> vec3<f32> {
    return grounds.colours[ground * GROUND_COLOURS + at].rgb;
}

fn rock_line() -> vec3<f32> {
    return colour_of(5);
}

fn earth(index: i32) -> vec3<f32> {
    return colour_of(6 + clamp(index, 0, 4));
}

fn moss(index: i32) -> vec3<f32> {
    return colour_of(11 + clamp(index, 0, 1));
}

// Whether anything grows on this ground's stone at all.
fn mossy() -> bool {
    return grounds.colours[ground * GROUND_COLOURS + 13].x > 0.0;
}

fn hash(p: vec2<i32>) -> f32 {
    var h = bitcast<u32>(p.x) * 374761393u + bitcast<u32>(p.y) * 668265263u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return f32(h & 0xffffu) / 65535.0;
}

fn wave(x: f32, seed: i32) -> f32 {
    let i = i32(floor(x));
    let f = fract(x);
    let t = f * f * (3.0 - 2.0 * f);
    return mix(hash(vec2<i32>(i, seed)), hash(vec2<i32>(i + 1, seed)), t);
}

fn linear(srgb: vec3<f32>) -> vec3<f32> {
    let c = srgb / 255.0;
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

// Each facet by the way it faces, as the sides were toned when a wall was one
// quad a side: full to the south, less to the east, least to the north and
// west; and a boulder's crown, open to the sky, lit as the south. In steps, so a lump reads as a facet of pixel art and not a gradient.
fn lit(n: vec3<f32>) -> f32 {
    let light = min(0.64 + 0.36 * max(n.z, 0.0) + 0.12 * max(n.x, 0.0) + 0.55 * max(n.y, 0.0) - 0.3 * max(-n.y, 0.0), 1.08);
    return floor(light * 10.0 + 0.5) / 10.0;
}

fn texel_i(texel: vec2<f32>) -> vec2<i32> {
    return vec2<i32>(floor(texel));
}

fn rock(index: i32) -> vec3<f32> {
    return colour_of(clamp(index, 0, 4));
}

fn soil_at(along: f32, drop: f32, seed: i32) -> f32 {
    // Never more than half a short wall, or a bank is all soil.
    return min(0.28 + 0.22 * wave(along * 1.1, seed + 3) + 0.08 * wave(along * 4.0, seed + 4), drop * 0.5);
}

struct Stone {
    // Steps of tone across the stone, lit from the top left; none outside one.
    light: f32,
    found: bool,
    // On its outermost pixel, the crevice round it.
    edge: bool,
    // In the shadow a stone throws down and to the right.
    shadow: bool,
}

// Stones on a grid of `size` texels, each row set half a stone along from the
// last as a wall is laid, every one rounded, sized and placed by its cell.
// `p` is in texels: along the wall, and down from its lip.
fn stones(p: vec2<f32>, size: vec2<f32>, seed: i32, chance: f32, small: f32, big: f32, drop: f32) -> Stone {
    var out = Stone(0.0, false, false, false);
    var nearest = 1.0;
    let row = i32(floor(p.y / size.y));
    for (var r = row - 1; r <= row + 1; r++) {
        let off = f32(r & 1) * 0.5 * size.x;
        let col = i32(floor((p.x - off) / size.x));
        for (var c = col - 1; c <= col + 1; c++) {
            let cell = vec2<i32>(c, r);
            if hash(cell + vec2<i32>(seed, 17)) > chance {
                continue;
            }
            let jitter = vec2<f32>(hash(cell + vec2<i32>(seed, 31)), hash(cell + vec2<i32>(seed, 47))) - 0.5;
            let centre = vec2<f32>((f32(c) + 0.5 + jitter.x * 0.5) * size.x + off, (f32(r) + 0.5 + jitter.y * 0.4) * size.y);
            // Nothing set in the soil's lip or sunk past the foot.
            if centre.y < 2.0 || centre.y > drop * TEXELS - 1.0 {
                continue;
            }
            let rx = mix(small, big, hash(cell + vec2<i32>(seed, 53)));
            let radius = vec2<f32>(rx, rx * mix(0.6, 0.85, hash(cell + vec2<i32>(seed, 71))));
            let o = (p - centre) / radius;
            let d = pow(pow(abs(o.x), 2.6) + pow(abs(o.y), 2.6), 1.0 / 2.6);
            if d < nearest {
                nearest = d;
                out.found = true;
                out.light = floor((-o.x * 0.6 - o.y * 1.0) * 1.5 + 0.5) - select(0.0, 1.0, d > 0.72 && o.y > 0.15);
                out.edge = d > 1.0 - 1.4 / min(radius.x, radius.y);
            }
            let thrown = (p - vec2<f32>(1.0, 2.0) - centre) / radius;
            if pow(abs(thrown.x), 2.6) + pow(abs(thrown.y), 2.6) < 1.0 {
                out.shadow = true;
            }
        }
    }
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    ground = i32(floor((in.uv_b.y + 0.5) / GROUND_STEP));
    let part = in.uv_b.y - f32(ground) * GROUND_STEP;
    if part > BOULDER - 0.5 {
        return boulder(in);
    }
    if abs(part - FLIGHT) < 0.5 {
        return stair(in);
    }
    let seed = i32(round(part)) * 7919;
    let drop = in.uv_b.x;
    let across = in.color.g * 32.0;
    let along = (floor(in.uv.x * across) + 0.5) / across;
    let down = (floor(in.uv.y * TEXELS) + 0.5) / TEXELS;
    let up = drop - down;
    let column = i32(floor(in.uv.x * across));

    // Ragged, a pixel to three, so the lawn reads as hanging over the edge.
    let fringe = (1.0 + floor(hash(vec2<i32>(column, seed + 1)) * 2.5 + wave(along * 3.0, seed + 2) * 1.5)) / TEXELS;
    let soil = soil_at(along, drop, seed);
    let texel = vec2<f32>(floor(in.uv.x * across), floor(in.uv.y * TEXELS)) + 0.5;

    // How far this part of the face stands back from the lip's line, as the
    // mesh set it: a recess darker, what stands out lighter.
    let set_back = clamp(0.5 - in.color.r, 0.0, 0.45) / 0.45;
    let stood_out = clamp(in.color.r - 0.5, 0.0, 0.15) / 0.15;

    // Down the face, read off the ground: grass and gravel under the lip,
    // broken rock below it, slabs in layers in the body. Each set gives way
    // to the next across a wandering edge, never at a line.
    let tongue = max(wave(along * 1.7, seed + 31) - 0.5, 0.0) * 1.4
        + max(wave(along * 4.3, seed + 32) - 0.6, 0.0) * 0.8;
    let clod = wave(texel.x * 0.19 + texel.y * 0.05, seed + 33) * 0.6 + hash(texel_i(texel) + vec2<i32>(3, 7)) * 0.4;
    let reach = down - tongue + (clod - 0.5) * 0.35;
    // The deepest of its ground's bands this depth has reached.
    var layer = 0;
    for (var band = 0; band < 4; band += 1) {
        let said = grounds.colours[ground * GROUND_COLOURS + BANDS_AT + band];
        if said.w > 0.5 && reach >= said.y * drop + said.z {
            layer = i32(said.x) - 1;
        }
    }
    let fine = floor(vec2<f32>(in.uv.x * across, in.uv.y * TEXELS) * FACE_FINE) + 0.5;
    let face = baked(fine + vec2<f32>(f32(seed % 997), 0.0), layer);

    // The lawn's turf hangs over the lip in drapes, ragged at their foot, and
    // the face's own grass is the lawn's green, so the one runs into the other.
    // Never more than a third of a short wall, or the step beside a flight
    // is all turf.
    let drape = min(
        fringe + max(wave(along * 2.3, seed + 40) - 0.45, 0.0) * 0.7
            + max(wave(along * 6.1, seed + 41) - 0.6, 0.0) * 0.4,
        max(drop * 0.3, fringe),
    );
    let ragged = drape - hash(vec2<i32>(column, seed + 42)) * 2.0 / TEXELS;
    var colour: vec3<f32>;
    if down < ragged {
        let greens = turfs(over_the_lip(in));
        colour = select(greens[i32(hash(texel_i(texel) + vec2<i32>(1, 1)) * 2.4)], greens[0] * UNDER, down > ragged - 1.0 / TEXELS);
    } else if face.kind == LINED {
        colour = rock_line();
    } else if face.kind == ROCKY {
        colour = rock(face.tone);
    } else if face.kind == GRASSY {
        let greens = turfs(over_the_lip(in));
        colour = select(greens[clamp(face.tone - 2, 0, 2)], greens[0] * UNDER, face.tone < 1);
    } else {
        colour = earth(face.tone);
        // Roots down from the turf above it.
        let root = hash(vec2<i32>(column, seed + 62));
        let wander = floor(wave(texel.y * 0.3, column + seed) * 2.0);
        let rooted = hash(vec2<i32>(column - i32(wander), seed + 62)) < 0.06;
        if rooted && down < drape + 0.35 + root * 0.3 {
            colour = vec3<f32>(62.0, 44.0, 32.0);
        }
    }

    // Toward the foot the earth turns to the scree the ground has, in clumps
    // spilled down it, so the face runs into the stones below it flush.
    let apron = clamp(1.0 - up / 0.6, 0.0, 1.0);
    let clump = wave(texel.x * 0.23, 701) * 0.5 + wave(texel.y * 0.31 + texel.x * 0.07, 702) * 0.5;
    if clump < apron * 0.95 {
        colour = select(SCREE, SCREE_PEBBLE, hash(texel_i(texel) + vec2<i32>(9, 2)) < 0.1);
    }
    let shade = (1.0 - floor(apron * 2.0) * 0.05)
        * (1.0 - floor(set_back * 3.0) * 0.1)
        * (1.0 + floor(stood_out * 2.0) * 0.05);
    return vec4<f32>(linear(colour * lit(normalize(in.world_normal)) * shade), 1.0);
}

// A boulder as Blender drew it, painted in its ground's rock: its tones on
// the ground's ramp, its line in the ground's darkest, a fleck of lichen,
// and grass grown up its foot from the ground it sits in.
fn boulder(in: VertexOutput) -> vec4<f32> {
    let at = vec2<i32>(floor(in.uv));
    let read = textureLoad(rocks, at, 0);
    if read.a < 0.5 {
        discard;
    }
    let baked_tone = i32(round(read.r * 255.0 / 40.0));
    // Its own step lighter or darker, from the mesh's red.
    let tone = select(clamp(baked_tone + i32(round((in.color.r - 0.5) * 4.0)), 0, 4), baked_tone, baked_tone >= 5);
    // A step up the ramp, the lightest past it: drawn stones are lit stones.
    var colour = select(select(rock(tone + 1), rock(4) * 1.18, tone >= 4), rock_line(), tone >= 5);
    if tone < 5 && tone > 1 && hash(at + vec2<i32>(12, 77)) < 0.02 {
        colour = select(moss(1), vec3<f32>(176.0, 178.0, 140.0), mossy());
    }
    // Moss on its lit top, as much as its own green says, never on sand.
    let mossed = wave(f32(at.x) * 0.23, 433 + i32(f32(at.y) * 0.2)) * 0.45
        + wave(f32(at.y) * 0.29 + f32(at.x) * 0.04, 434) * 0.4
        + hash(at + vec2<i32>(4, 9)) * 0.15;
    if tone >= 3 && tone < 5 && mossy() && mossed > 1.0 - in.color.g * 0.4 {
        colour = moss(select(0, 1, tone >= 4));
    }
    let rows = in.uv_b.x;
    let blade = 1.0 + floor(hash(vec2<i32>(at.x, 613)) * 4.0);
    if rows < blade && hash(vec2<i32>(at.x, 614)) < 0.6 {
        let tufts = TUFT;
        colour = select(tufts[1], tufts[0], rows < blade * 0.5);
    }
    return vec4<f32>(linear(colour), 1.0);
}

// A flight of stairs as old stone: slabs laid across each tread, each its own
// tone, their joints set off step to step; a tread's nose lit and chipped, its
// back in the riser's shade and holding dirt; a path worn lighter up the
// middle; a slab here and there broken and sunk, full of rubble; and the
// hillside taking the flight back, grass over the ends of the treads, turf
// over its head and grass grown up its foot.
const BROKEN_PART: f32 = 0.25;
const FOOT_PART: f32 = 0.75;
const HEAD_PART: f32 = 0.9;

fn stair(in: VertexOutput) -> vec4<f32> {
    let n = normalize(in.world_normal);
    let x = floor(in.uv.x * in.color.g * 32.0);
    if in.color.a < 0.5 {
        return bank(in, x);
    }
    let part = in.color.r;
    let tread = n.y > 0.5;
    let fx = in.color.b;
    let greens = turfs(over_the_lip(in));
    let tufts = TUFT;

    if abs(part - FOOT_PART) < 0.1 || part > HEAD_PART - 0.05 {
        // A riser at the flight's foot or head: stone, with grass grown up
        // it from the lawn in front, or turf hung over it from the lawn above.
        let h = in.uv.y;
        var colour = rock(1 + i32(round(hash(vec2<i32>(i32(x / 11.0), 3)) * 1.4 - 0.7)));
        if (x - 11.0 * floor(x / 11.0)) < 1.0 {
            colour = rock(0);
        }
        let reach = (1.0 + floor(hash(vec2<i32>(i32(x), 913)) * 3.6)) / TEXELS;
        if h < reach && hash(vec2<i32>(i32(x), 914)) < 0.75 {
            if part > HEAD_PART - 0.05 {
                colour = select(greens[i32(hash(vec2<i32>(i32(x), 915)) * 2.4)], greens[0] * UNDER, h > reach - 1.0 / TEXELS);
            } else {
                colour = select(tufts[1], tufts[0], h < reach * 0.4);
            }
        }
        return vec4<f32>(linear(colour * lit(n)), 1.0);
    }

    let u = in.uv.y * STEPS;
    let step = i32(floor(u + 1e-3));
    let within = u - floor(u + 1e-3);
    let row = i32(floor(within * TEXELS / STEPS));

    if abs(part - BROKEN_PART) < 0.1 {
        // Broken and sunk: rubble and earth in the hole, sharp rock round it.
        let grain = hash(vec2<i32>(i32(x), row + step * 17) + vec2<i32>(21, 12));
        var colour: vec3<f32>;
        if tread {
            colour = SOIL[i32(grain * 2.9)];
            let chunk = stones(vec2<f32>(x, f32(row)) + 0.5, vec2<f32>(5.0, 3.0), step * 7 + 3, 0.6, 1.0, 1.8, 4.0);
            if chunk.found {
                colour = rock(2 + i32(chunk.light));
            } else if grain > 0.9 {
                colour = greens[0];
            }
        } else {
            colour = select(rock(1), SOIL[0], grain < 0.35);
        }
        return vec4<f32>(linear(colour * select(lit(n), 1.0, tread)), 1.0);
    }

    let width = 9.0 + floor(hash(vec2<i32>(step, 5)) * 7.0);
    let offset = floor(hash(vec2<i32>(step, 9)) * width);
    let slab = i32(floor((x + offset) / width));
    let joint = (x + offset) - width * floor((x + offset) / width) < 1.0;
    let worn = 1.0 - abs(fx - 0.5) * 2.0;

    var tone = select(1, 3, tread) + i32(round(hash(vec2<i32>(slab, step) + vec2<i32>(13, 2)) * 1.4 - 0.7));
    var colour: vec3<f32>;
    if tread {
        if within > 0.8 {
            tone = select(4, tone - 1, hash(vec2<i32>(i32(x), step) + vec2<i32>(3, 33)) < 0.18);
        } else if worn > 0.55 && hash(vec2<i32>(i32(x), row + step * 9) + vec2<i32>(1, 44)) < worn * 0.6 {
            tone += 1;
        }
        colour = rock(tone);
        if within < 0.18 && hash(vec2<i32>(i32(x), step) + vec2<i32>(8, 8)) < 0.55 {
            colour = SOIL[select(0, 1, within > 0.09)];
        }
    } else {
        colour = rock(tone);
        if hash(vec2<i32>(slab, step) + vec2<i32>(40, 4)) < 0.15 && hash(vec2<i32>(i32(x), row) + vec2<i32>(4, 40)) < 0.6 {
            colour = moss(0);
        }
    }
    if joint {
        // A joint is dark, or holds moss, or a tuft growing out of it.
        let roll = hash(vec2<i32>(i32(x), step) + vec2<i32>(7, 70));
        colour = select(select(rock(0), moss(0), roll < 0.35), tufts[1], tread && roll < 0.12);
    }
    let crack = hash(vec2<i32>(slab, step) + vec2<i32>(66, 6)) < 0.2
        && abs(x - (floor((x + offset) / width) * width - offset + width * 0.5 + f32(row) * 0.7)) < 0.6;
    if crack {
        colour = rock(0);
    }

    // The flight's ends grown over from the hillside, in clumps with a
    // shaded edge rather than a scatter of pixels.
    let edge = min(fx, 1.0 - fx);
    let clump = wave(x * 0.13 + f32(step) * 2.9, 801) * 0.75 + wave(x * 0.41 + f32(row) * 0.3, 802) * 0.25;
    let grown = edge * 6.0 + 0.5;
    if clump > grown {
        colour = select(greens[select(1, 0, clump < grown + 0.12)], greens[0] * UNDER, clump < grown + 0.04);
    }
    let light = select(lit(n), 1.0, tread);
    return vec4<f32>(linear(colour * light), 1.0);
}

// The earth down a flight's open side: turf hanging from its lip in drapes,
// earth below with the odd stone in it.
fn bank(in: VertexOutput, x: f32) -> vec4<f32> {
    let n = normalize(in.world_normal);
    let down = in.uv.y;
    // Turf only here and there, or every step's side wears a green rim.
    let drape = select(0.0, 1.5 / TEXELS + (wave(x * 0.17, 811) - 0.55) * 0.6, wave(x * 0.17, 811) > 0.55);
    let ragged = drape - hash(vec2<i32>(i32(x), 812)) * 2.0 / TEXELS;
    var colour: vec3<f32>;
    if down < ragged {
        let greens = turfs(over_the_lip(in));
        colour = select(greens[i32(hash(vec2<i32>(i32(x), i32(down * TEXELS))) * 2.4)], greens[0] * UNDER, down > ragged - 1.0 / TEXELS);
    } else {
        let grain = hash(vec2<i32>(i32(x), i32(down * TEXELS)) + vec2<i32>(5, 9));
        colour = SOIL[clamp(i32(grain * 2.6) - i32(down * 1.2), 0, 2)];
        if grain > 0.94 {
            colour = rock(2);
        }
    }
    return vec4<f32>(linear(colour * lit(n)), 1.0);
}
