// Only what moves on a pond; its bed is the ground below. Keyed to world
// position so a lake spanning chunks has no seams. The view's constants are
// put in front of this; see `iso::shader_constants`.

import bevy_pbr::{
    render::mesh_functions,
    render::mesh_view_bindings::globals,
    render::view_transformations::position_world_to_clip,
};
import rareicon::clouds;

// xy: where the mask's lower left corner is, in world. z: one world pixel in
// its texture coordinates.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> pond: vec4<f32>;

// r: how far from land, 0 at the waterline to 1 ten tiles out. g: shore
// nearness off the pond field, kept for the readout. b: distance to the
// waterline measured per texel and signed, a half at the line and running to
// one two tiles into the water, zero two tiles up the bank. a: water.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var mask: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var mask_sampler: sampler;

// Blood in the water, every pond reading the same: x of the first texel is how
// many; each after it is where in world pixels, born on `globals.time`, and how
// much, over its colour and its radius at the start.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var plumes: texture_2d<f32>;

// A river's bed: red what a pixel is in steps of eighty -- silt, stone, or the
// line round a stone -- and green its tone in steps of fifty. Two to a world
// pixel, as the rest of the art is drawn.
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var bed: texture_2d<f32>;

// `coast::sea_edge` a texel to a tile, over the same ground as the mask: the
// sea's own shore, which a lake's is not, and how far out past the ten tiles
// the red channel stops at.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var sea: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var sea_sampler: sampler;

// Round a chunk by a port, from `HARBOUR_OFFSET` tiles outside the mask's
// corner, a texel to a tile; see `water::harbour_for`. r: signed tiles out
// from a quay's face over `WALL_REACH`, a half at it. g: the same from a
// pier deck's edge over `DECK_REACH`, positive under it. b: how sheltered.
// a: a pile at the tile's south-west corner. Bound but unread where `pond.w`
// is nought.
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var harbour: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var harbour_sampler: sampler;

// What the sea texture's byte spans, in tiles; see `water::SEA_BELOW`.
const SEA_BELOW: f32 = 8.0;
const SEA_SPAN: f32 = 32.0;
// `coast::is_sea` counts four tiles back from the shore as the sea's, which is
// a river's mouth: the look changes over the stretch either side of that.
const SEA_FROM: f32 = -6.0;
const SEA_FULL: f32 = -2.0;

// The sea is banded by depth as the art bands everything, turquoise over the
// sand out to navy, rather than shaded smoothly: a smooth ramp over twenty
// tiles is one flat colour on any screen's worth of it. Linear, as the pond's
// are: written as they look on screen they came out washed pale.
const OCEAN_SURF: vec3<f32> = vec3<f32>(0.106, 0.428, 0.401);
const OCEAN_TEAL: vec3<f32> = vec3<f32>(0.029, 0.237, 0.325);
const OCEAN_MID: vec3<f32> = vec3<f32>(0.018, 0.133, 0.279);
const OCEAN_DEEP: vec3<f32> = vec3<f32>(0.016, 0.076, 0.218);
const OCEAN_NAVY: vec3<f32> = vec3<f32>(0.013, 0.043, 0.133);
// Tiles out where each band has taken over.
const OCEAN_TEAL_AT: f32 = 1.2;
const OCEAN_MID_AT: f32 = 3.0;
const OCEAN_DEEP_AT: f32 = 7.0;
const OCEAN_NAVY_AT: f32 = 13.0;
// The share of a band its edge is dithered over.
const OCEAN_BAND_SOFT: f32 = 0.15;
const OCEAN_SHALLOW_ALPHA: f32 = 0.55;
const OCEAN_OPAQUE_AT: f32 = 2.5;

// Two trains of swell in world space, crossing, bent by noise so no crest
// runs straight, both running up the screen so their crests lie across it as
// drawn waves do. World pixels a wave, and waves a second.
const OCEAN_SWELL_A: f32 = 72.0;
const OCEAN_SWELL_A_WAY: vec2<f32> = vec2<f32>(-0.60, 0.80);
const OCEAN_SWELL_A_SPEED: f32 = 0.11;
const OCEAN_SWELL_B: f32 = 41.0;
const OCEAN_SWELL_B_WAY: vec2<f32> = vec2<f32>(-0.82, 0.57);
const OCEAN_SWELL_B_SPEED: f32 = 0.16;
const OCEAN_BEND_SCALE: f32 = 0.009;
const OCEAN_BEND: f32 = 0.8;
// The heave lifts and drops the water a step of tone, dithered, so the open
// sea moves in broad bands where no depth band reaches.
const OCEAN_HEAVE_TONE: f32 = 0.075;
const OCEAN_HEAVE_SHIFT: f32 = 0.18;
// Crests: a line a pixel or two wide, broken into runs by a slow field.
const OCEAN_CREST: vec3<f32> = vec3<f32>(0.300, 0.560, 0.680);
const OCEAN_CREST_PX: f32 = 1.0;
const OCEAN_CREST_BREAK_SCALE: f32 = 0.13;
const OCEAN_CREST_BREAK: f32 = 0.62;
const OCEAN_CREST_STRENGTH: f32 = 0.42;
// Whitecaps: a crest breaking for a few seconds, in one cell of the sea in a
// handful, out past the shallows where the surf already breaks.
const OCEAN_CAP: vec3<f32> = vec3<f32>(0.880, 0.940, 0.950);
const OCEAN_CAP_CELL: f32 = 28.0;
const OCEAN_CAP_SHARE: f32 = 0.35;
const OCEAN_CAP_LIFE: f32 = 0.45;
const OCEAN_CAP_FROM: f32 = 4.0;

