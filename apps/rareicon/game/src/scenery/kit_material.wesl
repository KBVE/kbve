// The kit, drawn: every piece of a chunk's buildings in one mesh off one atlas,
// each vertex carrying which building, storey and part its piece is, and the
// cutaway decided here from one uniform rather than by a mesh a storey toggled
// on and off. The packing's and the view's constants are put in front of this
// from Rust; see `kit_material::shader_constants`. `kit_cutaway` and
// `kit_drawn` are the copy `kit_material`'s tests hold to the cutaway's table:
// keep the two in step.

import bevy_pbr::render::{
    mesh_functions,
    mesh_view_bindings::{globals, view},
    view_transformations::position_world_to_clip,
};
import rareicon::{blood, built_shade, clouds, ground_shade};
@if(KIT_CLOTH) import rareicon::scenery::{cloth, weather};

struct KitCut {
    // The building cut, as packed: its id plus one.
    building: u32,
    storey: u32,
    enabled: u32,
    // What everything but the cut storey is multiplied by: one is no dimming.
    dim: f32,
    // How far the city's ring is cut to its stubs: nought whole, one cut.
    ring: f32,
};

struct KitFade {
    building: u32,
    storey: u32,
    fade: f32,
    // Nought for the whole building; below nought for all of it seen
    // through; else how far round a body it goes.
    radius: f32,
};

struct KitSee {
    eyes: array<vec4<f32>, KIT_SEEN>,
    // How far roofs round a hidden body are thinned; the stubbed round's
    // centre's height over the feet, in scene units; the dithered fraction of
    // its edge; canvas texels to an art pixel.
    reach: vec4<f32>,
};

struct KitShow {
    faded: array<KitFade, KIT_FADED>,
    cut: KitCut,
    see: KitSee,
    // What flies over, as the shown pass's `craft`.
    craft: vec4<f32>,
    // The rooms whose inner walls on the camera's side are seen through:
    // south-west and past north-east, in world tiles; and how far each is.
    rooms: array<vec4<f32>, 2>,
    room: vec4<f32>,
    // Sealed buildings near the bodies, as packed: never opened from outside.
    sealed: vec4<u32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var atlas: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var atlas_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> show: KitShow;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(8) kit: u32,
    @location(9) vine: vec3<f32>,
    // The arch a portcullis's grille is cut to: `kit_material::ATTRIBUTE_CLIP`.
    @if(KIT_CLIP) @location(10) clip: vec4<f32>,
    // `kit_material::ATTRIBUTE_CLOTH` and `ATTRIBUTE_CLOTH_BEAT`. Not named
    // `cloth`: that is the import.
    @if(KIT_CLOTH) @location(11) hung: vec4<f32>,
    @if(KIT_CLOTH) @location(12) beat: vec4<f32>,
};

// What becomes of a piece's every pixel: drawn, or dithered out or in by
// `amount`, everywhere or within `radius` of a body.
const DRAWN: f32 = 0.0;
const FADES_OUT: f32 = 1.0;
const FADES_IN: f32 = 2.0;
const ROUND_OUT: f32 = 3.0;
const ROUND_IN: f32 = 4.0;

struct Drawn {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) shade: f32,
    // One of the above, and its amount and radius: the same at every corner,
    // so floats carry them and WebGL2 needs no flat integer varying.
    @location(2) way: f32,
    // How near the camera, as the depth test weighs it.
    @location(3) near: f32,
    // Where on the ground, in tiles, for water's movement; and one for water,
    // or below nought one past a floor's storey, for what was spilled on it.
    @location(4) ground: vec2<f32>,
    @location(5) water: f32,
    // One for the inside of a building cut open, which no cloud shades.
    @location(6) sheltered: f32,
    @location(7) amount: f32,
    @location(8) radius: f32,
    // One for what faces up, and so takes the craft's shadow; never a wall.
    // Two for the ground between buildings, which takes a building's as well.
    @location(9) open: f32,
    // One for an inner wall of the house the player is in, on their storey.
    @location(10) inner: f32,
    // The face's height, its eaves and its seed: `kit_material::ATTRIBUTE_VINE`.
    @location(11) vine: vec3<f32>,
    // Across and up the screen, in art pixels, fixed to the world: the slide
    // along the view a card is sorted by moves neither.
    @location(12) drawn: vec2<f32>,
    @if(KIT_CLIP) @location(13) clip: vec4<f32>,
    @if(KIT_CLOTH) @location(13) hung: vec4<f32>,
    @if(KIT_CLOTH) @location(14) beat: vec4<f32>,
};

