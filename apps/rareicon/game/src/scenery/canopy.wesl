// Atlas texels are `leaf::Baked` data: R ramp step, G distance out of the wood
// (0 twig, 1 tip), B detail field, A leaf mask. Colours only ever come from
// indexing a ramp; nothing here multiplies, blends or lights them. The view's
// constants are put in front of this; see `iso::shader_constants`.

import bevy_pbr::{
    render::mesh_functions,
    render::mesh_view_bindings::globals,
    render::view_transformations::position_world_to_clip,
};
import rareicon::scenery::weather;

struct Material {
    // x growth 0..1, y waxing (1) or waning (0), z turn spread, w mark strength.
    season: vec4<f32>,

    // x sway in world units, y wave speed, z wavelength (smaller is longer), w gust;
    // x and w at full strength, scaled by `weather::strength`.
    wind: vec4<f32>,

    // x drawings across, y bands down, z unused, w shade strength 0..1 from
    // `actor::shadow::shade`.
    grid: vec4<f32>,

    // x fall angle in radians, y how fast it is turning, z shake throw in pixels,
    // w shake beat. All zero for a tree that is standing still.
    fell: vec4<f32>,

    // xy ground offset per pixel of height, from `actor::shadow::throw_at`: the
    // same one the figures are thrown along, so they agree hour by hour.
    thrown: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: Material;

// `iso::globals`: texel 0 the middle of the player's body in the scene, w one
// while there is one; texel 3 likewise the lift mouth they are near.
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var iso_globals: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(3) var atlas: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var atlas_sampler: sampler;

@group(constants::MATERIAL_BIND_GROUP) @binding(5) var wood: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var wood_sampler: sampler;

// Twins of `leaf::SUMMER` / `leaf::AUTUMN`, checked by a test in canopy.rs.
const SUMMER = array<vec3<f32>, 6>(
    vec3<f32>(214.0, 226.0, 138.0) / 255.0,
    vec3<f32>(168.0, 198.0, 100.0) / 255.0,
    vec3<f32>(106.0, 138.0, 64.0) / 255.0,
    vec3<f32>(72.0, 106.0, 70.0) / 255.0,
    vec3<f32>(40.0, 72.0, 73.0) / 255.0,
    vec3<f32>(18.0, 37.0, 45.0) / 255.0,
);

const AUTUMN = array<vec3<f32>, 6>(
    vec3<f32>(238.0, 204.0, 122.0) / 255.0,
    vec3<f32>(206.0, 160.0, 70.0) / 255.0,
    vec3<f32>(176.0, 128.0, 54.0) / 255.0,
    vec3<f32>(134.0, 85.0, 45.0) / 255.0,
    vec3<f32>(86.0, 54.0, 45.0) / 255.0,
    vec3<f32>(38.0, 27.0, 32.0) / 255.0,
);

const TONES: f32 = 6.0;

// Twin of `leaf::LIGHT_END`.
const LIGHT_END: i32 = 1;

// Twin of `leaf::SPARSE_DEEPEST`.
const SPARSE_DEEPEST: f32 = 2.0;

// Tips ride the same wave as the crown's lean, slightly faster; an independent
// beat per spray reads as sparkle rather than wind.
const FLUTTER_RATE: f32 = 1.6;

// Texels shaken together; single texels read as sparkle.
const FLUTTER_LUMP: f32 = 3.0;

// Share of sprays that ever flutter. Rolled once per spray, not over time, or
// the crown becomes a different set of specks every second.
const FLUTTER_LOOSE: f32 = 0.34;

// Per-spray phase jitter in radians, so the gust front is ragged, not ruled.
const FLUTTER_RAGGED: f32 = 1.1;

// Sine threshold before a spray shifts; below it the spray holds still, which
// avoids constant shimmer.
const FLUTTER_HELD: f32 = 0.72;

const FLUTTER_SHARE: f32 = 0.10;

const FLUTTER_FAVOURS: f32 = 3.0;

// Above FLUTTER_HELD so the pale-side flash sits inside the moving band rather
// than glittering anywhere in the crown.
const FLUTTER_TURNED: f32 = 0.90;

const TAU: f32 = 6.2831855;

// Radians of lag per radian per second the trunk is turning, at the outermost
// leaf. The crown answers the fall late, so it whips rather than swinging as
// one board.
const WHIP: f32 = 0.09;

// Seconds for the push to reach the outermost leaf.
const LAG: f32 = 0.22;

// Share of the swing spent lifting rather than leaning.
const RISE: f32 = 0.25;

// Twin of `leaf::TURN_RAGGED`.
const TURN_RAGGED: f32 = 0.34;

// Twin of `stone::RING`, the colour every selection is outlined in.
const RING_TONE = vec3<f32>(255.0, 246.0, 214.0) / 255.0;

// Twin of `rareicon_world::props::GROUND_SQUASH` and `actor::shadow::GROUND_SQUASH`: how much of
// its height anything lying on the ground keeps on the screen. Change one,
// change all three, or the tree lies on a different floor than it stands on.
const GROUND_SQUASH: f32 = 0.46;

// Twins of `canopy::RING_BY_WOOD` / `RING_IS_LEAF` / `RING_BY_LEAF`.
const RING_BY_WOOD: u32 = 1u;
const RING_IS_LEAF: u32 = 2u;
const RING_BY_LEAF: u32 = 4u;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // Sway weight, what to read (below 0 a leaf mass, 1 wood, 2 ring), shadow height + 1
    // (0 = not a shadow), phase. In the mesh's colour slot.
    @location(5) sway: vec4<f32>,
};