// Surf: lines of swell rolling in on the shore, a highlight out past the
// break and foam inside it, on the shore's own distance so they come in
// square to whatever way the shore runs. Tiles between lines, lines a second.
const SURF_SPACING: f32 = 1.9;
const SURF_SPEED: f32 = 0.16;
const SURF_WANDER_SCALE: f32 = 0.016;
const SURF_WANDER: f32 = 0.9;
const SURF_BREAK: f32 = 1.7;
const SURF_GONE: f32 = 8.0;
const SURF_FOAM: vec3<f32> = vec3<f32>(0.820, 0.910, 0.910);
const SURF_TRAIL: f32 = 0.14;
// How far the wash pulls back down the beach between waves, in the blue
// channel's two tiles, and the share of the cycle it takes to run back up.
const SURF_RECEDE: f32 = 0.30;
const SURF_RUSH: f32 = 0.14;
// Sand the wash has just left, wet enough to be dark, and the damp above it.
const WET_SAND: vec3<f32> = vec3<f32>(0.045, 0.050, 0.050);
const WET_SAND_ALPHA: f32 = 0.42;
const OCEAN_DAMP_BAND: f32 = 0.55 * 0.5;
const OCEAN_DAMP_ALPHA: f32 = 0.30;

// Tiles the sea's shore lies past the drawn waterline before the water is
// taken to stand against a face. A port's footprint reads as far out as the
// texture goes.
const STEEP_FROM: f32 = 3.0;
const STEEP_FULL: f32 = 7.0;

// A port's basin heaves and breaks at this share of the open coast's.
const HARBOUR_CALM: f32 = 0.5;

// A line of swell reaching a wall throws spray off it: out this many tiles at
// its height, over this share of the cycle between lines, in two-pixel drops.
const WALL_SPLASH_REACH: f32 = 1.6;
const WALL_SPLASH_LIFE: f32 = 0.25;
const WALL_SPRAY: f32 = 0.9;
const WALL_SPRAY_RATE: f32 = 9.0;
// The foam hugging the face, in tiles, which swells as a line strikes and
// settles over this share of the cycle.
const WALL_BAND: f32 = 0.3;
const WALL_PULSE: f32 = 1.4;
const WALL_PULSE_LIFE: f32 = 0.35;
// What comes back off the wall: two thin lines running out, tiles a cycle,
// gone by this share of it, the second this many tiles behind the first.
const WALL_BACKWASH_SPEED: f32 = 3.8;
const WALL_BACKWASH_LIFE: f32 = 0.6;
const WALL_BACKWASH_GAP: f32 = 0.55;
const WALL_BACKWASH: f32 = 0.6;

// The water under a pier's deck lies in its shadow.
const PIER_SHADE: f32 = 0.6;
// Cycles of swell the deck holds back, so a crest bows round a pier's end.
const PIER_LAG: f32 = 0.3;
// Tiles of foam lip round a deck at the top of a heave.
const PIER_LIP: f32 = 0.14;
// A pile stands in a ring of foam that rides the heave and sheds eddies:
// pixels out, and eddies a second.
const PILE_RING: f32 = 3.0;
const PILE_RING_HEAVE: f32 = 1.0;
const PILE_EDDY: f32 = 6.0;
const PILE_EDDY_RATE: f32 = 0.4;

// A 4x4 ordered dither on the world's pixels: noise dither on a band edge
// reads as grit, an ordered one as drawn.
fn bayer(p: vec2<f32>) -> f32 {
    let q = vec2<u32>(vec2<i32>(p) & vec2<i32>(3));
    let x0 = q.x & 1u;
    let y0 = q.y & 1u;
    let x1 = q.x >> 1u;
    let y1 = q.y >> 1u;
    return f32(((x0 ^ y0) << 3u) | (y0 << 2u) | ((x1 ^ y1) << 1u) | y1) / 16.0 + 1.0 / 32.0;
}

fn ocean_band(depth: f32, dither: f32) -> vec3<f32> {
    var pos = 4.5;
    if depth < OCEAN_TEAL_AT {
        pos = depth / OCEAN_TEAL_AT;
    } else if depth < OCEAN_MID_AT {
        pos = 1.0 + (depth - OCEAN_TEAL_AT) / (OCEAN_MID_AT - OCEAN_TEAL_AT);
    } else if depth < OCEAN_DEEP_AT {
        pos = 2.0 + (depth - OCEAN_MID_AT) / (OCEAN_DEEP_AT - OCEAN_MID_AT);
    } else if depth < OCEAN_NAVY_AT {
        pos = 3.0 + (depth - OCEAN_DEEP_AT) / (OCEAN_NAVY_AT - OCEAN_DEEP_AT);
    }
    let band = floor(pos + (dither - 0.5) * OCEAN_BAND_SOFT);
    if band < 0.5 {
        return OCEAN_SURF;
    } else if band < 1.5 {
        return OCEAN_TEAL;
    } else if band < 2.5 {
        return OCEAN_MID;
    } else if band < 3.5 {
        return OCEAN_DEEP;
    }
    return OCEAN_NAVY;
}

// Deep water is a colour of its own rather than a darker shallow: a pond that
// only darkens reads as a stain on the ground.
const SHALLOW: vec3<f32> = vec3<f32>(0.220, 0.520, 0.560);
const MID: vec3<f32> = vec3<f32>(0.055, 0.210, 0.400);
const DEEP: vec3<f32> = vec3<f32>(0.017, 0.075, 0.190);

// A river is clearer and greener than a pond, and never deep: its middle is
// five tiles from a bank at most, half of the red channel's ten.
const RIVER_SHALLOW: vec3<f32> = vec3<f32>(0.250, 0.560, 0.540);
const RIVER_DEEP: vec3<f32> = vec3<f32>(0.090, 0.300, 0.400);
const RIVER_DEEP_AT: f32 = 0.45;
const RIVER_ALPHA: f32 = 0.86;
// The bed's silt and stones, dark to light, and the line round a stone.
const SILT_DARK: vec3<f32> = vec3<f32>(0.330, 0.290, 0.210);
const SILT_LIGHT: vec3<f32> = vec3<f32>(0.560, 0.500, 0.370);
const STONE_DARK: vec3<f32> = vec3<f32>(0.300, 0.290, 0.270);
const STONE_LIGHT: vec3<f32> = vec3<f32>(0.720, 0.690, 0.630);
const STONE_LINE: vec3<f32> = vec3<f32>(0.180, 0.170, 0.150);
// How much of the water's own colour the bed is seen through, at the bank and
// in the middle of the stream.
const BED_SEEN_SHALLOW: f32 = 0.62;
const BED_SEEN_DEEP: f32 = 0.22;
// World pixels a second the current carries its light and streaks.
const RIVER_SPEED: f32 = 9.0;
// Streaks: slivers of broken water drawn out along the current, a little
// quicker than it, off the bank's foam.
const RIVER_STREAK_LONG: f32 = 0.025;
const RIVER_STREAK_ACROSS: f32 = 0.45;
const RIVER_STREAK_RUSH: f32 = 1.4;
const RIVER_STREAK_SHARE: f32 = 0.16;
const RIVER_STREAK_FROM: f32 = 0.08;
const RIVER_STREAK: f32 = 0.35;