fn kit_building(kit: u32) -> u32 {
    return (kit >> KIT_BUILDING_SHIFT) & KIT_BUILDING_MASK;
}

// A building the camera may not open for anyone outside it.
fn kit_sealed(kit: u32) -> bool {
    let building = kit_building(kit);
    return building != 0u && any(show.sealed == vec4<u32>(building));
}

fn kit_is_cut(kit: u32) -> bool {
    let building = kit_building(kit);
    return show.cut.enabled != 0u && building != 0u && building == show.cut.building;
}

// The cutaway a piece is under: the storey cut at, or below nought for none;
// how far it has faded, one whole; its radius, nought for the building; and
// one where it is cut for a body behind it, two for the body in it, nought for
// the ring. The player's own building is cut
// at once, as walking in is; the ones between the camera and a body, and the
// ring, fade.
fn kit_cutaway(kit: u32) -> vec4<f32> {
    if kit_is_cut(kit) {
        return vec4<f32>(f32(show.cut.storey), 1.0, 0.0, 2.0);
    }
    let building = kit_building(kit);
    if kit_sealed(kit) {
        return vec4<f32>(-2.0, 0.0, 0.0, 0.0);
    }
    if building != 0u {
        for (var i = 0u; i < KIT_FADED; i = i + 1u) {
            let faded = show.faded[i];
            if faded.building == building && faded.fade > 0.0 {
                return vec4<f32>(f32(faded.storey), faded.fade, faded.radius, 1.0);
            }
        }
    }
    if (kit & KIT_RING) != 0u && show.cut.ring > 0.0 {
        return vec4<f32>(0.0, show.cut.ring, 0.0, 0.0);
    }
    return vec4<f32>(-1.0, 0.0, 0.0, 0.0);
}

// What the cutaway `at` does with a piece: one of the ways above, or below
// nought for not there at all.
fn kit_drawn(kit: u32, at: vec4<f32>) -> f32 {
    let storey = f32((kit >> KIT_STOREY_SHIFT) & KIT_STOREY_MASK);
    let part = kit & KIT_PART_MASK;
    if at.x < 0.0 {
        // Below -1.5 is sealed: drawn whole, its roof and all.
        if part == KIT_ROOF && show.see.reach.x > 0.0 && at.x > -1.5 {
            return ROUND_OUT;
        }
        return select(DRAWN, -1.0, part == KIT_STUB);
    }
    let gone = part == KIT_ROOF || storey > at.x || (part == KIT_FRONT && storey == at.x);
    let stub = part == KIT_STUB && storey == at.x;
    if part == KIT_STUB && !stub {
        return -1.0;
    }
    if at.z < 0.0 {
        return select(FADES_OUT, -1.0, part == KIT_STUB);
    }
    let round = at.z > 0.0;
    if kit_back(kit, at) {
        return ROUND_OUT;
    }
    if at.y >= 1.0 && !round {
        return select(select(DRAWN, -1.0, gone), DRAWN, stub);
    }
    if gone {
        return select(FADES_OUT, ROUND_OUT, round);
    }
    if stub {
        return select(FADES_IN, ROUND_IN, round);
    }
    return DRAWN;
}