struct Canopy {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world_position: vec4<f32>,
    @location(2) wooden: f32,
    @location(3) shade: f32,
    // Once per vertex rather than per pixel; it is the same everywhere.
    @location(4) strength: f32,
    // Where it stands in the scene, which `world_position` is not: that is
    // the 2D world's pixels the wind is phased by, and asked how near the
    // player a texel was, no tree was ever seen through.
    @location(5) scene: vec3<f32>,
};

fn turned(at: vec2<f32>, angle: f32) -> vec2<f32> {
    let cs = cos(angle);
    let sn = sin(angle);
    return vec2<f32>(at.x * cs - at.y * sn, at.x * sn + at.y * cs);
}

@vertex
fn vertex(vertex: Vertex) -> Canopy {
    var out: Canopy;
    out.uv = vertex.uv;
    out.wooden = vertex.sway.y;
    out.shade = vertex.sway.z;
    let strength = weather::strength(globals.time);
    out.strength = strength;

    // Foot at the origin, so every turn here is about the point the tree
    // stands on -- the same point the transform turns it about.
    var at = vertex.position.xy;

    // The crown lags the trunk by how fast the trunk is going over.
    if material.fell.y != 0.0 {
        at = turned(at, -material.fell.y * WHIP * vertex.sway.x);
    }

    // The pool is ink on the ground: the transform's fall is undone so it
    // stays where the tree stood.
    if vertex.sway.y > 2.5 {
        at = turned(at, -material.fell.x);
    }

    // Thrown here rather than baked, so the shade shortens and sharpens as the
    // tree comes down instead of turning over with it, and runs out long when
    // the sun is low.
    if vertex.sway.z > 0.0 {
        let stood = turned(at, material.fell.x);
        if vertex.sway.y > 0.5 {
            // A trunk is a post: every texel goes down the sun by its own
            // height, which is the shear a figure beside it is drawn with.
            let high = max(stood.y, 0.0);
            at = turned(vec2<f32>(stood.x + high * material.thrown.x, high * material.thrown.y), -material.fell.x);
            out.shade = high + 1.0;
        } else {
            // A leaf mass is as deep as it is wide, and the canvas only holds
            // its front. Sheared, a round crown pulls out into a diagonal
            // smear; laid down instead -- the whole mass carried to where its
            // middle lands and squashed onto the ground there -- it keeps the
            // width it has and gains the depth it should have had.
            let mid = turned(vec2<f32>(0.0, vertex.sway.z - 1.0), material.fell.x).y;
            let ground = vec2<f32>(
                stood.x + mid * material.thrown.x,
                (stood.y - mid) * GROUND_SQUASH + mid * material.thrown.y,
            );
            at = turned(ground, -material.fell.x);
            out.shade = max(mid, 0.0) + 1.0;
        }
    }

    let foot = mesh_functions::get_world_from_local(vertex.instance_index)[3].xyz;
    // The 2D world the wind and the flutter are phased by.
    var world = vec4<f32>(foot.x * 16.0 + at.x, -foot.z * 16.0 + at.y, 0.0, 1.0);

    let lag = vertex.sway.x * LAG;
    let own = vertex.sway.w;
    let phase = (globals.time - lag) * material.wind.y + world.x * material.wind.z + own;
    let gust = sin((globals.time - lag) * material.wind.y * 0.23 + world.x * material.wind.z * 0.31 + own) * (material.wind.w * strength);
    let struck = material.fell.z * vertex.sway.x * sin(material.fell.w + own);
    let swing = (sin(phase) + gust) * (material.wind.x * strength) * vertex.sway.x + struck;
    world.x += round(swing);
    world.y += round(abs(swing) * RISE);

    let swayed = vec2<f32>(round(swing), round(abs(swing) * RISE));
    // The roots and the stump stay where the tree stood; the rest goes over
    // from the top of the stump. What lies on the ground was turned back by
    // the 2D stage about the foot, so it is turned again about the foot.
    let pivot = vec2<f32>(0.0, ISO_STUMP);
    var drawn: vec2<f32>;
    if vertex.sway.z > 0.0 || vertex.sway.y > 2.5 {
        drawn = turned(at, material.fell.x) + swayed;
    } else if vertex.sway.y > 0.5 && vertex.position.y <= ISO_STUMP {
        drawn = vertex.position.xy + swayed;
    } else {
        drawn = turned(at - pivot, material.fell.x) + pivot + swayed;
    }
    var placed: vec3<f32>;
    if vertex.sway.z > 0.0 || vertex.sway.y > 2.5 {
        // A screen pixel down the ground is two of the ground's.
        placed = foot + ACROSS * (drawn.x / ISO_K) + TOWARD * (-drawn.y / (ISO_K * ISO_SQUASH)) + vec3<f32>(0.0, 0.04, 0.0);
    } else if vertex.sway.y > 0.5 && vertex.position.y <= 0.0 {
        // Below the ground line the art is roots spreading toward the viewer:
        // stood up with the trunk they would go into the ground. The line
        // itself is lifted with them, or the strip tilts down to meet the
        // ground at the trunk and loses to it there.
        // Lifted toward the eye rather than up, which would move them up the
        // screen off the foot of the trunk they grow from.
        placed = foot + ACROSS * (drawn.x / ISO_K) + TOWARD * (-drawn.y / (ISO_K * ISO_SQUASH)) + BACK * 0.05;
    } else {
        placed = foot + ACROSS * (drawn.x / ISO_K) + UPWARD * (drawn.y / ISO_K);
    }

    out.world_position = world;
    out.scene = placed;
    out.position = position_world_to_clip(placed);
    return out;
}

