// The map: the planet as a ball seen square on, every pixel worked out to
// the cell it lies in. The arithmetic is `hexglobe`'s (`cell_at`), kept the
// same here: a face of the icosahedron, then that face's three slices laid
// flat area for area, then the nearest point of the face's lattice.

import bevy_render::globals::Globals;
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

@group(0) @binding(1) var<uniform> globals: Globals;

struct Map {
    // The eye's right, up and the way it looks from, in the planet's axes;
    // the fourth of `toward` is how much of the planet's radius half the
    // picture's height shows.
    right: vec4<f32>,
    up: vec4<f32>,
    toward: vec4<f32>,
    // Where the player is, and the grid's frequency.
    here: vec4<f32>,
    // The coarse grid's frequency, drawn when the cells are too fine to see.
    coarse: vec4<f32>,
    // Home: its face, and its weights on the face's corners.
    home: vec4<i32>,
    // The eye's right, up and way along the world's axes, east and up and
    // south; then the planet's radius, the island picture's half-width, and
    // whether it is baked.
    right_laid: vec4<f32>,
    up_laid: vec4<f32>,
    toward_laid: vec4<f32>,
    // The player on the picture in radii from its middle, whether on this
    // side of the planet, and how opaque the map is.
    mark: vec4<f32>,
    // The city's picture: its middle on the world's ground, its half-width,
    // and whether there is one.
    town: vec4<f32>,
    // The land's picture: its half-width, and whether it is baked.
    land: vec4<f32>,
    // Whether the whole planet's picture is baked.
    whole: vec4<f32>,
    // The picture about a place: its east with its reach in radii, its north
    // with whether it is baked, and the way to its middle.
    about_right: vec4<f32>,
    about_up: vec4<f32>,
    about_toward: vec4<f32>,
    corners: array<vec4<f32>, 12>,
    faces: array<vec4<u32>, 20>,
}

@group(1) @binding(0) var<uniform> map: Map;
// The home island from above: its lit ground, and its height about the
// sea's level, the shore at a half.
@group(1) @binding(1) var island: texture_2d<f32>;
@group(1) @binding(2) var island_sampler: sampler;
// The city from above, its roofs toned by height; nought where the sky
// shows between them.
@group(1) @binding(3) var town: texture_2d<f32>;
@group(1) @binding(4) var town_sampler: sampler;
// The planet's land about home, as the island's picture, coarser and wider.
@group(1) @binding(5) var land: texture_2d<f32>;
@group(1) @binding(6) var land_sampler: sampler;
// All the planet's land, longitude across from the west and latitude down
// from the north pole.
@group(1) @binding(7) var whole: texture_2d<f32>;
@group(1) @binding(8) var whole_sampler: sampler;
// The land about where the map was last still, finer.
@group(1) @binding(9) var about: texture_2d<f32>;
@group(1) @binding(10) var about_sampler: sampler;

const PI: f32 = 3.14159265;
// A slice's ground: a sixtieth of the sphere.
const GROUND: f32 = 0.20943951;

const SEA: vec3<f32> = vec3(0.03, 0.11, 0.19);
const LINE: vec3<f32> = vec3(0.55, 0.75, 0.9);
const HOME: vec3<f32> = vec3(1.0, 0.8, 0.3);
const HERE: vec3<f32> = vec3(1.0, 0.35, 0.3);
const SHALLOWS: vec3<f32> = vec3(0.07, 0.36, 0.40);
const FOAM: vec3<f32> = vec3(0.78, 0.88, 0.89);

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
        mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x),
        u.y,
    );
}

fn fbm(p: vec2<f32>) -> f32 {
    return noise(p) * 0.55 + noise(p * 2.03 + 17.0) * 0.3 + noise(p * 4.1 + 41.0) * 0.15;
}

// Ground from a picture of it over the sea's colour: shallows by its fourth
// channel, the land past its middle.
fn charted(sea: vec3<f32>, read: vec4<f32>) -> vec3<f32> {
    let shoal = smoothstep(0.2, 0.5, read.a);
    return mix(mix(sea, SHALLOWS, shoal * shoal), read.rgb, smoothstep(0.49, 0.51, read.a));
}

fn face_of(way: vec3<f32>) -> u32 {
    var best = 0u;
    var most = -2.0;
    for (var n = 0u; n < 20u; n++) {
        let f = map.faces[n];
        let middle = normalize(map.corners[f.x].xyz + map.corners[f.y].xyz + map.corners[f.z].xyz);
        let facing = dot(middle, way);
        if facing > most {
            most = facing;
            best = n;
        }
    }
    return best;
}