// A wall of a building cut for a body, on the body's storey: a back wall of
// one it stands behind, or an inner wall of the one it stands in -- never its
// shell -- between the camera and the body still, and holed round it.
fn kit_back(kit: u32, at: vec4<f32>) -> bool {
    let storey = f32((kit >> KIT_STOREY_SHIFT) & KIT_STOREY_MASK);
    let shell = (kit & KIT_INNER) == 0u;
    return at.w > 0.5 && !(at.w > 1.5 && shell) && at.z == 0.0 && (kit & KIT_WALL) != 0u
        && (kit & KIT_PART_MASK) == KIT_BODY && storey == at.x;
}

// The inside of a building cut open: what stands on its floors and its
// walls' inner faces, not the walls the camera sees from outside.
fn kit_sheltered(kit: u32, at: vec4<f32>) -> bool {
    let part = kit & KIT_PART_MASK;
    return at.x >= 0.0 && at.y > 0.5 && at.z == 0.0
        && (kit & KIT_RING) == 0u
        && (part == KIT_BODY || part == KIT_FLOOR || part == KIT_STUB);
}

fn kit_shade(kit: u32) -> f32 {
    let storey = (kit >> KIT_STOREY_SHIFT) & KIT_STOREY_MASK;
    if show.cut.enabled == 0u || (kit_is_cut(kit) && storey == show.cut.storey) {
        return 1.0;
    }
    return show.cut.dim;
}

// How far an inner wall's texel at `ground`, in world tiles, is seen through
// for standing on the camera's side of a room the player is in or has left:
// its south edge or its east one, the two the camera looks across.
fn kit_room_front(ground: vec2<f32>) -> f32 {
    var most = 0.0;
    for (var i = 0u; i < 2u; i = i + 1u) {
        let room = show.rooms[i];
        let amount = select(show.room.y, show.room.x, i == 0u);
        let along_x = ground.x > room.x - KIT_ROOM_EDGE && ground.x < room.z + KIT_ROOM_EDGE;
        let along_y = ground.y > room.y - KIT_ROOM_EDGE && ground.y < room.w + KIT_ROOM_EDGE;
        let south = abs(ground.y - room.y) < KIT_ROOM_EDGE && along_x;
        let east = abs(ground.x - room.z) < KIT_ROOM_EDGE && along_y;
        if south || east {
            most = max(most, amount);
        }
    }
    return most;
}

// A scene point on the canvas, in the texels `@builtin(position)` counts.
fn on_canvas(at: vec3<f32>) -> vec2<f32> {
    let clip = position_world_to_clip(at);
    let ndc = clip.xy / clip.w;
    return view.viewport.xy + (ndc * vec2<f32>(0.5, -0.5) + 0.5) * view.viewport.zw;
}

// How far into the round of `radius` about a body the texel at `p`, `near`
// toward the camera, is: one inside, falling to nought across its rim, and
// nought for anything not nearer the camera than the body's feet, so what
// stands behind a body is never taken.
fn kit_round(p: vec2<f32>, near: f32, radius: f32) -> f32 {
    let reach = show.see.reach;
    var most = 0.0;
    for (var i = 0u; i < KIT_SEEN; i = i + 1u) {
        let eye = show.see.eyes[i];
        if eye.w == 0.0 || near <= dot(eye.xyz, BACK) {
            continue;
        }
        let middle = eye.xyz + UPWARD * reach.y;
        let centre = on_canvas(middle);
        let across = distance(on_canvas(middle + ACROSS * radius), centre);
        let off = distance(p, centre) / across;
        most = max(most, clamp((1.0 - off) / reach.z, 0.0, 1.0));
    }
    return most;
}