// Where each colour has taken over, in the red channel's ten tiles.
const MID_AT: f32 = 0.30;
const DEEP_AT: f32 = 0.85;

// Half a step of the red channel, scattered per pixel and held still in the
// world. Ten tiles in a byte is a fine gradient, but a smoothstep flattens it
// further where it turns over, and a flat gradient in eight bits is a band.
const DITHER: f32 = 0.004;

// The shallows are thin: the sand of the bank carries on under them, which is
// what makes a shore rather than a boundary. Opaque a couple of tiles out.
const SHALLOW_ALPHA: f32 = 0.52;
const OPAQUE_AT: f32 = 0.22;

// Light thrown on the bed by the surface, so it only reaches where the bed is
// still in sight. A thin slice of a repeating ramp rather than a threshold:
// thresholds give blobs, slices give the closed loops of caustic light.
const CAUSTIC: vec3<f32> = vec3<f32>(0.450, 0.780, 0.820);
const CAUSTIC_SCALE: f32 = 0.055;
const CAUSTIC_BANDS: f32 = 2.6;
const CAUSTIC_SLICE: f32 = 0.10;
const CAUSTIC_DRIFT: f32 = 0.08;
const CAUSTIC_CRAWL: f32 = 0.012;
const CAUSTIC_GONE: f32 = 0.40;
const CAUSTIC_STRENGTH: f32 = 0.32;

// All of the following are in the mask's blue channel, where 1 is two tiles.
const TILE: f32 = 0.5;

// Nothing is kept clear: the mask is cut from the tileset's own rule, so the
// surface ends exactly where the tilemap's waterline is drawn.
const CLEAR: f32 = 0.0;

// Foam sits just inside the body's edge, wherever the lap has carried that.
// Three pixels of sixteen, the outermost of them near white: the water is
// thinnest where it runs up the wet sand, and that is the line a player reads
// the shore off.
const FOAM: vec3<f32> = vec3<f32>(0.360, 0.620, 0.640);
const FOAM_BAND: f32 = 0.19 * TILE;
const FOAM_CREST: vec3<f32> = vec3<f32>(0.780, 0.880, 0.890);
const FOAM_CREST_BAND: f32 = 0.07 * TILE;

// Foam over the shallows is thin water, not paint: left a little transparent so
// the sand under it still reads through, as the water beside it does.
const FOAM_ALPHA: f32 = 0.90;

// A pixel, in the blue channel's two tiles.
const FOAM_DITHER: f32 = 0.0625 * TILE;

// Sand the water has lately been over, darkened on the bank side of the line.
// Without it the surface ends against dry ground on the pixel it stops at, and
// a shore that goes from water to dry in one pixel reads as a cut.
const DAMP: vec3<f32> = vec3<f32>(0.060, 0.045, 0.032);
const DAMP_BAND: f32 = 0.42 * TILE;
const DAMP_ALPHA: f32 = 0.34;

// How far the foam line wanders off the measured distance, so it does not run
// parallel to the shore. Moved onto the threshold rather than onto the sampling
// point: reading the mask a couple of pixels to one side reads dry texels near
// the edge, whose distance is zero, and every one of those bit a hole in the
// line.
const EDGE_WANDER: f32 = 0.35 * TILE;

// Noise rather than waves. Crossed sines wander evenly, which is its own kind
// of regular: the line came out scalloped at the wavelength of whichever sine
// was longest. Two octaves, the coarse one bending whole stretches of shore
// and the fine one roughening the line within a few pixels.
const WARP_COARSE: f32 = 0.045;
const WARP_FINE: f32 = 0.155;
const WARP_COARSE_SHARE: f32 = 0.62;
const WARP_DRIFT: f32 = 0.12;

// Light on the open water: one speck to a cell of water, blinking on its own
// clock. A speck rather than a run of pixels: cut from a field that varies
// across the surface, the bright part came out as a streak lying along the
// field, and a pond of those reads as rain. Off the shore, where the foam is
// the event, and out of the deep, where no light reaches the bed.
const GLINT: vec3<f32> = vec3<f32>(0.800, 0.910, 0.920);
const GLINT_CELL: f32 = 9.0;
const GLINT_SHARE: f32 = 0.62;
const GLINT_EDGE: f32 = 0.86;
const GLINT_SPEED: f32 = 0.8;
const GLINT_FROM: f32 = 0.05;
const GLINT_GONE: f32 = 0.45;

// How far a lap pulls the edge back, and the fields that carry it. Only ever
// inward: run the other way and the surface climbs the bank it is drawn
// against.
const LAP: f32 = 0.45 * TILE;
const LAP_SCALE: f32 = 0.085;
const LAP_DRIFT: f32 = 0.035;

// The line thickens and thins along itself rather than breaking: it is what
// tells a player where the shore is, and a gap in it is a gap in that.
const FOAM_BREATH: f32 = 0.55;
const FOAM_BREATH_SCALE: f32 = 0.045;
const FOAM_BREATH_DRIFT: f32 = 0.06;

// A swell travelling along the shore, thickening the foam under its crest and
// thinning it in the trough. Slow: a pond has no current, and everything here
// first ran at the speed of open water, which read as a wake.
//
// Phased on how far along the shore a pixel lies, not on where it is in the
// world: the distance field's gradient points inland, so turning it a quarter
// gives the shore's own direction, and the projection onto that is a local arc
// length. Waves in world coordinates cross the shore at whatever angle it
// happens to run, which reads as weather rather than water.
const SWELL_WAVELENGTH: f32 = 46.0;
const SWELL_SPEED: f32 = 0.40;
const SWELL: f32 = 0.45;

// A second, longer one against it, so the shore is not one repeating tongue.
const SWELL_LONG: f32 = 2.7;
const SWELL_LONG_SHARE: f32 = 0.55;