// A way's weights on its face's corners, summing to one, by area.
fn pressed(face: u32, way: vec3<f32>) -> vec3<f32> {
    let f = map.faces[face];
    let corners = array<vec3<f32>, 3>(map.corners[f.x].xyz, map.corners[f.y].xyz, map.corners[f.z].xyz);
    let raw = vec3(
        dot(cross(corners[1], corners[2]), way),
        dot(cross(corners[2], corners[0]), way),
        dot(cross(corners[0], corners[1]), way),
    ) * sign(dot(corners[0], cross(corners[1], corners[2])));
    var least = 0u;
    if raw.y < raw[least] { least = 1u; }
    if raw.z < raw[least] { least = 2u; }
    let one = (least + 1u) % 3u;
    let other = (least + 2u) % 3u;
    let middle = normalize(corners[0] + corners[1] + corners[2]);
    let near = corners[one];
    let far = corners[other];
    var weights = vec3(1.0 / 3.0);
    let gap = distance(way, middle);
    if gap < 1e-7 {
        return weights;
    }
    var rim = normalize(cross(cross(middle, way), cross(near, far)));
    if dot(rim, middle) < 0.0 {
        rim = -rim;
    }
    let swept = 2.0 * atan2(
        abs(dot(middle, cross(near, rim))),
        1.0 + dot(middle, near) + dot(near, rim) + dot(rim, middle),
    );
    let share = clamp(swept / GROUND, 0.0, 1.0);
    let out = min(gap / distance(rim, middle), 1.0);
    weights[least] = (1.0 - out) / 3.0;
    weights[one] = (1.0 - out) / 3.0 + out * (1.0 - share);
    weights[other] = (1.0 - out) / 3.0 + out * share;
    return weights;
}

struct Spot {
    // The cell's weights, whole numbers summing to the frequency.
    cell: vec3<i32>,
    // Nought at the cell's middle, one on its border.
    edge: f32,
}

fn spot(weights: vec3<f32>, frequency: f32) -> Spot {
    let exact = weights * frequency;
    var whole = round(exact);
    let off = abs(exact - whole);
    if off.x >= off.y && off.x >= off.z {
        whole.x = frequency - whole.y - whole.z;
    } else if off.y >= off.z {
        whole.y = frequency - whole.x - whole.z;
    } else {
        whole.z = frequency - whole.x - whole.y;
    }
    let part = exact - whole;
    let edge = max(abs(part.x - part.y), max(abs(part.y - part.z), abs(part.z - part.x)));
    return Spot(vec3<i32>(whole), edge);
}