@vertex
fn vertex(vertex: Vertex) -> Drawn {
    var out: Drawn;
    out.uv = vertex.uv;
    out.shade = kit_shade(vertex.kit);
    let at = kit_cutaway(vertex.kit);
    let way = kit_drawn(vertex.kit, at);
    out.way = max(way, DRAWN);
    // A roof no cut has taken, thinned round a hidden body.
    let roofed = at.x < 0.0 && way == ROUND_OUT;
    out.amount = select(select(at.y, at.y * KIT_THROUGH, at.z < 0.0), show.see.reach.x, roofed);
    out.radius = select(
        select(at.z, KIT_BACK_ROUND, kit_back(vertex.kit, at)),
        KIT_ROOF_ROUND,
        roofed,
    );
    let world = mesh_functions::mesh_position_local_to_world(
        mesh_functions::get_world_from_local(vertex.instance_index),
        vec4<f32>(vertex.position, 1.0),
    );
    out.near = dot(world.xyz, BACK);
    out.vine = vertex.vine;
    out.drawn = vec2<f32>(dot(world.xyz, ACROSS), dot(world.xyz, UPWARD)) * ISO_K;
    @if(KIT_CLIP) out.clip = vertex.clip;
    @if(KIT_CLOTH) {
        out.hung = vertex.hung;
        out.beat = vertex.beat;
    }
    out.ground = vec2<f32>(world.x, -world.z);
    out.sheltered = select(0.0, 1.0, kit_sheltered(vertex.kit, at));
    let part = vertex.kit & KIT_PART_MASK;
    // A building's own floors are under it, and their edges past its walls
    // took the shade at its foot.
    let laid = kit_building(vertex.kit) == 0u && (part == KIT_FLOOR || part == KIT_WATER);
    out.open = select(select(0.0, 1.0, part == KIT_ROOF || part == KIT_FLOOR || part == KIT_WATER), 2.0, laid);
    let storey = (vertex.kit >> KIT_STOREY_SHIFT) & KIT_STOREY_MASK;
    out.water = select(select(0.0, -1.0 - f32(storey), part == KIT_FLOOR), 1.0, part == KIT_WATER);
    out.inner = select(
        0.0,
        1.0,
        kit_is_cut(vertex.kit) && (vertex.kit & KIT_INNER) != 0u && part == KIT_BODY
            && storey == show.cut.storey,
    );
    // A hidden piece's four corners all land on one point outside the view,
    // so its triangles have no area and nothing of it reaches the fragment
    // stage: cheaper than a discard, and no flat varying for WebGL2 to carry.
    out.position = select(
        vec4<f32>(2.0, 2.0, 2.0, 1.0),
        position_world_to_clip(world.xyz),
        way >= 0.0,
    );
    return out;
}

// Of an atlas texel, how far past its edge a sample is taken. The atlas is
// twice the art's pixels, so zoomed out a canvas pixel's middle fell exactly
// on a texel's edge, and which side it took flickered as the camera moved:
// a window's mullions swam. No zoom's grid divides this.
const KIT_OFF_THE_EDGE: f32 = 0.1234;

@fragment
fn fragment(in: Drawn) -> @location(0) vec4<f32> {
    // An explicit level: the atlas has only the one, and a sample with
    // implicit derivatives moved under a branch later is one WebGPU refuses.
    let size = vec2<f32>(textureDimensions(atlas, 0));
    var at = floor(in.uv * size + KIT_OFF_THE_EDGE);
    var fold = 1.0;
    @if(KIT_CLOTH) if in.beat.x != 0.0 {
        let blown = kit_blown(at, in.hung, in.beat);
        at = blown.xy;
        fold = blown.z;
    }
    let picked = (at + 0.5) / size;
    let texel = textureSampleLevel(atlas, atlas_sampler, picked, 0.0);
    if texel.a < KIT_MASK {
        discard;
    }
    @if(KIT_CLIP) if kit_above_the_arch(in.drawn / ISO_K - in.clip.xy, in.clip.z, in.clip.w) {
        discard;
    }
    // Ordered, on the art's pixels as the clouds' edges are: a building
    // going is solid, then half, then gone, never blended.
    let threshold = clouds::bayer(floor(in.position.xy / show.see.reach.w));
    let room = select(0.0, kit_room_front(in.ground) * KIT_ROOM_THROUGH, in.inner > 0.5);
    if in.way > 0.5 {
        var amount = in.amount;
        if in.way > 2.5 {
            amount = amount * kit_round(in.position.xy, in.near, in.radius);
        }
        let going = in.way < 1.5 || (in.way > 2.5 && in.way < 3.5);
        if going {
            amount = max(amount, room);
        }
        if going == (threshold < amount) {
            discard;
        }
    } else if threshold < room {
        discard;
    }
    let crafted = select(0.0, clouds::crafted(in.ground * ISO_TILE, show.craft), in.open > 0.5);
    var built = 0.0;
    if in.open > 1.5 {
        built = ground_shade::dithered(built_shade::at(in.ground), in.ground, 2.0);
    }
    let standing = ISO_STANDING - ISO_STANDING_SHADE * max(crafted, built);
    if in.water > 0.5 {
        // A river's water given way to the sea's drawn under it, pixel by
        // pixel as a building goes, over its mouth: `built::seaward`.
        if threshold < in.vine.x {
            discard;
        }
        return vec4<f32>(kit_water(in.ground) * in.shade, standing);
    }
    var rgb = kit_overgrown(texel.rgb, in.drawn, in.vine);
    if in.water < -0.5 {
        rgb = blood::over(rgb, in.ground, i32(round(-in.water - 1.0)));
    }
    return vec4<f32>(rgb * in.shade * fold, select(standing, ISO_SHELTERED, in.sheltered > 0.5));
}