// The most the swell and the noise together can thicken the foam by.
const FOAM_MOST_BREATH: f32 = 1.0 + 0.5 * SWELL * (1.0 + SWELL_LONG_SHARE) + 0.5 * FOAM_BREATH;

// The cloud itself, turned over in the surface, and the one place it is seen:
// the camera is below it, so drawn over the land it would hang in front of the
// world. Its shadow is laid over the whole picture, in `iso::shown`.
const SKY_STRENGTH: f32 = 0.6;

fn hash(p: vec2<f32>) -> f32 {
    // Not sin-based: sin hashes differ between drivers.
    let i = vec2<u32>(bitcast<u32>(p.x + 4096.0), bitcast<u32>(p.y + 4096.0));
    var h = (i.x * 0x9E3779B9u) ^ (i.y * 0x85EBCA6Bu);
    h ^= h >> 15u;
    h = h * 0x2545F491u;
    h ^= h >> 13u;
    return f32(h >> 8u) / 16777216.0;
}

fn value_noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let frac = p - cell;
    // Smoothstepped so the lattice doesn't show as a grid.
    let w = frac * frac * (3.0 - 2.0 * frac);
    let bottom = mix(hash(cell), hash(cell + vec2(1.0, 0.0)), w.x);
    let top = mix(hash(cell + vec2(0.0, 1.0)), hash(cell + vec2(1.0, 1.0)), w.x);
    return mix(bottom, top, w.y);
}

// Two octaves of noise, offset far enough apart that the two axes are not the
// same field read twice, which would push every pixel along one diagonal.
fn wander(p: vec2<f32>, seed: vec2<f32>, drift: vec2<f32>) -> f32 {
    let coarse = value_noise(p * WARP_COARSE + seed + drift) - 0.5;
    let fine = value_noise(p * WARP_FINE + seed * 1.7 - drift * 0.6) - 0.5;
    return coarse * WARP_COARSE_SHARE + fine * (1.0 - WARP_COARSE_SHARE);
}

// A plume is a cloud's mound lying in the water rather than over it: the same
// blood spread wider and thinner as it ages, its edge pushed about by coarse
// noise and eaten where it is thin so it billows while its core holds, carried
// off on a slow current. World pixels a root second it spreads by.
const PLUME_SPREAD: f32 = 4.0;
// Seconds before it starts to give out, and gone; `water::PLUME_GONE` drops it.
const PLUME_FADES: f32 = 20.0;
const PLUME_GONE: f32 = 45.0;
// World pixels a second, slowing as the root of its age.
const PLUME_CURRENT: vec2<f32> = vec2<f32>(2.2, 0.9);
const PLUME_WARP_SCALE: f32 = 0.05;
// Pushed about by a share of its own size, so a big one curls as much as a
// small one; and a finer octave on top that draws it out into wisps.
const PLUME_WARP: f32 = 0.45;
const PLUME_WISP_SCALE: f32 = 0.16;
const PLUME_WISP: f32 = 3.5;
const PLUME_ERODE_SCALE: f32 = 0.12;
const PLUME_EROSION: f32 = 0.85;
// How much of what spreading takes away is taken: all of it and a pool is gone
// in seconds, none and a drop clouds the pond.
const PLUME_THINS: f32 = 1.0;
// What spreading thins is measured from at least this across, in world pixels:
// a drop a pixel or two wide would otherwise be gone the moment it landed.
const PLUME_SEED: f32 = 6.0;
// Beer-Lambert: how fast the water goes red with what is in it.
const PLUME_ABSORB: f32 = 1.8;
// Hard steps of it, as the art has, dithered between.
const PLUME_STEPS: f32 = 4.0;
// The blood's own colour lightened in the shallows, where sun comes back off
// the bed through it, and darkened toward the deep.
const PLUME_SHALLOW_LIFT: f32 = 1.45;
const PLUME_DEEP_LIFT: f32 = 0.8;
const PLUME_CLOCK: f32 = 3600.0;
// The most the water gives over to it: past this it is paint on the surface.
const PLUME_MOST: f32 = 0.7;
// Taken out of the water's own colour where it is, as dye takes the light.
const PLUME_MURK: f32 = 0.85;