// How much of a line a border is here, a pixel or two wide: thinner, a
// pixel's middle missed it on some slants and the line came out in dashes.
fn line(edge: f32) -> f32 {
    let wide = max(fwidth(edge), 1e-5);
    return smoothstep(1.0 - wide * 1.6, 1.0 - wide * 0.6, edge);
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let span = map.toward.w;
    let at = (in.uv - 0.5) * vec2(in.size.x / in.size.y, -1.0) * 2.0 * span;
    let off = dot(at, at);
    // A pixel's width in the planet's radius, for the limb's soft edge.
    let pixel = 2.0 * span / in.size.y;
    if off > 1.0 {
        // The air, as a thin glow round the ball.
        let glow = exp(-(sqrt(off) - 1.0) / max(0.015, pixel * 3.0));
        return vec4(vec3(0.25, 0.5, 0.9) * glow * 0.35, 0.92 * map.mark.w);
    }
    let depth = sqrt(1.0 - off);
    let way = normalize(map.right.xyz * at.x + map.up.xyz * at.y + map.toward.xyz * depth);
    let face = face_of(way);
    let weights = pressed(face, way);

    let frequency = map.here.w;
    let fine = spot(weights, frequency);
    let coarse = spot(weights, map.coarse.x);
    // Pixels across a cell, about: the lines are let go as they close up.
    let across = 1.12 / frequency / pixel;
    let fine_shown = smoothstep(5.0, 14.0, across);

    var colour = SEA * (0.55 + 0.45 * depth);

    // All the land, the shadowed side of the ball darker as its sea is.
    if map.whole.x > 0.0 {
        let uv = vec2(atan2(way.z, way.x) / (2.0 * PI) + 0.5, acos(clamp(way.y, -1.0, 1.0)) / PI);
        let read = textureSampleLevel(whole, whole_sampler, uv, 0.0);
        colour = charted(colour, vec4(read.rgb * (0.55 + 0.45 * depth), read.a));
    }
    // Finer about where the map was last still.
    let facing = dot(way, map.about_toward.xyz);
    if map.about_up.w > 0.0 && facing > 0.2 {
        let reach = map.about_right.w;
        let flat = vec2(dot(way, map.about_right.xyz), dot(way, map.about_up.xyz)) / facing;
        let uv = vec2(flat.x, -flat.y) / (2.0 * reach) + 0.5;
        let rim = min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y));
        if rim > 0.0 {
            let read = textureSampleLevel(about, about_sampler, uv, 0.0);
            let sea = SEA * (0.55 + 0.45 * depth);
            let drawn = charted(sea, vec4(read.rgb * (0.55 + 0.45 * depth), read.a));
            colour = mix(colour, drawn, smoothstep(0.0, 0.02, rim));
        }
    }

    // The island, where the picture of it reaches and a texel of it is not
    // lost in a pixel.
    let radius = map.right_laid.w;
    let metres = pixel * radius;
    let lying = map.right_laid.xyz * at.x + map.up_laid.xyz * at.y + map.toward_laid.xyz * depth;
    let near = 1.0 - smoothstep(8.0, 30.0, metres);
    // The city is wider than the island and stays drawn from further out.
    let wide = 1.0 - smoothstep(20.0, 70.0, metres);
    // The land about home, under the island's own picture, from further out.
    let far = (1.0 - smoothstep(150.0, 600.0, metres)) * map.land.y;
    if lying.y > 0.2 && far > 0.0 {
        let ground = lying.xz / lying.y * radius;
        let uv = ground / (2.0 * map.land.x) + 0.5;
        let rim = min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y));
        let read = textureSampleLevel(land, land_sampler, clamp(uv, vec2(0.0), vec2(1.0)), 0.0);
        let shoal = smoothstep(0.2, 0.5, read.a);
        let sea = mix(colour, SHALLOWS, shoal * shoal);
        let charted = mix(sea, read.rgb, smoothstep(0.49, 0.51, read.a));
        colour = mix(colour, charted, smoothstep(0.0, 0.03, rim) * far);
    }
    if lying.y > 0.2 && wide > 0.0 {
        let ground = lying.xz / lying.y * radius;
        let uv = ground / (2.0 * map.up_laid.w) + 0.5;
        let rim = min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y));
        let drawn = smoothstep(0.0, 0.05, rim) * map.toward_laid.w * near;
        let read = textureSampleLevel(island, island_sampler, clamp(uv, vec2(0.0), vec2(1.0)), 0.0);
        let time = globals.time;

        let shoal = smoothstep(0.2, 0.5, read.a);
        var sea = mix(colour, SHALLOWS, shoal * shoal);
        // The swash, in and out along the shore.
        let wash = 0.47 + 0.012 * sin(time * 0.9 + fbm(ground / 30.0) * 12.0);
        sea = mix(sea, FOAM, smoothstep(wash, 0.5, read.a) * 0.8);
        let charted = mix(sea, read.rgb, smoothstep(0.497, 0.503, read.a));
        colour = mix(colour, charted, drawn);

        // Cloud shadow drifting over it, as over rareicon's.
        let cloud = smoothstep(0.52, 0.72, fbm((ground + vec2(time * 3.0, time * 1.4)) / 260.0));
        colour *= 1.0 - cloud * 0.28 * near;

        // The city stands over all of it, clouds and their shadow too.
        let over = (ground - map.town.xy) / (2.0 * map.town.z) + 0.5;
        let roofs = textureSampleLevel(town, town_sampler, clamp(over, vec2(0.0), vec2(1.0)), 0.0);
        colour = mix(colour, roofs.rgb / max(roofs.a, 1e-3), roofs.a * map.town.w * wide);
    }
    let home = i32(face) == map.home.x && all(fine.cell == map.home.yzw);
    if home {
        // A wash from far off; near to, the ground is its own colour and
        // home is its border.
        colour = mix(colour, HOME, mix(0.45, 0.0, near));
    }
    colour = mix(colour, LINE, line(coarse.edge) * mix(0.5, 0.25, fine_shown));
    colour = mix(colour, LINE, line(fine.edge) * fine_shown * 0.7);
    if home {
        colour = mix(colour, HOME, line(fine.edge) * fine_shown);
    }
    // Too far out to show as a cell, home is a ring.
    // Pixels off, by the straight gap: an angle this small has no cosine
    // to speak of.
    let to_home = distance(way, map.coarse.yzw) / pixel;
    let ring = (1.0 - fine_shown) * (1.0 - smoothstep(1.0, 2.5, abs(to_home - 9.0)));
    colour = mix(colour, HOME, ring);
    // The player: a dot in a white rim, and a ring going out from it.
    let apart = distance(at, map.mark.xy) / pixel + (1.0 - map.mark.z) * 1e6;
    let pulse = fract(globals.time * 0.6);
    let going = (1.0 - smoothstep(0.8, 2.0, abs(apart - mix(7.0, 22.0, pulse)))) * (1.0 - pulse);
    colour = mix(colour, vec3(1.0), max(going, 1.0 - smoothstep(5.5, 7.0, apart)));
    colour = mix(colour, HERE, 1.0 - smoothstep(3.5, 5.0, apart));
    return vec4(colour, map.mark.w);
}