// A quicker ripple riding the main wave, as a share of it: one wave alone
// reads as the cloth drifting, not flapping.
@if(KIT_CLOTH) const CLOTH_FLUTTER: f32 = 0.45;
// How much shorter the wave is at the free end than where it is held, so the
// tail whips and the hoist only sways.
@if(KIT_CLOTH) const CLOTH_WHIP: f32 = 0.6;
@if(KIT_CLOTH) const CLOTH_SPEED: f32 = 4.2;
@if(KIT_CLOTH) const CLOTH_PIXELS_A_RADIAN: f32 = 5.0;
// How far the cloth leans with the wind across it, as a share of its swing.
@if(KIT_CLOTH) const CLOTH_LEAN: f32 = 0.4;
// Pixels a flag's tail droops in a lull: a flag held level in still air reads
// as painted on the sky.
@if(KIT_CLOTH) const CLOTH_SAG: f32 = 2.0;
// What a fold turned from the light on the upper left keeps of its colour;
// one turned to it gains a little less than that loses.
@if(KIT_CLOTH) const CLOTH_SHADED: f32 = 0.8;
@if(KIT_CLOTH) const CLOTH_CAUGHT: f32 = 1.08;

// Whole pixels `along` from where the cloth is held, `long` to its free end,
// it is moved aside: down the screen for a flag, across it for a banner.
@if(KIT_CLOTH) fn kit_aside(along: f32, long: f32, phase: f32, swing: f32, lean: f32, sag: f32) -> f32 {
    let out = clamp(along / long, 0.0, 1.0);
    let hang = out * sqrt(out);
    let wave_at = phase - along * (1.0 + CLOTH_WHIP * out) / CLOTH_PIXELS_A_RADIAN;
    let wave = sin(wave_at) + CLOTH_FLUTTER * sin(wave_at * 2.3 + 1.7);
    return round((wave + lean) * swing * hang + sag * out * out);
}