// Twin of `canopy::MASS_STEP`: every mass shares the leaf band, and the alpha
// says whose a texel is.
const MASS_STEP: f32 = 16.0;

fn mass_of(texel: vec4<f32>) -> f32 {
    return round((1.0 - texel.a) * 255.0 / MASS_STEP);
}

// Twin of `canopy::leaf_of`.
fn own_mass(wooden: f32) -> f32 {
    return round(-wooden) - 1.0;
}

fn cell_of(uv: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(1.0, 1.0) / material.grid.xy;
    return vec4<f32>(floor(uv / size) * size, size);
}

// Clamped into this pixel's cell so a mark never reads the neighbouring tree.
fn detail_at(uv: vec2<f32>, cell: vec4<f32>, step: vec2<f32>, mass: f32) -> f32 {
    let at = clamp(uv + step, cell.xy, cell.xy + cell.zw - vec2<f32>(1e-6));
    let texel = textureSampleLevel(atlas, atlas_sampler, at, 0.0);
    return select(0.0, texel.b, texel.a >= 0.5 && mass_of(texel) == mass);
}

// Twin of the test in `leaf::Season::tone`.
fn in_leaf(out: f32) -> bool {
    return material.season.x > 0.0 && out <= material.season.x;
}

// Matches the character shadow ink so shades do not differ under a tree.
const SHADE_ALPHA: f32 = 104.0 / 255.0;