// How red the water is at `p`, and with what.
fn dye(p: vec2<f32>, time: f32) -> vec4<f32> {
    let count = i32(textureLoad(plumes, vec2<i32>(0, 0), 0).x);
    var density = 0.0;
    var tint = vec3<f32>(0.0);
    for (var nth = 1; nth <= count; nth += 1) {
        let at = textureLoad(plumes, vec2<i32>(nth, 0), 0);
        var age = time - at.z;
        if age < 0.0 {
            age += PLUME_CLOCK;
        }
        if age > PLUME_GONE {
            continue;
        }
        let look = textureLoad(plumes, vec2<i32>(nth, 1), 0);
        let radius = look.w + PLUME_SPREAD * sqrt(age);
        let centre = at.xy + PLUME_CURRENT * sqrt(age) * 3.0;
        var rel = p - centre;
        let warp = radius * PLUME_WARP;
        let reach = radius + warp + PLUME_WISP;
        if dot(rel, rel) > reach * reach {
            continue;
        }
        // Pushed about more as it spreads, so it lands as a splash and
        // unfurls; seeded by when it fell, so two never billow alike.
        let seed = vec2<f32>(at.z * 0.37, at.z * 0.61);
        let swirl = vec2<f32>(
            value_noise(p * PLUME_WARP_SCALE + seed + age * 0.04),
            value_noise(p * PLUME_WARP_SCALE - seed.yx - age * 0.03),
        ) - 0.5;
        let wisp = vec2<f32>(
            value_noise(p * PLUME_WISP_SCALE + seed.yx * 1.9 - age * 0.09),
            value_noise(p * PLUME_WISP_SCALE - seed * 2.3 + age * 0.07),
        ) - 0.5;
        let unfurled = min(age * 0.5, 1.0);
        rel += (swirl * 2.0 * warp + wisp * 2.0 * PLUME_WISP) * unfurled;
        let d = length(rel) / radius;
        var mound = sqrt(max(1.0 - d * d, 0.0));
        let erode = value_noise(p * PLUME_ERODE_SCALE + seed * 2.0 + vec2<f32>(age * 0.1, 0.0));
        mound = max(mound - PLUME_EROSION * (1.0 - mound) * erode, 0.0);
        let start = max(look.w, PLUME_SEED);
        let thinned = mix(1.0, min(start * start / (radius * radius), 1.0), PLUME_THINS);
        let fade = 1.0 - smoothstep(PLUME_FADES, PLUME_GONE, age);
        let here = mound * at.w * thinned * fade;
        density += here;
        tint += look.rgb * here;
    }
    if density <= 0.0 {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(tint / density, 1.0 - exp(-PLUME_ABSORB * density));
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // In the world's own pixels, north up, which everything here is read by.
    @location(0) world_position: vec2<f32>,
};

@vertex
fn vertex(
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
) -> VertexOutput {
    var out: VertexOutput;
    let world = mesh_functions::mesh_position_local_to_world(
        mesh_functions::get_world_from_local(instance_index),
        vec4<f32>(position, 1.0),
    );
    // Tiles, north -z, back to the world's pixels, north +y.
    out.world_position = vec2<f32>(world.x, -world.z) * ISO_TILE;
    out.position = position_world_to_clip(world.xyz);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // Snapped to whole texels, or sub-pixel sampling makes the surface crawl.
    let p = floor(in.world_position.xy);

    // Flipped in y: the mask's rows run top-down and world y runs up.
    let uv = vec2<f32>(
        (p.x - pond.x) * pond.z,
        1.0 - (p.y - pond.y) * pond.z,
    );
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 {
        discard;
    }

    // Signed: positive in the water, negative up the bank, so the shore can be
    // drawn from both sides of its own line.
    // `textureSampleLevel` and not `textureSample`, here and below: every read
    // in this shader happens after a `discard` or inside a branch, and WGSL
    // allows an implicit level of detail only in uniform control flow -- the
    // gradient it picks a mip from is not defined once neighbouring pixels have
    // taken different paths. Dawn enforces it and rejects the whole module, so
    // WebGPU quit on a validation error while WebGL2, whose translation does
    // not enforce it, ran fine. The mask has no mips, so level zero is the
    // level the implicit read was already taking.
    let here = textureSampleLevel(mask, mask_sampler, uv, 0.0);
    let inland = (here.b - 0.5) * 2.0;
    let shade = clouds::shadow(p, 0.0, globals.time);

    // Two fields drifting against each other, so the edge laps in place rather
    // than being towed across the pond.
    let creep = globals.time * LAP_DRIFT;
    let swell = (value_noise(p * LAP_SCALE + vec2<f32>(creep, creep * 0.31)) - 0.5)
        + (value_noise(p * LAP_SCALE * 1.70 - vec2<f32>(creep * 0.57, creep * 0.43)) - 0.5) * 0.55;
    let lap = max(swell, 0.0) * LAP * 2.0;

    // The line is carried off the contour by moving where it falls, not where
    // it is read from: the distance stays the true one for this pixel.
    let sway = globals.time * WARP_DRIFT;
    let off = wander(p, vec2<f32>(0.0, 0.0), vec2<f32>(sway, sway * 0.37))
        * 2.0
        * EDGE_WANDER;

    let sea_tiles = textureSampleLevel(sea, sea_sampler, uv, 0.0).r * SEA_SPAN - SEA_BELOW;
    let ocean = smoothstep(SEA_FROM, SEA_FULL, sea_tiles);

    // Up the screen is away from the camera, and a height lifts a thing that
    // way by as much as it would stand off along the ground.
    let away = normalize(vec2<f32>(-TOWARD.x, TOWARD.z));
    let lifted = sqrt(1.0 - ISO_SQUASH * ISO_SQUASH) / ISO_SQUASH;

    // A port's water lies below the quays and decks the surface is drawn
    // level with, so a pile's foot and a face's are read where they show.
    var wall = WALL_REACH;
    var deck = -DECK_REACH;
    var calm = 1.0;
    var sheltered = 0.0;
    var foot = p;
    if pond.w > 0.5 && ocean > 0.0 {
        foot = p + away * HARBOUR_SUNK * ISO_TILE * lifted;
        let corner = pond.xy - vec2<f32>(HARBOUR_OFFSET * ISO_TILE);
        let span = HARBOUR_TILES * ISO_TILE;
        let h = textureSampleLevel(
            harbour,
            harbour_sampler,
            vec2<f32>((foot.x - corner.x) / span, 1.0 - (foot.y - corner.y) / span),
            0.0,
        );
        wall = (h.r - 0.5) * 2.0 * WALL_REACH;
        deck = (h.g - 0.5) * 2.0 * DECK_REACH;
        sheltered = h.b;
        calm = mix(1.0, HARBOUR_CALM, sheltered);
    }
    let walled = wall > 0.0 && wall < WALL_REACH - 0.05;

    // Tiles out from the drawn waterline: the blue channel near it, the red
    // past its two tiles. The red is measured to the nearest dry tile, short of
    // the line, so it is added on rather than blended: blended, the depth fell
    // back a tile out and drew a second band of shallows.
    let near = max(inland, 0.0) * 2.0
        + max(here.r * 10.0 - 1.5, 0.0) * smoothstep(1.2, 1.9, inland * 2.0);
    // Where the sea's shore is well out past the drawn waterline the water
    // meets a face -- a quay, a pier -- rather than a beach: deep to the edge,
    // and no wash draining off a wall.
    let steep = smoothstep(STEEP_FROM, STEEP_FULL, sea_tiles - near) * ocean;

    // Only where surf can reach: the open sea is most of a screen, and every
    // field read there for nothing is time off the frame.
    var roll = 0.0;
    var wash = 0.0;
    if ocean > 0.0 && near < SURF_GONE {
        let surf_wander = value_noise(
            p * SURF_WANDER_SCALE + vec2<f32>(globals.time * 0.02, -globals.time * 0.015),
        ) * SURF_WANDER;
        roll = near / SURF_SPACING + globals.time * SURF_SPEED + surf_wander;

        // The wash runs up fast as a line comes in and drains back slowly
        // until the next: the same roll as the lines, read at the shore, so
        // the water reaches up the sand as each line arrives.
        let cycle = fract(globals.time * SURF_SPEED + surf_wander);
        let drained = select(
            (cycle - SURF_RUSH) / (1.0 - SURF_RUSH),
            1.0 - cycle / SURF_RUSH,
            cycle < SURF_RUSH,
        );
        wash = SURF_RECEDE * smoothstep(0.0, 1.0, drained) * (1.0 - steep);
    }

    // The high-water line, and the edge as it stands now below it.
    let high = CLEAR + lap * (1.0 - ocean) + off;
    let edge = high + wash * ocean;
    let damp_band = mix(DAMP_BAND, mix(OCEAN_DAMP_BAND, DAMP_BAND * 0.5, steep), ocean);
    if inland < high - damp_band {
        discard;
    }

    if inland < edge {
        if inland >= high {
            return vec4<f32>(WET_SAND, WET_SAND_ALPHA * ocean);
        }
        // Wettest against the water and drying out up the bank.
        let wetness = 1.0 - (high - inland) / damp_band;
        return vec4<f32>(DAMP, mix(DAMP_ALPHA, OCEAN_DAMP_ALPHA, ocean) * wetness * wetness);
    }

    // Nothing below can reach this far in, and the four reads of the field
    // and the noise it takes cost every pixel of open water otherwise.
    if inland < edge + FOAM_BAND * FOAM_MOST_BREATH + FOAM_DITHER {
        // Which way the shore runs here, from the distance field itself.
        let step = pond.z;
        let slope = vec2<f32>(
            textureSampleLevel(mask, mask_sampler, uv + vec2<f32>(step, 0.0), 0.0).b
                - textureSampleLevel(mask, mask_sampler, uv - vec2<f32>(step, 0.0), 0.0).b,
            textureSampleLevel(mask, mask_sampler, uv + vec2<f32>(0.0, step), 0.0).b
                - textureSampleLevel(mask, mask_sampler, uv - vec2<f32>(0.0, step), 0.0).b,
        );
        // Far from any shore the field is flat and has no direction to give; the
        // foam is not drawn out there, so any answer will do.
        let inland_way = select(
            vec2<f32>(1.0, 0.0),
            normalize(slope),
            length(slope) > 0.0001,
        );
        let along = vec2<f32>(-inland_way.y, inland_way.x);
        let arc = dot(p, along) * 6.2831853 / SWELL_WAVELENGTH;

        // The swell rides over the noise rather than replacing it: waves give the
        // line its travel, the noise keeps two stretches of shore from matching.
        let wave = sin(arc - globals.time * SWELL_SPEED)
            + SWELL_LONG_SHARE * sin(arc / SWELL_LONG - globals.time * SWELL_SPEED * 0.63);
        let breath = 1.0
            + wave * 0.5 * SWELL
            + (value_noise(
                p * FOAM_BREATH_SCALE + vec2<f32>(globals.time * FOAM_BREATH_DRIFT, creep * 0.5),
            ) - 0.5) * FOAM_BREATH;

        if inland < edge + FOAM_CREST_BAND * breath {
            return vec4<f32>(FOAM_CREST, 1.0);
        }

        let band = edge + FOAM_BAND * breath;
        if inland < band {
            return vec4<f32>(FOAM, FOAM_ALPHA);
        }

        // A pixel of chequer where the foam gives out, so the two meet on the grid
        // the art is drawn on rather than on a contour that happens to land there.
        if inland < band + FOAM_DITHER && fract((p.x + p.y) * 0.5) < 0.25 {
            return vec4<f32>(FOAM, FOAM_ALPHA);
        }
    }

    let from_land = here.r + (hash(p) - 0.5) * DITHER;
    var colour = mix(SHALLOW, MID, smoothstep(0.0, MID_AT, from_land));
    colour = mix(colour, DEEP, smoothstep(MID_AT, DEEP_AT, from_land));
    var alpha = mix(SHALLOW_ALPHA, 1.0, smoothstep(0.0, OPAQUE_AT, from_land));

    // A river runs: its light and its streaks are carried down it, and it is
    // shallow and clear, its bed in sight from bank to bank.
    let dims = vec2<i32>(textureDimensions(mask));
    let texel = clamp(vec2<i32>(uv * vec2<f32>(dims)), vec2<i32>(0), dims - 1);
    let flow_code = textureLoad(mask, texel, 0).g * 255.0;
    var carried = p;
    if flow_code > 0.5 {
        let turn = (flow_code - 1.0) / 254.0 * 6.2831853;
        let way = vec2<f32>(cos(turn), sin(turn));
        carried = p - way * globals.time * RIVER_SPEED;
        colour = mix(RIVER_SHALLOW, RIVER_DEEP, smoothstep(0.0, RIVER_DEEP_AT, from_land));
        let side = vec2<i32>(textureDimensions(bed));
        let fine = vec2<i32>(floor(in.world_position.xy * 2.0));
        let baked = textureLoad(bed, ((fine % side) + side) % side, 0);
        let kind = round(baked.r * 255.0 / 80.0);
        let tone = round(baked.g * 255.0 / 50.0) / 4.0;
        var ground = mix(SILT_DARK, SILT_LIGHT, tone);
        if kind > 2.5 {
            ground = STONE_LINE;
        } else if kind > 1.5 {
            ground = mix(STONE_DARK, STONE_LIGHT, tone);
        }
        let seen = mix(BED_SEEN_SHALLOW, BED_SEEN_DEEP, smoothstep(0.0, RIVER_DEEP_AT, from_land));
        colour = mix(colour, ground * colour * 2.4, seen);
        alpha = mix(SHALLOW_ALPHA, RIVER_ALPHA, smoothstep(0.0, OPAQUE_AT, from_land));
        let down = vec2<f32>(dot(p, way), dot(p, vec2<f32>(-way.y, way.x)));
        let streak = value_noise(vec2<f32>(
            (down.x - globals.time * RIVER_SPEED * RIVER_STREAK_RUSH) * RIVER_STREAK_LONG,
            down.y * RIVER_STREAK_ACROSS,
        ));
        if streak > 1.0 - RIVER_STREAK_SHARE && from_land > RIVER_STREAK_FROM {
            colour = mix(colour, FOAM_CREST, RIVER_STREAK);
        }
    }

    // The sea, and what breaks on it, which is drawn over everything the
    // surface shows below.
    var froth = vec4<f32>(0.0);
    var shadowed = false;
    if ocean > 0.0 {
        let by_deck = 1.0 - clamp(-deck / DECK_REACH, 0.0, 1.0);
        let bend = (value_noise(p * OCEAN_BEND_SCALE + vec2<f32>(globals.time * 0.01, 0.0)) - 0.5)
            * OCEAN_BEND + by_deck * PIER_LAG;
        let wave_a = dot(p, OCEAN_SWELL_A_WAY) / OCEAN_SWELL_A + bend
            - globals.time * OCEAN_SWELL_A_SPEED;
        let wave_b = dot(p, OCEAN_SWELL_B_WAY) / OCEAN_SWELL_B + bend * 0.7
            - globals.time * OCEAN_SWELL_B_SPEED;
        let heave = sin(wave_a * 6.2831853) * 0.6 + sin(wave_b * 6.2831853) * 0.4;

        // Past the red channel's ten tiles the sea's own shore says how deep.
        var depth = near + max(sea_tiles - 10.0, 0.0) * smoothstep(0.8, 1.0, here.r);
        depth = mix(depth, max(depth, OCEAN_DEEP_AT + 2.0), steep);
        let dither = bayer(p);
        var sea_colour = ocean_band(depth + heave * OCEAN_HEAVE_SHIFT * depth * 0.25, dither);
        let tone = clamp(floor(heave * 1.4 * calm + 0.5 + (dither - 0.5) * 0.35), -1.0, 1.0);
        sea_colour *= 1.0 + tone * OCEAN_HEAVE_TONE;

        let broken = value_noise(
            p * OCEAN_CREST_BREAK_SCALE + vec2<f32>(-globals.time * 0.05, globals.time * 0.03),
        );
        let crest_a = fract(wave_a) < OCEAN_CREST_PX / OCEAN_SWELL_A;
        let crest_b = fract(wave_b) < OCEAN_CREST_PX / OCEAN_SWELL_B;
        let offshore = smoothstep(1.5, 4.0, depth) * calm;
        if crest_a && broken > OCEAN_CREST_BREAK {
            sea_colour = mix(sea_colour, OCEAN_CREST, OCEAN_CREST_STRENGTH * offshore);
        } else if crest_b && broken < 1.0 - OCEAN_CREST_BREAK {
            sea_colour = mix(sea_colour, OCEAN_CREST, OCEAN_CREST_STRENGTH * 0.6 * offshore);
        }

        // Lines rolling in: thicker as they near the shore, foam once they
        // break, a highlight before, gone well out.
        let ahead = fract(roll);
        let width = mix(0.20, 0.07, smoothstep(0.5, 4.0, near)) / SURF_SPACING;
        if walled {
            // Lines on the wall's own distance instead, so they arrive at the
            // face the art shows; a line striking it throws spray, swells the
            // foam against it, and comes back off it.
            let wander = value_noise(
                foot * SURF_WANDER_SCALE + vec2<f32>(globals.time * 0.02, -globals.time * 0.015),
            ) * SURF_WANDER;
            let struck = fract(globals.time * SURF_SPEED + wander);
            let fading = 1.0 - smoothstep(WALL_REACH * 0.6, WALL_REACH, wall);
            let w_width = mix(0.16, 0.07, smoothstep(0.3, 2.0, wall)) / SURF_SPACING;
            if fract(wall / SURF_SPACING + struck) < w_width && broken > 0.25 {
                sea_colour = mix(sea_colour, OCEAN_CREST, 0.5 * calm * fading);
            }

            let pixel = 1.0 / ISO_TILE;
            let first = struck * WALL_BACKWASH_SPEED;
            let second = first - WALL_BACKWASH_GAP;
            let back = abs(wall - first) < pixel || (second > 0.0 && abs(wall - second) < pixel);
            if struck < WALL_BACKWASH_LIFE && back && broken > 0.3 {
                let gone = 1.0 - struck / WALL_BACKWASH_LIFE;
                sea_colour = mix(sea_colour, OCEAN_CREST, WALL_BACKWASH * gone * calm * fading);
            }

            if struck < WALL_SPLASH_LIFE {
                let life = struck / WALL_SPLASH_LIFE;
                let thrown = WALL_SPLASH_REACH * sin(life * 3.1415927) * calm;
                let drop = floor(p * 0.5) + floor(globals.time * WALL_SPRAY_RATE) * vec2<f32>(13.0, 7.0);
                if wall < thrown && hash(drop) < (1.0 - wall / thrown) * (1.0 - life * 0.5) * WALL_SPRAY {
                    froth = vec4<f32>(OCEAN_CAP, 0.95);
                }
            }

            let pulse = (1.0 - smoothstep(0.0, WALL_PULSE_LIFE, struck)) * calm;
            let band = WALL_BAND * (1.0 + WALL_PULSE * pulse)
                * (1.0 + (value_noise(foot * FOAM_BREATH_SCALE + globals.time * FOAM_BREATH_DRIFT) - 0.5) * FOAM_BREATH);
            if wall < band * 0.5 {
                froth = vec4<f32>(OCEAN_CAP, 1.0);
            } else if wall < band || (wall < band + pixel && fract((p.x + p.y) * 0.5) < 0.25) {
                froth = vec4<f32>(SURF_FOAM, 0.92);
            }
        } else if ahead < width {
            if near < SURF_BREAK && steep < 0.5 {
                froth = vec4<f32>(SURF_FOAM, 0.92);
            } else if broken > 0.3 {
                sea_colour = mix(sea_colour, OCEAN_CREST, 0.45 * (1.0 - smoothstep(4.0, SURF_GONE, near)));
            }
        } else if near < SURF_BREAK && steep < 0.5 && ahead < width + SURF_TRAIL
            && hash(p) > mix(0.35, 0.95, (ahead - width) / SURF_TRAIL) {
            // The foam a broken line leaves, eaten from behind as it goes.
            froth = vec4<f32>(SURF_FOAM, 0.7);
        }

        let cap_cell = floor(p / OCEAN_CAP_CELL);
        let cap_life = sin(globals.time * 0.6 + hash(cap_cell + vec2<f32>(7.0, 3.0)) * 6.2831853);
        if crest_a && depth > OCEAN_CAP_FROM && broken > 0.55 && !walled
            && hash(cap_cell) < OCEAN_CAP_SHARE * (1.0 - sheltered)
            && cap_life > 1.0 - OCEAN_CAP_LIFE {
            froth = vec4<f32>(OCEAN_CAP, 0.95);
        }

        if deck > -DECK_REACH {
            if deck > (dither - 0.5) * 0.12 {
                shadowed = true;
                froth = vec4<f32>(0.0);
            } else {
                // Swell meeting the deck breaks against it: a lip at the top
                // of each heave, and a crest whitening where it touches.
                let lip = -deck < PIER_LIP * (0.5 + 0.5 * heave * calm) && broken > 0.25;
                let touching = by_deck > 0.65
                    && (fract(wave_a) < 3.0 / OCEAN_SWELL_A || fract(wave_b) < 2.0 / OCEAN_SWELL_B);
                if lip || touching {
                    froth = vec4<f32>(SURF_FOAM, select(0.75, 0.92, lip));
                }
            }

            let corner = round((foot - pond.xy) / ISO_TILE + HARBOUR_OFFSET);
            let side = vec2<i32>(textureDimensions(harbour));
            let texel = clamp(
                vec2<i32>(i32(corner.x), side.y - 1 - i32(corner.y)),
                vec2<i32>(0),
                side - 1,
            );
            if textureLoad(harbour, texel, 0).a > 0.5 {
                let d = length(foot + 0.5 - (pond.xy + (corner - HARBOUR_OFFSET) * ISO_TILE));
                let ring = PILE_RING + PILE_RING_HEAVE * heave * calm;
                let eddy = fract(globals.time * PILE_EDDY_RATE + hash(corner));
                if abs(d - ring) < 0.9 {
                    froth = vec4<f32>(SURF_FOAM, 0.95);
                } else if d < ring {
                    froth = vec4<f32>(FOAM, 0.9);
                } else if abs(d - ring - eddy * PILE_EDDY) < 0.7 && hash(floor(p)) > eddy {
                    froth = vec4<f32>(SURF_FOAM, 0.6);
                }
            }
        }

        let sea_alpha = mix(
            mix(OCEAN_SHALLOW_ALPHA, 1.0, smoothstep(0.0, OCEAN_OPAQUE_AT, near)),
            1.0,
            steep,
        );
        colour = mix(colour, sea_colour, ocean);
        alpha = mix(alpha, sea_alpha, ocean);
    }

    // Sunlight on the bed, so a cloud puts it out. The sea's shallows are
    // read by their surf; a lake's lacework on them was the pond in the sea.
    let reach = (1.0 - smoothstep(0.15, CAUSTIC_GONE, from_land)) * (1.0 - shade)
        * (1.0 - ocean * mix(0.8, 1.0, steep));
    if reach > 0.0 {
        // Two octaves at different rates so no wavelength is obvious.
        let drift = globals.time * CAUSTIC_DRIFT;
        let a = value_noise(carried * CAUSTIC_SCALE + vec2<f32>(drift, drift * 0.37));
        let b = value_noise(carried * CAUSTIC_SCALE * 2.1 - vec2<f32>(drift * 0.52, drift * 0.71));
        let height = a * 0.62 + b * 0.38;
        let slice = fract(height * CAUSTIC_BANDS - globals.time * CAUSTIC_CRAWL);
        if slice > 1.0 - CAUSTIC_SLICE {
            colour = mix(colour, CAUSTIC, CAUSTIC_STRENGTH * reach);
        }
    }

    // In the water, under what the surface gives back of the sky.
    let blood = dye(p, globals.time);
    if blood.a > 0.0 {
        let stepped = floor(blood.a * PLUME_STEPS + hash(p) * 0.999) / PLUME_STEPS;
        let deep = smoothstep(0.0, DEEP_AT, from_land);
        let seen = blood.rgb * mix(PLUME_SHALLOW_LIFT, PLUME_DEEP_LIFT, deep)
            + colour * (1.0 - PLUME_MURK);
        colour = mix(colour, seen, stepped * PLUME_MOST);
        alpha = max(alpha, stepped * PLUME_MOST);
    }

    // Stable in world space: a speck belongs to a stretch of water rather than
    // to the screen, so it does not swim when the camera moves.
    let cell = floor(p / GLINT_CELL);
    let spot = floor(
        vec2<f32>(hash(cell), hash(cell + vec2<f32>(3.7, 11.3))) * (GLINT_CELL - 2.0),
    ) + 0.5;
    let within = p - cell * GLINT_CELL;
    let on_spot = abs(within.x - spot.x) < 1.0 && abs(within.y - spot.y) < 0.5;
    let blink = sin(globals.time * GLINT_SPEED + hash(cell + vec2<f32>(19.0, 7.0)) * 6.2831853);
    let sparse = hash(cell + vec2<f32>(31.0, 5.0)) > 1.0 - GLINT_SHARE;
    // A cloud is mirrored toward the camera by as much as its height lifts it
    // away, so the one showing here hangs that far up the screen.
    let lift = clouds::HEIGHT * lifted;
    let seen = p + away * lift + vec2<f32>(sin(p.y * 0.35 + globals.time * 0.9) * 2.0, 0.0);
    let sky = clouds::reflected(seen, globals.time);
    // `iso::shown` lays the cloud shadow over the whole canvas, and what the
    // surface gives back is not lit by the sun that is shaded off it: put back
    // ahead of time what that pass will take, so only the water itself darkens.
    let unshaded = sky.rgb / clouds::shaded(vec3<f32>(1.0), shade);
    colour = mix(colour, unshaded, sky.a * SKY_STRENGTH * mix(0.2, 0.85, smoothstep(0.05, 0.5, from_land)));

    let lit = from_land > GLINT_FROM && (from_land < GLINT_GONE || ocean > 0.5) && shade < 0.25
        && sky.a == 0.0 && !shadowed;
    if shadowed {
        colour *= PIER_SHADE;
    }

    if froth.a > 0.0 {
        return vec4<f32>(mix(colour, froth.rgb, ocean), max(alpha, froth.a * ocean));
    }

    if lit && sparse && on_spot && blink > GLINT_EDGE {
        return vec4<f32>(GLINT, 1.0);
    }

    return vec4<f32>(colour, alpha);
}