// The atlas texel a cloth's pixel at `at` is read from once blown, and the
// light its fold takes: whole art pixels aside, never a texel resampled. A
// texel read from past its piece's rectangle is none of it.
@if(KIT_CLOTH) fn kit_blown(at: vec2<f32>, rect: vec4<f32>, beat: vec4<f32>) -> vec3<f32> {
    let flies = beat.x < 0.0;
    let density = abs(beat.x);
    let clock = cloth::held(globals.time, KIT_CLOTH_RATE, beat.y);
    let strength = weather::strength(clock);
    let heading = weather::heading(clock);
    let phase = clock * CLOTH_SPEED + beat.y * 6.2831855;
    let swing = abs(beat.z) * strength;
    let across = select(heading.x, heading.y, beat.z < 0.0);
    // Blown east a flag streams out; blown back over its pole it droops.
    let lean = select(CLOTH_LEAN * across, 0.0, flies);
    let sag = select(0.0, CLOTH_SAG * (1.0 - strength * (0.5 + 0.5 * heading.x)), flies);
    let end = select(rect.w, rect.z, flies);
    let long = (end - beat.w) / density;
    let along = floor((select(at.y, at.x, flies) - beat.w) / density);
    let aside = kit_aside(along, long, phase, swing, lean, sag);
    let turn = aside - kit_aside(along - 1.0, long, phase, swing, lean, sag);
    var read = at;
    if flies {
        read.y = at.y - aside * density;
    } else {
        read.x = at.x - aside * density;
    }
    if any(read < rect.xy) || any(read >= rect.zw) {
        discard;
    }
    let fold = select(select(1.0, CLOTH_CAUGHT, turn < 0.0), CLOTH_SHADED, turn > 0.0);
    return vec3<f32>(read, fold);
}

// Whether a pixel of a portcullis's grille `off` its arch's middle at the
// sill on the screen, in the view's units, stands above its arch, or past
// its span: the grille is drawn in the arch's plane, so where on that plane
// it is follows from where on the screen. `span` below nought is an arch in
// a wall along y.
fn kit_above_the_arch(off: vec2<f32>, span: f32, crown: f32) -> bool {
    let along = select(vec3<f32>(0.0, 0.0, -1.0), vec3<f32>(1.0, 0.0, 0.0), span > 0.0);
    let a = vec2<f32>(dot(along, ACROSS), dot(along, UPWARD));
    let z = vec2<f32>(ACROSS.y, UPWARD.y);
    let det = a.x * z.y - a.y * z.x;
    let run = (off.x * z.y - off.y * z.x) / det;
    let up = (a.x * off.y - a.y * off.x) / det;
    let half = abs(span);
    let spring = max(KIT_GREAT_SPRING, crown - half);
    let u = min(abs(run) / half, 1.0);
    let soffit = spring + (crown - spring) * sqrt(max(0.0, 1.0 - u * u));
    return abs(run) >= half || up > soffit;
}

// Vines on a few walls, rooted at the foot or hung from the eaves, drawn
// over the wall's own pixels and never past its edge, so a wall cut away
// takes its vines with it.
const VINE_SPAN: f32 = 14.0;
const VINE_SHARE: f32 = 0.18;
const VINE_HUNG: f32 = 0.3;
// How far a hung vine's head reaches below the eave's lip and up its slope,
// in art pixels.
const VINE_LIP: f32 = 4.0;
const VINE_CREEP: f32 = 7.0;
const VINE_STEM: vec3<f32> = vec3<f32>(0.239, 0.255, 0.141);
const VINE_DARK: vec3<f32> = vec3<f32>(0.153, 0.247, 0.125);
const VINE_MID: vec3<f32> = vec3<f32>(0.255, 0.384, 0.169);
const VINE_LIGHT: vec3<f32> = vec3<f32>(0.392, 0.522, 0.212);