// World units of height at which a shadow is fully soft; more than a full
// crown, so nothing a tree owns ever reaches the softest the blur goes.
const SHADE_SOFTENS: f32 = 130.0;

// The trunk's own share of that: it is read as one shape, so it holds together
// further from the ground than a spray of leaves does. Low, because the figure
// standing beside it is sheared with no softening at all and the two are read
// side by side.
const TRUNK_SOFTENS: f32 = 0.20;

// No soft edges in this palette, so softness is faked by fading (LIFTS) and
// punching holes (BREAKS) together; either alone does not read as blur. Both
// are kept small: enough of either and the shade stops being a shape and reads
// as dirt trodden into the grass, which is what a figure's own sharp-edged
// silhouette beside it gives away.
const SHADE_LIFTS: f32 = 0.12;
const SHADE_BREAKS: f32 = 0.10;

// The crown's share of the ink. Over the trunk's, and over a figure's: a body
// is one thickness of wool and a crown is leaf behind leaf behind leaf, so the
// two agreeing on the ink would make the tree the lighter of them. The trunk's
// bar still reads through it by being the one hard edge in the dapple.
const CROWN_INK: f32 = 1.35;

// `high` is carried from the vertex stage (`sway.z`) because throwing the
// crown flat loses it.
fn shade(high: f32, texel: vec2<f32>, uv: vec2<f32>, ink: f32) -> vec4<f32> {
    let sun = material.grid.w;
    if sun <= SHADE_FAINTEST {
        discard;
    }
    let soft = clamp(high / SHADE_SOFTENS, 0.0, 1.0);
    // Keyed to the atlas texel, not the screen, so holes travel with the
    // swaying crown instead of boiling.
    if roll(uv / texel + vec2<f32>(91.0, 7.0)) < soft * SHADE_BREAKS {
        discard;
    }
    return vec4<f32>(0.0, 0.0, 0.0, SHADE_ALPHA * ink * sun * (1.0 - soft * SHADE_LIFTS));
}

const SHADE_FAINTEST: f32 = 0.02;

// The ramps are sRGB bytes that never pass through an sRGB texture, so they
// are linearised by hand.
fn lit(colour: vec3<f32>) -> vec4<f32> {
    let low = colour / 12.92;
    let high = pow((colour + 0.055) / 1.055, vec3<f32>(2.4));
    return vec4<f32>(select(high, low, colour <= vec3<f32>(0.04045)), 1.0);
}

fn roll(texel: vec2<f32>) -> f32 {
    let spot = vec2<f32>(floor(texel));
    return fract(sin(dot(spot, vec2<f32>(12.9898, 78.233))) * 43758.5453);
}

// Every sample uses textureSampleLevel: implicit-derivative sampling must be in
// uniform control flow, and this shader branches per pixel. Chrome rejects the
// module otherwise; Safari does not.
// A felled tree fades out where it lies rather than going in a frame:
// `material.grid.z` is how far, on its own copy of the material.
@fragment
fn fragment(in: Canopy) -> @location(0) vec4<f32> {
    let colour = painted(in);
    // What lies on the ground -- the pool and the thrown shade -- hides
    // nobody, and is left.
    let upright = in.wooden < 2.5 && in.shade < 0.5;
    let through = select(0.0, CANOPY_THROUGH * seen_through(in.scene), upright);
    return vec4<f32>(colour.rgb, colour.a * (1.0 - material.grid.z) * (1.0 - through));
}

// How far a texel at `p` is seen through: one near the middle of the player's
// body on the screen, easing to nought across the round's rim, and nought for
// anything no nearer the camera than the body, which hides nothing of it.
fn seen_through(p: vec3<f32>) -> f32 {
    return max(seen_round(p, 0), seen_round(p, 3));
}

// `seen_through` round the point in globals texel `slot`: the player's body,
// or the mouth of a lift they are near.
fn seen_round(p: vec3<f32>, slot: i32) -> f32 {
    let see = textureLoad(iso_globals, vec2<i32>(slot, 0), 0);
    if see.w == 0.0 || dot(p, BACK) <= dot(see.xyz, BACK) {
        return 0.0;
    }
    let off = p - see.xyz;
    let apart = length(vec2<f32>(dot(off, ACROSS), dot(off, UPWARD))) / CANOPY_ROUND;
    return clamp((1.0 - apart) / CANOPY_RIM, 0.0, 1.0);
}

fn painted(in: Canopy) -> vec4<f32> {
    // The pool the tree stands in: the one part of the wood atlas that is ink
    // rather than wood, and the only thing drawn from it that is not solid.
    if in.wooden > 2.5 {
        let pool = textureSampleLevel(wood, wood_sampler, in.uv, 0.0);
        if pool.a < 0.02 || pool.a > 0.99 {
            discard;
        }
        return pool;
    }

    // The ring band holds thresholds, not an outline: a texel is on the ring
    // once a neighbour has grown and it has not.
    if in.wooden > 1.5 && in.wooden < 2.5 {
        let band = textureSampleLevel(atlas, atlas_sampler, in.uv, 0.0);
        if band.a < 0.5 {
            discard;
        }
        let flags = u32(round(band.b * 255.0));
        if (flags & RING_IS_LEAF) != 0u && in_leaf(band.g) {
            discard;
        }
        let beside = (flags & RING_BY_WOOD) != 0u
            || ((flags & RING_BY_LEAF) != 0u && in_leaf(band.r));
        if !beside {
            discard;
        }
        return lit(RING_TONE);
    }

    if in.wooden > 0.5 && in.shade > 0.5 {
        let bark = textureSampleLevel(wood, wood_sampler, in.uv, 0.0);
        if bark.a < 0.99 {
            discard;
        }
        let grain = 1.0 / vec2<f32>(textureDimensions(wood));
        // Held together where the crown's shade is broken up: a trunk is one
        // solid thing, and its bar is what ties the shade to the foot.
        return shade((in.shade - 1.0) * TRUNK_SOFTENS, grain, in.uv, 1.0);
    }

    // Wood is an sRGB texture, so it arrives already linear.
    if in.wooden > 0.5 {
        let bark = textureSampleLevel(wood, wood_sampler, in.uv, 0.0);
        if bark.a < 0.99 {
            discard;
        }
        return bark;
    }

    let texel = 1.0 / vec2<f32>(textureDimensions(atlas));
    let cell = cell_of(in.uv);

    let mass = own_mass(in.wooden);
    let still = textureSampleLevel(atlas, atlas_sampler, in.uv, 0.0);
    if still.a < 0.5 || mass_of(still) != mass {
        discard;
    }

    // Shadow uses the unshaken mask; flutter on the ground reads as boiling.
    if in.shade > 0.5 {
        if !in_leaf(still.g) {
            discard;
        }
        return shade(in.shade - 1.0, texel, in.uv, CROWN_INK);
    }

    // Tip flutter rides the vertex stage's wave so it crosses the crown as one
    // gust rather than unrelated twitches.
    let lump = floor(in.uv / texel / FLUTTER_LUMP);
    let ragged = (roll(lump) - 0.5) * 2.0 * FLUTTER_RAGGED;
    let gust = globals.time * material.wind.y * FLUTTER_RATE + in.world_position.x * material.wind.z + ragged;
    let swing = sin(gust);

    // Weighted by distance out of the wood: tips whip, boughs do not.
    let loose = roll(lump + vec2<f32>(7.0, 3.0)) < FLUTTER_LOOSE * in.strength * still.g;
    // Sideways only; adding vertical motion makes texels walk circles.
    let shift = select(0.0, sign(swing), loose && abs(swing) > FLUTTER_HELD);
    // Clamped to this tree's cell so it never reads the neighbour.
    let at = clamp(
        in.uv + vec2<f32>(shift * texel.x, 0.0),
        cell.xy,
        cell.xy + cell.zw - texel * 0.5,
    );
    let moved = textureSampleLevel(atlas, atlas_sampler, at, 0.0);

    // Only take the moved texel if it is leaf, or the silhouette and spring
    // crowns get punched full of holes.
    let carried = moved.a >= 0.5 && mass_of(moved) == mass && in_leaf(moved.g);
    let data = select(still, moved, carried);

    var tone = i32(round(data.r * (TONES - 1.0)));
    let out = data.g;
    let detail = data.b;

    if !in_leaf(out) {
        discard;
    }

    // Detail may lift one step, never into the structure's own light tones or
    // out of the darkest; unclamped it fills cavities with bright leaf.
    if detail > 0.0 && tone > LIGHT_END && tone < i32(TONES) - 1 {
        tone -= 1;
    }

    // Pale-side flash at the gust crest; tied to the same wave or it glitters.
    let turning = roll(lump + vec2<f32>(53.0, 11.0));
    let over = FLUTTER_SHARE * in.strength * mix(1.0, FLUTTER_FAVOURS, detail);
    if loose && turning < over && abs(swing) > FLUTTER_TURNED
        && tone > LIGHT_END && tone < i32(TONES) - 1 {
        tone -= 1;
    }

    // Marks follow the detail field's gradient so they sit on real clusters.
    if material.season.w > 0.0 {
        let across = detail_at(in.uv, cell, vec2<f32>(texel.x, 0.0), mass)
            - detail_at(in.uv, cell, vec2<f32>(-texel.x, 0.0), mass);
        let down = detail_at(in.uv, cell, vec2<f32>(0.0, texel.y), mass)
            - detail_at(in.uv, cell, vec2<f32>(0.0, -texel.y), mass);
        let slope = vec2<f32>(across, down);
        // Twin of `tree::LIGHT_2D`, canvas space.
        let toward = normalize(vec2<f32>(-0.62, -0.42));
        let facing = select(0.0, dot(normalize(slope), -toward), length(slope) > 0.0);
        let strong = roll(in.uv / texel) < material.season.w;
        if strong && facing > 0.45 && tone > LIGHT_END && tone < i32(TONES) - 1 {
            tone -= 1;
        } else if strong && facing < -0.45 && tone > 0 && tone < i32(TONES) - 1 {
            tone += 1;
        }
    }

    // Tones are baked off a full crown, so a sparse one caps its darkest step.
    // Twin of `leaf::Season::thinned`.
    let deepest = mix(SPARSE_DEEPEST, TONES - 1.0, sqrt(material.season.x));
    tone = clamp(tone, 0, min(i32(TONES) - 1, i32(round(deepest))));

    let turn = material.season.z;
    if turn <= 0.0 {
        return lit(SUMMER[tone]);
    }
    let jitter = roll(in.uv / texel + vec2<f32>(17.0, 31.0));
    // Outermost leaf turns first.
    let front = (1.0 - out) * (1.0 - TURN_RAGGED) + jitter * TURN_RAGGED;
    if turn >= front {
        return lit(AUTUMN[tone]);
    }
    return lit(SUMMER[tone]);
}