fn kit_overgrown(rgb: vec3<f32>, drawn: vec2<f32>, vine: vec3<f32>) -> vec3<f32> {
    let signed = i32(round(vine.z));
    if signed == 0 {
        return rgb;
    }
    let seed = abs(signed);
    let eaved = signed < 0;
    // On the world's pixels, not the atlas's: the kit is drawn denser than
    // the world, and grown on its texels a leaf came out in stripes.
    let column = i32(floor(drawn.x));
    let row = i32(floor(drawn.y));
    let rise = UPWARD.y * ISO_K;
    let up = vine.x * rise;
    let down = (vine.y - vine.x) * rise;
    let storey = KIT_STOREY * rise;
    let slot = i32(floor(drawn.x / VINE_SPAN));
    var grown = rgb;
    for (var k = slot - 1; k <= slot + 1; k = k + 1) {
        if vine_roll(k, seed, 0) >= VINE_SHARE {
            continue;
        }
        let hung = vine_roll(k, seed, 1) < VINE_HUNG;
        if eaved && !hung {
            continue;
        }
        let length = storey * select(mix(0.35, 1.2, vine_roll(k, seed, 2)), mix(0.15, 0.5, vine_roll(k, seed, 2)), hung);
        if eaved {
            grown = vine_draped(grown, k, seed, column, row, floor(-down));
            continue;
        }
        let along = floor(select(up, down, hung));
        if along < 0.0 || along > length + 1.0 {
            continue;
        }
        let root = f32(k) * VINE_SPAN + 3.0 + floor(vine_roll(k, seed, 3) * (VINE_SPAN - 6.0));
        let sway = round(sin(along * 0.21 + vine_roll(k, seed, 4) * 6.283) * 1.6);
        let across = abs(f32(column) - root - sway);
        let young = 1.0 - along / length;
        let spot = vine_roll(column, row, seed);
        let reach = 1.0 + floor(2.0 * young) + select(2.0, 0.0, hung || along > 2.0);
        if across < 0.5 && along <= length {
            grown = vine_lit(VINE_STEM);
        } else if across <= reach && spot < 0.15 + 0.5 * young {
            let shade = vine_roll(row, column, seed + 7);
            grown = vine_lit(select(select(VINE_MID, VINE_LIGHT, shade < 0.3), VINE_DARK, shade > 0.75));
        }
    }
    return grown;
}

// A hung vine's head where it comes over the eave: a clump lying along the
// roof's edge, widest at it, `over` rows up the slope from the wall's top.
fn vine_draped(rgb: vec3<f32>, k: i32, seed: i32, column: i32, row: i32, over: f32) -> vec3<f32> {
    if over < -VINE_LIP || over > VINE_CREEP {
        return rgb;
    }
    let root = f32(k) * VINE_SPAN + 3.0 + floor(vine_roll(k, seed, 3) * (VINE_SPAN - 6.0));
    let across = abs(f32(column) - root);
    let reach = 4.0 - max(over, 0.0) * 0.4;
    let spot = vine_roll(column, row, seed);
    if across > reach || spot > 0.7 - max(over, 0.0) * 0.06 {
        return rgb;
    }
    let shade = vine_roll(row, column, seed + 7);
    return vine_lit(select(select(VINE_MID, VINE_LIGHT, shade < 0.4), VINE_DARK, shade > 0.8));
}

fn vine_roll(a: i32, b: i32, c: i32) -> f32 {
    var h = (bitcast<u32>(a) * 0x9e3779b1u) ^ (bitcast<u32>(b) * 0x85ebca77u) ^ (bitcast<u32>(c) * 0xc2b2ae3du);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    h = h ^ (h >> 15u);
    return f32(h >> 8u) / 16777216.0;
}

// sRGB bytes that never pass through the sRGB atlas.
fn vine_lit(colour: vec3<f32>) -> vec3<f32> {
    let low = colour / 12.92;
    let high = pow((colour + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, low, colour <= vec3<f32>(0.04045));
}

// The ponds' deep colours and their caustic light, kept to the art's pixels:
// a city's river and moat move as the ponds do, at a few sines a texel.
const WATER_DEEP: vec3<f32> = vec3<f32>(0.055, 0.210, 0.400);
const WATER_LIGHT: vec3<f32> = vec3<f32>(0.450, 0.780, 0.820);

fn kit_water(ground: vec2<f32>) -> vec3<f32> {
    let p = floor(ground * 16.0) / 16.0;
    let t = globals.time;
    let wave = sin(p.x * 1.7 + t * 0.7) + sin(p.y * 2.3 - t * 0.5) + sin((p.x - p.y) * 1.1 + t * 0.9);
    let slice = fract(wave * 0.6 + p.x * 0.05);
    let lit = select(0.0, 0.22, slice < 0.08);
    return mix(WATER_DEEP, WATER_LIGHT, lit);
}
