// The sea. The vertex stage lifts the grid by a sum of Gerstner waves, the
// trochoids a deep-water swell makes; the fragment stage takes the same
// waves' normal per pixel, so far water the grid is too coarse to carry still
// glitters, and adds ripples finer than any wave.
//
// Near the land the seabed field (`terrain::shore`) takes over: each open-sea
// wave dies where the water grows too shallow for its length, and the shore's
// own swell comes in along the field's phase, slowing and shortening as the
// water shoals, growing until it is too tall for the depth under it, then
// breaking into foam on the sand.
//
// What is seen through the water comes from how much of it lies between the
// surface and the ground behind, read from the depth prepass: clear and teal
// over the shallows, dark and opaque over the deep, foam where it thins to
// nothing at the shore. The sky's reflection takes over toward grazing, as
// water's Fresnel term says it should.

import bevy_pbr::{
    render::mesh_functions,
    render::forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    render::view_transformations::{position_world_to_clip, depth_ndc_to_view_z},
    render::mesh_view_bindings::{view, globals, lights},
    render::pbr_fragment::pbr_input_from_standard_material,
    render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    prepass::utils::prepass_depth,
};
import bevy_render::maths::quat_rotate;

@if(ATMOSPHERE)
import bevy_pbr::{
    render::mesh_view_bindings::{atmosphere, atmosphere_transmittance_texture, atmosphere_transmittance_sampler},
    atmosphere::bruneton_functions::transmittance_lut_r_mu_to_uv,
};
@if(ENVIRONMENT_MAP)
import bevy_pbr::render::mesh_view_bindings::{light_probes, environment_map_sampler};
@if(ENVIRONMENT_MAP && MULTIPLE_LIGHT_PROBES_IN_ARRAY)
import bevy_pbr::render::mesh_view_bindings::specular_environment_maps;
@if(ENVIRONMENT_MAP && !MULTIPLE_LIGHT_PROBES_IN_ARRAY)
import bevy_pbr::render::mesh_view_bindings::specular_environment_map;

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> deep: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> shallow: vec4<f32>;
// The coast about the eye in two windows: each one's first sample (x, z) from
// the coast's origin, its side in metres, and the shore swell's angular
// frequency.
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<uniform> coast_near: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(114) var<uniform> coast_far: vec4<f32>;
// Per texel: seabed height over the sea, metres to the shoreline (out to sea
// positive), the shore swell's phase.
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var seabed_near: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(115) var seabed_far: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var seabed_sampler: sampler;

// The waves are `ocean::waves`'s, drawn from an ocean spectrum and handed
// in: each heading off the swell's own, wavelength, steepness, phase. The
// same sums are taken on the CPU for what floats, so these must be read,
// never redefined here.
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var<uniform> waves: array<vec4<f32>, 48>;
// The shore swell's amplitude, the depth it feels the bottom at, the
// breaking limit, and the open swell's heading.
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var<uniform> shore_swell: vec4<f32>;

// Ripples from what is in the water (`ocean::ripples`): heights per cell,
// and the square's west and north edge, metres a cell, cells a side.
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var ripple_heights: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var<uniform> ripples_at: vec4<f32>;
// The open waves' sideways pull (`waves::chop`).
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var<uniform> sea: vec4<f32>;
// What foam is drawn from (`ocean::foam`): how soon a place is foam as foam
// comes on, its surface's lean along x and z, and its bubbles' height.
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var foam_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var foam_sampler: sampler;
// Each wave's heading (x and z), wavenumber and turning rate (`waves::rates`).
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var<uniform> rates: array<vec4<f32>, 48>;
// The world's origin from the coast's (`shore::Laid`), the open waves'
// steepnesses summed, and their slopes' variance summed.
@group(constants::MATERIAL_BIND_GROUP) @binding(113) var<uniform> home: vec4<f32>;
// How hard rain strikes the sea about the eye (`ocean::pitted`), in x.
@group(constants::MATERIAL_BIND_GROUP) @binding(116) var<uniform> rain: vec4<f32>;
// Metres of sea one tile of it covers, and how thick foam stands at its
// thickest.
const FOAM_TILE: f32 = 4096.0 / 1860.0;
const FOAM_THICK: f32 = 0.05;

const TAU: f32 = 6.283185307;
const WAVES: u32 = 48u;
// Metres after which every pattern here repeats (`planet::TILE`): each noise's
// lattice wraps on it and each turn is one whose sines are whole fractions,
// so the world's origin is told within it (`sea.zw`) and nothing jumps.
const TILE: f32 = 4096.0;

fn ripple(p: vec2<f32>) -> f32 {
    return stirred(p).x;
}

// The ripples' height at `p` and the foam churned up there, each cell a soft
// hump shared with its eight neighbours (a quadratic B-spline): a float
// texture is not filtered, and blended two by two the grid came through.
// Where the square lies is read from its own first texel, so its place and
// its contents never reach the shader a frame apart.
fn stirred(p: vec2<f32>) -> vec2<f32> {
    let corner = textureLoad(ripple_heights, vec2(0, 0), 0).rg;
    let f = (p - corner) / max(ripples_at.z, 1e-4);
    let last = ripples_at.w - 2.0;
    if ripples_at.w < 5.0 || f.x < 2.0 || f.y < 2.0 || f.x >= last || f.y >= last {
        return vec2(0.0);
    }
    let c = vec2<i32>(floor(f + 0.5));
    let d = f - vec2<f32>(c);
    let wx = vec3(0.5 * (0.5 - d.x) * (0.5 - d.x), 0.75 - d.x * d.x, 0.5 * (0.5 + d.x) * (0.5 + d.x));
    let wy = vec3(0.5 * (0.5 - d.y) * (0.5 - d.y), 0.75 - d.y * d.y, 0.5 * (0.5 + d.y) * (0.5 + d.y));
    var sum = vec2(0.0);
    for (var j = 0; j < 3; j++) {
        for (var i = 0; i < 3; i++) {
            sum += textureLoad(ripple_heights, c + vec2(i - 1, j - 1), 0).rg * wx[i] * wy[j];
        }
    }
    return sum;
}

// The foam churned up at `p`: where it is read wanders by a little noise,
// so its patches are not the square's cells writ large.
fn churned(p: vec2<f32>, g: vec2<f32>) -> f32 {
    let astray = vec2(tiled(g * (11059.0 / TILE), 11059.0), tiled(g * (11059.0 / TILE) + vec2(31.7, 12.3), 11059.0)) - 0.5;
    return stirred(p + astray * 0.22).y;
}

struct Swell {
    offset: vec3<f32>,
    normal: vec3<f32>,
    // Of the waves' steepness, the share left out for being finer than the
    // pixel could show, and the variance of the slopes left out.
    lost: f32,
    hidden_slopes: f32,
    // The ground's height over the sea, the metres of water over it, and how
    // much is breaking.
    ground: f32,
    depth: f32,
    foam: f32,
    // Foam a wave has left on the shallows after crashing, and which way
    // the backwash carries it.
    residue: f32,
    seaward: vec2<f32>,
    // Of a wave's period, how long since its crest passed: how spent the
    // foam it left is.
    age: f32,
    // Which way, and how fast, the water at the surface is going, m/s:
    // what carries the foam.
    flow: vec2<f32>,
    // How near to breaking the shore swell here is, and how near its crest
    // this point is (one on the crest line), for the build-up to be seen.
    steepening: f32,
    crest: f32,
    // The water in the lee of a bore's rolling face, just ahead of it.
    lee: f32,
    // How much of a bore's rolling face this is, and of its lip above it.
    face: f32,
    lip: f32,
}


// Past the windows, the open sea; `shore::OPEN`.
const OPEN: vec4<f32> = vec4<f32>(-60.0, 1000.0, 0.0, 0.0);
// Metres off the shore within which its own swell stands, and from which the
// open sea's alone does; `waves::SHOREWARD` keeps the same.
const SHOREWARD: vec2<f32> = vec2<f32>(90.0, 150.0);

// How far a place in a window is from its middle, of its half side.
fn rimward(uv: vec2<f32>) -> f32 {
    return 2.0 * max(abs(uv.x - 0.5), abs(uv.y - 0.5));
}

// How much of the near window `p` is read from: it gives way to the far one
// with distance from the eye, so it is not seen to move.
fn nearness(p: vec2<f32>) -> f32 {
    let uv = (p + home.xy - coast_near.xy + vec2(0.5)) / coast_near.z;
    let off = distance(view.world_position, vec3(p.x, 0.0, p.y));
    return (1.0 - smoothstep(110.0, 150.0, off)) * (1.0 - smoothstep(0.95, 1.0, rimward(uv)));
}

fn bed_at(p: vec2<f32>, near: f32) -> vec4<f32> {
    let q = p + home.xy + vec2(0.5);
    var here = OPEN;
    if near < 1.0 {
        let uv = (q - coast_far.xy) / coast_far.z;
        let within = 1.0 - smoothstep(0.9, 1.0, rimward(uv));
        if within > 0.0 {
            here = mix(OPEN, textureSampleLevel(seabed_far, seabed_sampler, uv, 0.0), within);
        }
    }
    if near > 0.0 {
        here = mix(here, textureSampleLevel(seabed_near, seabed_sampler, (q - coast_near.xy) / coast_near.z, 0.0), near);
    }
    return here;
}

fn bed(p: vec2<f32>) -> vec4<f32> {
    return bed_at(p, nearness(p));
}

// The lag along the coast, radians a metre, of a swell that comes from one
// side rather than square on; `waves::ASLANT` and `terrain.wesl` keep the
// same.
const ASLANT: f32 = 0.016;

// The shore's clock at `p`: how far through its waves the sea is there,
// uneven in time and along the coast, or every wave came six seconds after
// the last along the whole shore at once. `waves::clock` and `terrain.wesl`
// keep the same.
fn clock(p: vec2<f32>, t: f32) -> f32 {
    return coast_near.w * t + 0.8 * sin(0.23 * t) + 0.5 * sin(0.091 * t + 1.0)
        + 0.6 * sin(0.05 * p.y + 0.031 * p.x + 1.7) + 0.35 * sin(0.117 * p.y - 0.043 * p.x)
        + ASLANT * p.y;
}

// Metres up the beach, in height, the biggest wave's swash reaches; the
// ground's shader (`terrain.wesl`) keeps the same, for the wet it leaves.
const RUNUP: f32 = 0.6;

// The swash at `p`: how high up the sand the water has run (`x`, metres over
// the still sea), how much it is still rushing up rather than draining
// (`y`), and how far through its wave it is (`z`, nought as the bore lands).
// The terrain's shader times its wet sand by the very same.
fn surge(w: vec2<f32>, t: f32) -> vec4<f32> {
    let p = w + home.xy;
    // On the shoreline's clock everywhere, seaward points too: a swash is
    // one sheet with one front.
    let f = -clock(p, t);
    let sets = 0.55 + 0.45 * sin(0.2 * f + 0.021 * p.x + 0.017 * p.y);
    // Each wave runs up its own stretches of the beach, its pattern taken
    // up as its rush starts from nothing.
    let wave = floor((1.5707963 - f) / TAU + 0.08);
    let own = vec2(fract(wave * 0.618) * 64.0, fract(wave * 0.414) * 64.0);
    let fingers = 1.0 + 0.9 * (noise(p * 0.22 + own) - 0.5) + 0.4 * (noise(p * 0.9 + own) - 0.5);
    let reach = RUNUP * sets * fingers;
    // The run-up is the bore's own: thrown up the sand fast over a third of
    // the wave's period, then draining back the rest. It starts a little
    // before the crest, with the white water that runs ahead of it; the
    // same lead as `terrain.wesl`.
    let u = fract((1.5707963 - f) / TAU + 0.08);
    let rising = 1.0 - (1.0 - u / 0.3) * (1.0 - u / 0.3);
    let falling = (u - 0.3) / 0.7;
    let rush = select(1.0 - falling * falling, rising, u < 0.3);
    // The rush comes on over the last of the wave before, not at the turn
    // of the clock, where the foam's drift reversed in one frame.
    let rushing = max(1.0 - smoothstep(0.25, 0.45, u), smoothstep(0.88, 1.0, u));
    return vec4(reach * rush, rushing, u, sets);
}

// How much of a wave of `length` a pixel `pixel` metres across can show:
// all of it over eight pixels a wave, none under three. Finer, it lands on
// each pixel at a new phase every frame and the far sea glitters.
fn shown(length: f32, pixel: f32) -> f32 {
    return smoothstep(3.0 * pixel, 8.0 * pixel, length);
}

// The waves at `p` on the still surface at time `t`, their height scaled by
// `fade`, each kept as far as a pixel `pixel` metres across can show it
// (GPU Gems 1, ch. 1, "Effective Water Simulation from Physical Models").
fn swell(p: vec2<f32>, t: f32, fade: f32, pixel: f32) -> Swell {
    let near = nearness(p);
    let here = bed_at(p, near);
    let depth = max(-here.x, 0.0);
    var kept = 0.0;
    var kept_slopes = 0.0;
    var foam = 0.0;
    var residue = 0.0;
    var surf = 0.0;
    var steepening = 0.0;
    var age = 0.0;
    var flow = vec2(0.0);
    var crest = 0.0;
    var lee = 0.0;
    var face = 0.0;
    var lip = 0.0;
    var seaward = vec2(0.0);
    var offset = vec3(0.0);
    var along_x = vec3(1.0, 0.0, 0.0);
    var along_z = vec3(0.0, 0.0, 1.0);
    for (var i = 0u; i < WAVES; i++) {
        let w = waves[i];
        let keep = shown(w.y, pixel);
        // They come longest first.
        if keep <= 0.0 {
            break;
        }
        let rate = rates[i];
        let d = rate.xy;
        let k = rate.z;
        kept += w.z * keep;
        kept_slopes += w.z * w.z * 0.5 * keep * keep;
        // A wave feels the bottom at half its length down, and is gone
        // in water a twentieth of its length deep.
        let shoal = smoothstep(0.05 * w.y, 0.5 * w.y, depth);
        let s = w.z * fade * keep * shoal;
        // A wave that is not there is not worked out.
        if s <= 0.0 {
            continue;
        }
        let a = s / k;
        let f = k * dot(d, p) - rate.w * t + w.w;
        let c = cos(f);
        let n = sin(f);
        // The sideways pull scaled by `waves::chop`, the height not.
        let h = a * sea.x;
        let hs = s * sea.x;
        offset += vec3(d.x * h * c, a * n, d.y * h * c);
        along_x += vec3(-d.x * d.x * hs * n, d.x * s * c, -d.x * d.y * hs * n);
        along_z += vec3(-d.x * d.y * hs * n, d.y * s * c, -d.y * d.y * hs * n);
    }
    // The shore's swell, heading down the phase field's slope, its
    // wavenumber the slope's steepness. Its foam is worked out on the sand
    // too, on the shoreline's phase, and clipped in the fragment stage to
    // where the water has reached.
    let offing = 1.0 - smoothstep(SHOREWARD.x, SHOREWARD.y, here.y);
    if here.x < RUNUP * 2.0 && offing > 0.0 {
        let h = p + home.xy;
        // As far apart as the window's samples lie.
        let e = vec2(mix(4.0, 1.0, near), 0.0);
        let slope_x = bed_at(p + e.xy, near) - bed_at(p - e.xy, near);
        let slope_z = bed_at(p + e.yx, near) - bed_at(p - e.yx, near);
        let g = vec2(slope_x.z, slope_z.z) * 0.5 / e.x;
        let k = max(length(g), 1e-3);
        // The swell itself stands only in water with a heading to come in on.
        let stands = depth > 0.0 && length(g) > 1e-3;
        let sea_grad = vec2(slope_x.y, slope_z.y);
        let to_sea = sea_grad / max(length(sea_grad), 1e-4);
        {
            let d = select(-to_sea, -g / k, stands);
            let f = -(here.z + clock(h, t));
            // Sets of larger waves come in among smaller, and not all along
            // the coast at once (`waves::sets`).
            let sets = 0.55 + 0.45 * sin(0.2 * f + 0.021 * h.x + 0.017 * h.y);
            // The swell is there all the way out, not faded in where it
            // begins to feel the bottom.
            let rises = smoothstep(0.0, 0.3, depth);
            // Green's law: a wave grows as the fourth root of the depth it
            // has come up from. Breaking is judged by the wave as grown;
            // `rises` only flattens the drawn surface into the waterline.
            // A crest stands in peaks that run along it (`waves::peaks`),
            // laid on the world's axes: the heading is never quite steady.
            let wander = 0.4 * sin(0.9 * here.z);
            // Between its peaks a wave falls to a quarter of their height,
            // too low to break, so each hump breaks at its middle first. The
            // peaks keep nearly to their places from one wave to the next.
            let hump = 0.5 + 0.5 * sin(0.13 * h.y + 0.05 * h.x + 0.12 * f + 1.1 + wander);
            let peaks = 0.25 + 1.2 * hump * hump * (3.0 - 2.0 * hump)
                * (1.0 + 0.2 * sin(0.31 * h.y - 0.11 * h.x - 0.3 * f - wander));
            let grown = shore_swell.x * pow(shore_swell.y / max(depth, 0.2), 0.25) * sets * peaks * fade * offing;
            var a = grown * rises;
            let most = shore_swell.z * depth;
            // How far past what the depth can carry the wave is, varied
            // along the crest so one stretch breaks before its neighbour.
            let over = grown / max(most, 1e-3) * (1.0 + 0.16 * sin(0.37 * h.y + 0.13 * h.x + 1.3) * sin(0.11 * h.y - 0.07 * h.x));
            // A crest starts to whiten well before it is too tall to stand,
            // as it steepens, so the build to the break is seen.
            let breaking = smoothstep(0.6, 0.95, over) * rises;
            // The bore's foam is carried right to the waterline, where
            // `rises` has faded the swell's height out.
            let inshore = 1.0 - smoothstep(0.6, 1.0, depth / shore_swell.y);
            let broken = smoothstep(0.55, 1.9, over) * inshore;
            a = select(0.0, min(a, most), stands);
            let n = sin(f);
            // A wave in shallow water is not a sine: its crest narrow and
            // peaked, its trough long and flat (cnoidal), leaning forward
            // as it nears breaking. `waves::sea` keeps the same.
            let shallow = (1.0 - smoothstep(0.3, 1.0, k * depth)) * rises;
            let peaked = 1.0 + 1.3 * shallow;
            let skew = min(0.25 * shallow + 0.4 * breaking, 0.6);
            // Turns from the crest, counted on ahead of it; and the same
            // run faster down the face and slower up the back.
            let phi = f - 1.5707963;
            let quickens = 1.0 + skew * sin(phi);
            let theta = phi + skew * (1.0 - cos(phi));
            let high = 0.5 + 0.5 * cos(theta);
            let mean = 0.5 / (1.0 + 0.33 * (peaked - 1.0));
            let lift = 2.0 * a * (pow(max(high, 1e-4), peaked) - mean);
            let lift_on = -a * peaked * pow(max(high, 1e-4), peaked - 1.0) * sin(theta) * quickens;
            // Its water goes to and fro more than up and down: in shallow
            // water the orbits are flat, by one over tanh(kh). Held well
            // short of where the surface would fold over itself.
            let reach = min(a * (1.0 + 1.5 * breaking) / max(tanh(k * depth), 0.25), 0.5 / (k * (1.0 + skew)));
            let slide = -reach * sin(theta);
            let slide_on = -reach * cos(theta) * quickens;
            offset += vec3(d.x * slide, lift, d.y * slide);
            along_x += vec3(d.x * d.x * k * slide_on, d.x * k * lift_on, d.x * d.y * k * slide_on);
            along_z += vec3(d.x * d.y * k * slide_on, d.y * k * lift_on, d.y * d.y * k * slide_on);
            // A wave spills from the top: the crest whitens, the white runs
            // down its face, then a bore of foam that thins behind it.
            let since = fract((1.5707963 - f) / TAU);
            let cap = smoothstep(0.92 - 0.6 * broken, 1.0, n) * smoothstep(0.0, 0.2, broken);
            // Its front is ragged, leading the crest by a margin that wanders.
            let ragged = (noise(h * 0.9 + vec2(t * 0.2, 0.0)) - 0.5) * 0.09 + (noise(h * 3.1) - 0.5) * 0.04;
            // And it thins forward in tongues, a metre or two apart, each wave
            // unlike the last; what it leaves lasts longer in some stretches.
            let nth = floor((1.5707963 - f) / TAU);
            let tongues = (noise(h * 0.32 + vec2(nth * 7.3, t * 0.12)) - 0.5) * 0.2 + (noise(h * 1.1 + vec2(nth * 3.1, t * 0.3)) - 0.5) * 0.09;
            let leads = pow(smoothstep(0.8, 0.99, since + ragged * 1.6 + tongues), 1.6);
            let lasts = mix(1.5, 4.6, noise(h * 0.19 + vec2(nth * 13.7, nth * 5.9)));
            let bore = smoothstep(0.4, 1.0, broken) * max(exp(-lasts * since), leads);
            // White water is a mass: a step of water with a steep face ahead
            // and a long back behind, as tall as the depth lets it be. Its
            // slope goes into the surface's own, so the face is lit as one.
            if stands {
                // Taller, and heaped here and slack there; the heaps are
                // broad and lie still in the world. Which wave a place
                // belongs to is counted trough to trough here, so one bore
                // is one wave from its face to its back.
                let whose = floor((1.5707963 - f) / TAU + 0.5);
                let heaps = 0.82 + 0.36 * noise(h * 0.13 + vec2(whose * 5.3, whose * 2.9));
                let tall = smoothstep(0.4, 1.0, broken) * min(0.1 + 0.65 * depth, 0.52) * heaps * smoothstep(0.03, 0.25, depth);
                // The face is never narrower than the sea's mesh can hold: a
                // metre and a quarter, two and a half of its squares.
                let face_wide = clamp(1.25 * k / TAU, 0.08, 0.3);
                let u = clamp((since - (1.0 - face_wide)) / face_wide, 0.0, 1.0);
                // Its top is rounded, level at the crest: a corner there is
                // one no mesh holds still.
                let back = 1.0 / (1.0 + 36.0 * since * since);
                offset.y += tall * (back + u * u * (3.0 - 2.0 * u));
                let lean = tall * (-72.0 * since * back * back + 6.0 * u * (1.0 - u) / face_wide) * (-k / TAU);
                along_x.y += d.x * lean;
                along_z.y += d.y * lean;
                face = smoothstep(0.4, 1.0, broken) * 4.0 * u * (1.0 - u) * smoothstep(0.05, 0.3, depth);
                lip = smoothstep(0.4, 1.0, broken) * max(u * u, exp(-40.0 * since)) * smoothstep(0.05, 0.3, depth);
                lee = smoothstep(0.4, 1.0, broken) * smoothstep(0.8, 0.9, since + ragged) * (1.0 - u) * smoothstep(0.05, 0.3, depth);
            }
            // Long before it spills, a feather of spray runs along the very top
            // of the crest, thickening as the wave steepens toward the break.
            let feather = smoothstep(0.35, 0.85, over) * smoothstep(0.965, 1.0, n) * 0.4 * rises;
            foam = max(max(cap, bore), feather);
            steepening = smoothstep(0.3, 0.95, over) * rises;
            crest = n;
            // After the crash the shallows stay scattered with foam that
            // thins and is drawn back out, only behind a wave that broke.
            residue = smoothstep(0.4, 1.0, broken) * (1.0 - smoothstep(0.1, 1.6, depth)) * exp(-0.6 * since);
            age = since;
            // The water under the foam: the swell's own to and fro, the bore
            // carrying its white water in at a good share of the wave's
            // speed, and the shallows draining back once it has passed.
            let celerity = select(0.0, coast_near.w / k, stands);
            flow = d * celerity * 0.3 * bore
                - d * 0.6 * smoothstep(0.3, 0.7, since) * (1.0 - smoothstep(0.1, 1.3, depth));
            surf = rises;
            seaward = to_sea;
        }
    }
    // Where the waves bunch the surface together, crests pinch and whiten:
    // the horizontal displacement's Jacobian falls toward nought.
    let squeeze = along_x.x * along_z.z - along_z.x * along_x.z;
    // Only in the surf, where it sharpens a breaking crest: out at sea this
    // swell is too gentle for whitecaps, and crossing waves blinked white.
    foam = max(foam, smoothstep(0.55, 0.3, squeeze) * 0.6 * surf * smoothstep(0.0, 0.3, foam));
    var out: Swell;
    out.offset = offset;
    out.normal = normalize(cross(along_z, along_x));
    out.lost = 1.0 - kept / home.z;
    out.hidden_slopes = max(home.w - kept_slopes, 0.0);
    out.ground = here.x;
    out.depth = depth;
    out.foam = foam;
    out.residue = residue;
    out.seaward = seaward;
    out.steepening = steepening;
    out.age = age;
    out.flow = flow;
    out.crest = crest;
    out.lee = lee;
    out.face = face;
    out.lip = lip;
    return out;
}

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.547);
}


// Foam's own lumps: a lace of three octaves, which sets how much of the foam
// shows where there is little, and its bumps and hollows where there is a lot.
fn lace(q: vec2<f32>) -> f32 {
    // Bent by a broader noise and each octave turned onto axes of its own,
    // or its blots keep the square lattice's shape.
    let bend = vec2(tiled(q * (2253.0 / TILE) + vec2(3.1, 7.7), 2253.0), tiled(q * (2253.0 / TILE) + vec2(11.3, 2.9), 2253.0)) - 0.5;
    let w = q + bend * 0.7;
    let a = vec2(15.0 * w.x - 8.0 * w.y, 8.0 * w.x + 15.0 * w.y) / 17.0;
    let b = vec2(3.0 * w.x + 4.0 * w.y, -4.0 * w.x + 3.0 * w.y) / 5.0;
    let c = vec2(-w.y, w.x);
    return tiled(a * (5321.0 / TILE), 313.0) * 0.5 + tiled(b * (16795.0 / TILE) + vec2(5.2, 1.7), 3359.0) * 0.3 + tiled(c * 11.0 + vec2(9.4, 3.3), 45056.0) * 0.2;
}

// How tall foam stands at a place in its picture, of its full height, when
// all of the picture above `level` is foam: up steeply at its edge and level
// across its top, and that top heaped in broad mounds, which are not in the
// picture and are made here.
fn stands(at: vec2<f32>, level: f32, dx: vec2<f32>, dy: vec2<f32>) -> f32 {
    let read = textureSampleGrad(foam_map, foam_sampler, at, dx, dy);
    let q = at * FOAM_TILE;
    // Low mounds. Mounded deep and smooth, seen aslant it was drifted snow.
    let mound = 0.6 * tiled(q * (9010.0 / TILE), 1802.0) + 0.4 * tiled(q * (21710.0 / TILE) + vec2(5.2, 1.3), 4342.0);
    return pow(clamp((read.r - level) / 0.4, 0.0, 1.0), 0.6) * mix(0.6, 1.0, mound);
}

// Onto the foam picture's axes, which lie askew to the world's, and back.
fn spun(v: vec2<f32>) -> vec2<f32> {
    return vec2(0.8 * v.x - 0.6 * v.y, 0.6 * v.x + 0.8 * v.y);
}

fn unspun(v: vec2<f32>) -> vec2<f32> {
    return vec2(0.8 * v.x + 0.6 * v.y, -0.6 * v.x + 0.8 * v.y);
}

fn noise(p: vec2<f32>) -> f32 {
    let c = floor(p);
    let f = p - c;
    let s = f * f * (3.0 - 2.0 * f);
    let a = mix(hash(c), hash(c + vec2(1.0, 0.0)), s.x);
    let b = mix(hash(c + vec2(0.0, 1.0)), hash(c + vec2(1.0, 1.0)), s.x);
    return mix(a, b, s.y);
}

// [`noise`] whose lattice repeats every `m` cells.
fn tiled(p: vec2<f32>, m: f32) -> f32 {
    let c = floor(p);
    let f = p - c;
    let s = f * f * (3.0 - 2.0 * f);
    let a0 = c - m * floor(c / m);
    let b = a0 + 1.0;
    let a1 = b - m * floor(b / m);
    let lo = mix(hash(a0), hash(vec2(a1.x, a0.y)), s.x);
    let hi = mix(hash(vec2(a0.x, a1.y)), hash(a1), s.x);
    return mix(lo, hi, s.y);
}

// The slope of two layers of noise drifting across each other: ripples.
fn ripples(p: vec2<f32>, t: f32) -> vec2<f32> {
    let e = 0.05;
    var slope = vec2(0.0);
    for (var i = 0; i < 2; i++) {
        let m = select(6963.0, 17613.0, i == 1);
        let scale = m / TILE;
        let drift = select(vec2(-0.9, 0.35), vec2(-0.4, -0.8), i == 1) * t;
        let q = p * scale + drift;
        let h = tiled(q, m);
        slope += vec2(tiled(q + vec2(e, 0.0), m) - h, tiled(q + vec2(0.0, e), m) - h) / e / scale;
    }
    return slope * 0.25;
}

// Raindrop cells a TILE (0.45 m a cell, whole so the origin's wrap moves
// nothing), seconds between strikes, and cells a ring spreads before it dies.
const PIT_CELLS: f32 = 9102.0;
const PIT_CELL: f32 = TILE / PIT_CELLS;
const PIT_PERIOD: f32 = 0.9;
const PIT_SPREAD: f32 = 0.9;
// Ring crests a cell, and how wide the ring's band stands, in cells.
const PIT_WAVES: f32 = 8.0;
const PIT_BAND: f32 = 0.1;
// The steepest a ring leans the surface.
const PIT_LEAN: f32 = 0.22;

// The slope of rain on the sea: in each cell of two offset lattices a drop
// strikes once a period, at a place and moment of its own, and a ring spreads
// from it and dies. `hard` is the share of cells struck at all.
fn pits(p: vec2<f32>, t: f32, hard: f32) -> vec2<f32> {
    var slope = vec2(0.0);
    for (var layer = 0; layer < 2; layer++) {
        let q = p / PIT_CELL + f32(layer) * vec2(0.37, 0.71);
        let c = floor(q);
        for (var j = -1; j <= 1; j++) {
            for (var i = -1; i <= 1; i++) {
                let n = c + vec2(f32(i), f32(j));
                let cell = n - PIT_CELLS * floor(n / PIT_CELLS) + f32(layer) * 97.0;
                if hash(cell + vec2(5.3, 1.1)) > hard {
                    continue;
                }
                let at = n + vec2(hash(cell), hash(cell + vec2(17.0, 3.0)));
                let age = fract(t / PIT_PERIOD + hash(cell + vec2(31.0, 7.0)));
                let d = q - at;
                let r = max(length(d), 1e-4);
                let off = r - age * PIT_SPREAD;
                let band = exp(-(off * off) / (PIT_BAND * PIT_BAND));
                let dying = (1.0 - age) * (1.0 - age);
                let k = PIT_WAVES * 6.283185307;
                let dh = (-k * sin(off * k) - 2.0 * off / (PIT_BAND * PIT_BAND) * cos(off * k)) * band;
                slope += d / r * dh / k * dying;
            }
        }
    }
    return slope * PIT_LEAN;
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var out: VertexOutput;
    // The grid's waves die away before its edge, where it meets the flat ring.
    let edge = max(abs(vertex.position.x), abs(vertex.position.z));
    let fade = 1.0 - smoothstep(85.0, 124.0, edge);
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(vertex.position, 1.0));
    let swell = swell(world.xz, globals.time, fade, 0.0);
    // In the shallows a vertex stays over its own place on the ground's
    // grid, so the sea's faces lie over the ground's.
    let pull = smoothstep(0.15, 0.7, swell.depth);
    // A ripple stands no taller than the water under it lets it, and not at
    // all on the sand, where the sea's skin lies dry.
    let rippling = smoothstep(0.0, 0.5, swell.depth);
    world = vec4(world.xyz + swell.offset * vec3(pull, 1.0, pull) + vec3(0.0, clamp(ripple(world.xz), -0.1, 0.1) * rippling, 0.0), 1.0);
    // Over the sand the sea runs up the beach as the swash. The grid lies on
    // the sand there, a skin a few centimetres over it on the ground's own
    // grid, and the fragment stage shows it only where the surge has
    // reached, so the sheet's edge is drawn per pixel, not along the grid.
    let still = world_from_local[3].y;
    let ground = swell.ground;
    // A trough never falls through the seabed: the water there thins to a
    // film over the bed.
    if edge < 127.0 {
        world.y = max(world.y, still + ground + 0.04);
    }
    // The whole grid carries it, not only where the waves stand full: tied
    // to their fade, the run-up ended on a line along the beach.
    if ground > -0.05 && edge < 127.0 {
        world.y = max(world.y, still + ground + 0.03);
        let s = surge(world.xz, globals.time);
        let film = s.x - ground;
        if film > 0.0 {
            // Its body lies back from the front rather than standing at it:
            // the grid is a metre a vertex.
            let body = smoothstep(0.05, 0.5, film);
            let height = clamp(film, 0.03, 0.08) + 0.12 * body * s.y;
            world.y = max(world.y, still + ground + height);
        }
    }
    // Past the waved grid the sea is wrapped over the planet: a vertex as far
    // from the middle as it lies over the surface is brought in and dropped
    // to where that is on the sphere. The drop is taken as a half-angle's
    // sine squared: one less a cosine this near one is nothing at all.
    let over = length(vertex.position.xz);
    if over > 200.0 {
        let round = over / sea.y;
        let half = sin(round * 0.5);
        world = vec4(
            world.x + vertex.position.x * (sea.y * sin(round) / over - 1.0),
            world.y - 2.0 * sea.y * half * half,
            world.z + vertex.position.z * (sea.y * sin(round) / over - 1.0),
            1.0,
        );
    }
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    out.world_normal = swell.normal;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let p = in.world_position.xyz;
    let w = p.xz;
    // On the patterns that repeat every TILE metres; and on home's plane, for
    // what only lies by the island's shore.
    let g = w + sea.zw;
    let h = w + home.xy;
    let t = globals.time;

    // Metres of sea under this pixel: grazing, far more across than near.
    let pixel = max(length(fwidth(p.xz)), 1e-4);
    let swell = swell(w, t, 1.0, pixel);
    // The ripples' finer layer is a quarter metre across.
    var fine = ripples(g, t) * shown(0.25, pixel);
    // Rain's rings are a few centimetres a crest: not drawn past where a
    // pixel can hold them.
    let seen_pits = shown(PIT_CELL / PIT_WAVES, pixel);
    if rain.x > 0.0 && seen_pits > 0.0 {
        fine += pits(g, t, rain.x) * seen_pits;
    }
    // The ripples' slope, from their heights a cell either side.
    let e = vec2(ripples_at.z, 0.0);
    let rippled = vec2(ripple(w + e.xy) - ripple(w - e.xy), ripple(w + e.yx) - ripple(w - e.yx))
        / (2.0 * max(e.x, 1e-4)) * smoothstep(0.0, 0.5, swell.depth);
    // However hard the water is struck, a ripple's face only leans so far:
    // steeper, it turned the surface on edge and mirrored the sky in a wall.
    let leaning = rippled / max(1.0, length(rippled) / 0.22);
    // A ripple leans the surface only as far as it still mirrors the sky:
    // further, seen from low down, each was an opaque pock of the sea's
    // dark. A wave's own face is left be, and handled below.
    let toward = normalize(view.world_position - p);
    let rippling = vec3(-fine.x - leaning.x, 0.0, -fine.y - leaning.y);
    let plain = reflect(-toward, normalize(swell.normal)).y;
    let leant = reflect(-toward, normalize(swell.normal + rippling)).y;
    var kept = 1.0;
    if leant < 0.03 && plain > leant {
        kept = clamp((plain - 0.03) / (plain - leant), 0.0, 1.0);
    }
    // Far off the sea leans away with the planet under it.
    let leaning_away = vec3(p.x - view.world_position.x, 0.0, p.z - view.world_position.z) / sea.y;
    // Of waves too fine to draw, those seen are the ones leaning to the eye,
    // which mirror the sky well over the horizon.
    let unseen = max(swell.lost, 1.0 - shown(0.25, pixel));
    let eyeward = vec3(toward.x, 0.0, toward.z) * 0.13 * unseen * (1.0 - smoothstep(0.15, 0.5, toward.y));
    var n = normalize(swell.normal + rippling * kept + leaning_away + eyeward);
    // A face tilted toward the eye can mirror a ray below the horizon, where
    // the sky's map holds brown ground; that reflection is let go.
    let mirrored = reflect(-toward, n);
    // Eased over a wide turn, so such a face shades rather than cuts out;
    // what it mirrors instead, the sea, is laid into its colour below.
    let sees_sky = smoothstep(-0.6, 0.15, mirrored.y);
    // Seen aslant, the sea is mostly the sky it mirrors: the faces turned to
    // the eye, which mirror little, hide behind those that do.
    let aslant = 1.0 - smoothstep(0.03, 0.5, toward.y);
    // What the waves left out still roughens the water as a whole, so the
    // far sea is a soft sheen where the sun is, not a sharp glint flickering.
    let lost = unseen;

    // Water between the surface and what is behind it, along the view.
    let behind = prepass_depth(in.position, 0u);
    var thick = 1.0e4;
    if behind > 0.0 {
        thick = max(depth_ndc_to_view_z(in.position.z) - depth_ndc_to_view_z(behind), 0.0);
    }
    // Coloured by the water straight down, which does not swing as the
    // view does; seen through by the water along the view.
    // Red is lost in the first metres, green in the next: sand's pale green,
    // then turquoise, then the blue.
    var body = deep.rgb + (shallow.rgb - deep.rgb) * exp(-swell.depth * vec3(0.55, 0.15, 0.11));
    // What of the sun comes through a crest's thin top to an eye it stands
    // between, over the little it scatters to every side.
    let tip = max(smoothstep(0.1, 0.75, swell.offset.y), swell.steepening * smoothstep(0.4, 0.95, swell.crest));
    var glow = vec3(0.0);
    if tip > 0.0 && lights.n_directional_lights > 0u {
        let sun = lights.directional_lights[0];
        let through = pow(max(dot(-pbr_input.V, normalize(sun.direction_to_light - n * 0.3)), 0.0), 4.0);
        // Low, it comes the longer way through the air and the redder.
        let air = exp(-vec3(0.035, 0.09, 0.19) / max(sun.direction_to_light.y + 0.08, 0.04));
        glow = sun.color.rgb * air * vec3(0.012, 0.085, 0.066) * tip * (0.12 + through) / 3.14159;
    }
    // A wave coming up to break shows it: its shoreward face darkens as it
    // stands up, and the thinning lip turns glassy green with the light
    // through it.
    let facing_shore = smoothstep(0.0, 0.35, dot(n.xz, -swell.seaward));
    body *= 1.0 - 0.35 * swell.steepening * facing_shore;
    body += vec3(0.03, 0.15, 0.12) * swell.steepening * smoothstep(0.55, 0.95, swell.crest);
    // A bore's face stands over the water ahead of it and darkens it, which
    // is what shows the white water as a step rolling in and not a stain.
    body *= 1.0 - 0.4 * swell.lee;
    // On the sand the water is the swash's: up the beach while it rushes,
    // back down as it drains.
    let ground = swell.ground;
    let on_sand = smoothstep(-0.06, 0.0, ground);
    // On the sand the water exists only within the near grid (the outer
    // ring lies flat under the beach); it fades with distance well short of
    // the grid's edge, so it never stops on a line.
    let sand_seen = mix(1.0, 1.0 - smoothstep(90.0, 118.0, distance(view.world_position.xz, p.xz)), on_sand);
    // The swash is one body of water from the shallows up the sand: its
    // weight grows over the last half metre of depth.
    let shore_w = 1.0 - smoothstep(0.0, 0.5, -ground);
    var s = vec4(0.0);
    if shore_w > 0.0 {
        s = surge(w, t);
    }
    let out_to_sea = swell.seaward;

    // Out past the surf the wind takes the tops off the taller crests, here
    // and there and for a few seconds, where a gust is passing.
    var whitecap = 0.0;
    if swell.offset.y > 0.16 && swell.depth > 2.5 {
        let gust = smoothstep(0.58, 0.74, tiled(g * (164.0 / TILE) + vec2(t * 0.045, t * 0.03), 164.0) * 0.7 + tiled(g * (532.0 / TILE) - vec2(t * 0.02, t * 0.05), 532.0) * 0.3);
        if gust > 0.0 {
            // Not on every crest a gust crosses, or its patch is a board of dots.
            let breaks_here = smoothstep(0.42, 0.68, tiled(g * (1270.0 / TILE) + vec2(t * 0.06, -t * 0.04), 1270.0) * 0.65 + tiled(g * (3686.0 / TILE) - vec2(t * 0.05, t * 0.02), 3686.0) * 0.35);
            whitecap = gust * breaks_here * smoothstep(0.16, 0.42, swell.offset.y) * smoothstep(2.5, 6.0, swell.depth);
        }
    }
    let amount = max(clamp(swell.foam * 0.95, 0.0, 0.88), 0.7 * whitecap);
    // The foam drifts slowly along the coast, so one wave's does not lie in
    // the lobes of the last.
    let adrift = g + vec2(0.08, 0.05) * t;
    // And it is carried by how far the water has taken it, not how fast the
    // water is going: up the beach and back with the swash, thrown ahead as
    // a bore passes and let back after. A flow map lurched each time the
    // water turned round.
    let ran = select(1.0 - ((s.z - 0.3) / 0.7) * ((s.z - 0.3) / 0.7), 1.0 - (1.0 - s.z / 0.3) * (1.0 - s.z / 0.3), s.z < 0.3);
    let thrown = swell.age / 0.15 * exp(1.0 - swell.age / 0.15) * (1.0 - smoothstep(0.1, 1.6, swell.depth));
    let taken = -out_to_sea * 1.6 * ran * shore_w - swell.seaward * 0.9 * thrown * (1.0 - shore_w);
    let afloat = adrift - taken;
    // Its lace, which frays the water's own edge too.
    var here = 0.5;
    var speck = 0.0;
    let fringe = swell.depth < 1.0;
    if fringe {
        here = lace(afloat);
        speck = tiled(afloat * 9.0, 36864.0) - 0.5;
    }
    // The crash's leavings: what a broken wave's foam comes down to in the
    // shallows. The same foam grown old, laid with the rest of it below.
    let leavings = clamp(swell.residue * mix(0.6, 0.2, swell.age), 0.0, 0.6)
        * (1.0 - smoothstep(0.85, 1.0, swell.age));

    // On the sand the water is the swash's sheet, and nothing beyond its
    // edge, which is the foam's: ragged with the lace, not a smooth contour.
    let covered = smoothstep(0.0, 0.06, s.x - ground + (here - 0.5) * 0.08 + speck * 0.03);
    // Between surges the sea's edge is not the still-water contour, a ruled
    // line on a straight beach: the resting level wanders by a few
    // centimetres along the shore and laps a little.
    let rest = 0.08 * (noise(h * 0.13) - 0.5) + 0.025 * sin(t * 1.1 + 0.31 * h.x - 0.23 * h.y);
    let reached = smoothstep(0.0, 0.06, max(s.x, rest) - ground + (here - 0.5) * 0.08);
    // As foamy as the wave that landed. Heaviest at the sheet's front, where
    // the foam it pushes piles up, and lace behind it.
    let front = 1.0 - smoothstep(0.03, 0.35, max(s.x - ground, 0.0));
    let surging = covered * mix(0.3 * (1.0 - smoothstep(0.3, 0.95, s.z)), 0.9, s.y) * mix(0.55, 1.0, (s.w - 0.1) / 0.9)
        * mix(0.42, 1.0, front);
    // The sea's foam and the sheet's are laid together as one amount; at
    // the shore, only where the water is.
    let clip = mix(1.0, reached, shore_w);
    // Whatever stands or floats in the water wears a collar of foam as a
    // wave breaks against it. Found from what lies close behind the surface
    // and is not the seabed: it stands clear of the ground where the view
    // strikes it.
    let struck = p - pbr_input.V * thick;
    let standing = smoothstep(0.06, 0.18, struck.y - bed(struck.xz).x);
    let column = max(swell.depth, max(s.x - ground, 0.0) * covered);
    // And all round it, the foam churned up where it was struck
    // (`ocean::ripples`), which spreads and lingers after the wave has gone.
    var churned_up = 0.0;
    if distance(view.world_position.xz, w) < 120.0 {
        churned_up = min(churned(w, g) * 1.6, 1.0) * smoothstep(0.02, 0.12, column);
    }
    // The collar is a broken ring of lace in quiet water, and stands white
    // and wide when white water strikes the body or the body churns it.
    let hit = max(max(swell.foam, surging * shore_w), churned_up);
    let lapping = 0.5 + 0.5 * sin(t * 2.3 + 6.0 * tiled(g * (6963.0 / TILE), 6963.0));
    let collar = standing * smoothstep(0.03, 0.15, column)
        * (1.0 - smoothstep(0.0, mix(0.05, 0.1, lapping) + 0.5 * hit, thick));
    let laid = max(max(max(amount * clip, surging * shore_w), max(collar * mix(0.42, 0.85, smoothstep(0.1, 0.6, hit)), churned_up * 0.9)), leavings * clip * 0.8);
    let foam_dx = spun(dpdx(p.xz)) / FOAM_TILE;
    let foam_dy = spun(dpdy(p.xz)) / FOAM_TILE;
    // And on the sand, as the sheet drains, it goes back in lines down the
    // slope.
    let draining = smoothstep(0.32, 0.6, s.z) * shore_w;
    var foam = 0.0;
    var heaped = 0.0;
    var froth = vec3(1.0);
    var shade = 0.0;
    // Most of the sea has no foam to draw.
    if laid > 0.002 {
        if !fringe {
            here = lace(afloat);
        }
        // Foam's own shape is read from a picture of foam (`ocean::foam`), bent
        // a little by a broad noise so the tile is not seen to repeat; its mip
        // is chosen by how the sea lies across the screen, not by where the foam
        // has been carried to, which jumps as a crest passes.
        let bent = (vec2(tiled(afloat * (1516.0 / TILE), 1516.0), tiled(afloat * (1516.0 / TILE) + vec2(13.1, 7.7), 1516.0)) - 0.5) * 0.5;
        // The picture is laid askew to the shore and pulled about broadly, or
        // its repeats stand in rows along the beach.
        let wide = (vec2(tiled(afloat * (340.0 / TILE) + vec2(3.7, 9.2), 340.0), tiled(afloat * (340.0 / TILE) + vec2(21.4, 5.1), 340.0)) - 0.5) * 2.4;
        let flat = spun(afloat + bent + wide) / FOAM_TILE;
        // The picture read broad and turned, for how thick the foam lies from
        // one stretch of water to the next.
        let stretch = vec2(-flat.y, flat.x) / 3.0 + vec2(0.63, 0.19);
        let patchy = textureSampleGrad(foam_map, foam_sampler, stretch, foam_dx / 3.0, foam_dy / 3.0).r;
        // As much of the picture as there is foam here: a little is clumps, more
        // is lace, a lot is a sheet with pinholes.
        let present = smoothstep(0.0, 0.2, laid);
        // A heavy fall of foam is all but whole and a light one sparse.
        let even = pow(laid, 1.4) * 1.15;
        // Foam ages: left behind by its wave it is drawn out down the beach's
        // fall, in streaks with open water between. The streaks are a noise run
        // together along the way out to sea, taken at four places along it.
        let down = swell.seaward;
        let run = afloat * 1.25;
        let way = mix(down, out_to_sea, shore_w);
        let streak = (tiled(run - way * 1.9, 5120.0) + tiled(run - way * 0.63, 5120.0) + tiled(run + way * 0.63, 5120.0) + tiled(run + way * 1.9, 5120.0)) * 0.25;
        // And on the sand, as the sheet drains, it goes back in lines down the
        // slope.
        let aged = max(smoothstep(0.08, 0.5, swell.age), draining) * (1.0 - smoothstep(0.5, 0.95, laid));
        let drawn = mix(1.0, smoothstep(0.32, 0.62, streak) * 1.45, 0.7 * aged);
        // Even the heaviest fall is not one white: a little thinner in places.
        let weight = clamp(even * drawn * mix(mix(0.45, 1.45, patchy), mix(0.86, 1.1, patchy), smoothstep(0.7, 0.95, laid)) + (here - 0.5) * 0.25, 0.0, 1.0);
        // Newly made where white water is falling now, old where it only lies;
        // where one gives way to the other is ragged, by the picture read broad.
        let new_made = smoothstep(0.35, 0.85, max(amount * clip, surging * shore_w) + (patchy - 0.5) * 0.45 + (here - 0.5) * 0.35);
        // Foam stands on the water: a sheet with a wall at its edge, heaped in
        // mounds. The eye's line is walked down through that height to where it
        // first meets foam or the water, so a heap hides what lies behind it.
        // Never quite whole: the densest foam still has its pinholes.
        let level = 1.0 - min(weight + 0.12 * new_made, 0.93);
        let reach = spun(pbr_input.V.xz) / max(pbr_input.V.y, 0.5) * FOAM_THICK / FOAM_TILE;
        var sunward = vec2(0.3, 0.2);
        if lights.n_directional_lights > 0u {
            let sun = lights.directional_lights[0].direction_to_light;
            sunward = sun.xz / max(sun.y, 0.25);
        }
        var stood = flat;
        var tall = 0.0;
        var shape = vec4(0.0, 0.5, 0.5, 0.0);
        var fall = vec2(0.0);
        // Where the line passes under the foam's top between two steps of
        // the walk, the meeting is placed between them, or the foam is cut
        // in terraces.
        var over = 1.0;
        var last = 1.0;
        for (var i = 0; i < 6; i++) {
            let t = 1.0 - f32(i) / 5.0;
            let h = stands(flat + reach * t, level, foam_dx, foam_dy);
            let gap = t - h;
            if gap <= 0.0 {
                let met = mix(t, last, select(-gap / max(over - gap, 1e-4), 0.0, i == 0));
                stood = flat + reach * met;
                tall = met;
                break;
            }
            over = gap;
            last = t;
        }
        // The picture again finer and turned, for foam newly made, whose
        // bubbles are small and whose holes have not yet opened.
        let sheet = textureSampleGrad(foam_map, foam_sampler, stood, foam_dx, foam_dy);
        let turned = vec2(0.731 * stood.x - 0.682 * stood.y, 0.682 * stood.x + 0.731 * stood.y) / 0.47 + vec2(0.31, 0.77);
        let young = textureSampleGrad(
            foam_map,
            foam_sampler,
            turned,
            vec2(0.731 * foam_dx.x - 0.682 * foam_dx.y, 0.682 * foam_dx.x + 0.731 * foam_dx.y) / 0.47,
            vec2(0.731 * foam_dy.x - 0.682 * foam_dy.y, 0.682 * foam_dy.x + 0.731 * foam_dy.y) / 0.47,
        );
        shape = mix(sheet, young, 0.7 * new_made);
        // What stands between a place and the sun shades it: the water
        // beside a heap lies in its shadow, and foam under a taller heap is
        // greyer.
        let to_sun = spun(sunward) * FOAM_THICK / FOAM_TILE;
        for (var k = 1; k <= 2; k++) {
            let rise = f32(k) * 0.3;
            shade = max(shade, smoothstep(0.0, 0.2, stands(stood + to_sun * rise, level, foam_dx, foam_dy) - tall - rise));
        }
        // And its mounds and its wall lean, and are lit by their lean.
        let step_out = 0.02 / FOAM_TILE;
        fall = vec2(
            stands(stood + vec2(step_out, 0.0), level, foam_dx, foam_dy) - tall,
            stands(stood + vec2(0.0, step_out), level, foam_dx, foam_dy) - tall,
        ) * FOAM_THICK / 0.02;
        fall = fall / max(1.0, length(fall) / 1.5);
        shade *= present * sand_seen;
        // On the draining sheet the foam is going flat: no wall at its edge,
        // and it fades out where the sheet is thinnest.
        let flattened = draining * (1.0 - new_made);
        let film_deep = smoothstep(0.0, 0.07, max(s.x - ground, swell.depth));
        let risen = max(smoothstep(0.0, mix(0.1, 0.55, flattened), tall), smoothstep(0.96 - weight, 1.04 - weight, shape.r) * new_made * 0.85)
            * mix(1.0, mix(0.25, 0.8, film_deep), flattened);
        foam = risen * present * sand_seen;
        body *= 1.0 - 0.28 * shade * (1.0 - foam);
        // How deep the foam is heaped: thin at its edges and round its holes,
        // where the water shows grey-green through it, white where it is piled.
        heaped = smoothstep(0.05, 0.75, max(tall, new_made * 0.8 * risen)) * present * sand_seen;
        let lean = shape.gb * 2.0 - 1.0;
        // Its lean turns the light only a little: foam is bubbles, and light
        // goes through and round them. Turned as a solid's, it was snow.
        let turns = unspun(lean * 0.45 - fall * 0.22);
        n = normalize(n + vec3(turns.x, 0.0, turns.y) * foam);
        // And its shadows on itself are faint, for the same.
        let hollows = mix(mix(0.8, 0.66, new_made), 1.0, shape.a) * (1.0 - 0.1 * shade) * mix(0.93, 1.0, smoothstep(0.1, 0.9, tall));
        // A bore's face overhangs itself and is in its own shade whatever the
        // sun's height, and its lip stands clear and catches the light.
        let rolled = (1.0 - 0.26 * swell.face) * (1.0 + 0.16 * swell.lip);
        froth = min(mix(vec3(0.5, 0.66, 0.66), vec3(0.97, 0.99, 0.99), heaped) * hollows * rolled, vec3(1.0));
    }

    let facing = max(dot(n, pbr_input.V), 0.0);
    let fresnel = 0.02 + 0.98 * pow(1.0 - facing, 5.0);
    // One depth of water for the whole shore: where the surge is running,
    // as deep as it stands over the ground, on the sand and in the shallows
    // alike; elsewhere the sea's own.
    let surge_depth = max(s.x - ground, 0.0) * covered;
    let resting = mix(swell.depth, max(rest - ground, 0.0) * reached, shore_w);
    let depth = max(resting, surge_depth * max(shore_w, on_sand));
    // How much of the water itself is seen: the depth straight down caps
    // the view's path, which counts centimetres as metres at a grazing look.
    // A floor is laid after the cap, so the shallows always show as water,
    // and the surface fades out raggedly over its last fifth of a metre.
    let ragged_depth = max(depth + (here - 0.5) * 0.08, 0.0);
    let water = max(min(1.0 - exp(-thick * 0.35), 1.0 - exp(-depth * 2.0)), 0.55 * smoothstep(0.0, mix(0.05, 0.12, on_sand), ragged_depth));
    // Water a bore has just churned is full of air: pale, milky and not
    // seen through, clearing as the foam it left is spent.
    let churned = max(swell.residue * (1.0 - swell.age) * clip, surging * shore_w) * smoothstep(0.02, 0.2, depth);
    body = mix(body, vec3(0.38, 0.56, 0.54), 0.6 * churned);
    // Under the still sea a few centimetres of water are enough to be seen.
    let shown_water = max(max(water, 0.8 * churned), fresnel) * smoothstep(0.0, mix(0.06, 0.2, on_sand), ragged_depth);
    let alpha = max(shown_water, foam * 0.9 * smoothstep(0.0, 0.015, max(depth, covered * 0.02)));
    // Shallow water is lightly tinted, the same over the shelf as on the
    // sand, so both read as the one sea.
    let thin = 1.0 - smoothstep(0.3, 2.5, depth);
    // A face mirroring the sea rather than the sky shows the sea's blue.
    let mirrored_sea = (1.0 - sees_sky) * fresnel;
    body = mix(body, vec3(0.06, 0.16, 0.22), mirrored_sea);
    pbr_input.material.base_color = vec4(
        mix(mix(body, vec3(0.16, 0.36, 0.34), thin * 0.5), froth, foam * mix(0.45, 0.96, heaped)),
        alpha * sand_seen,
    );
    pbr_input.material.emissive = vec4(glow * (1.0 - fresnel) * (1.0 - foam), 1.0);
    // The slopes too fine to draw are the microfacets': a Beckmann lobe of
    // their variance, taken as GGX of the same width, over calm water's.
    let calm = 0.05 * 0.05;
    let spread = sqrt(sqrt(calm * calm + swell.hidden_slopes));
    pbr_input.material.perceptual_roughness = mix(spread, 0.5, foam);
    n = normalize(mix(n, vec3(0.0, 1.0, 0.0), aslant * mix(0.4, 0.62, lost) * (1.0 - foam)));
    pbr_input.N = n;
    // Foam is bubbles, lit from all round.
    pbr_input.diffuse_occlusion *= 1.0 + 0.9 * foam;
    let level = 0.02 + 0.98 * pow(1.0 - max(toward.y, 0.0), 5.0);
    pbr_input.specular_occlusion *= sees_sky * mix(1.0, clamp(level / fresnel, 1.0, 2.0), aslant);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = vec4(through_air(out.color.rgb, p), out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}

@if(ATMOSPHERE)
fn air_transmittance(r: f32, mu: f32) -> vec3<f32> {
    let uv = transmittance_lut_r_mu_to_uv(atmosphere, r, mu);
    return textureSampleLevel(atmosphere_transmittance_texture, atmosphere_transmittance_sampler, uv, 0.0).rgb;
}

const AIR_STEPS: u32 = 8u;
const AIR_RISE: f32 = 500.0;

// The air's extinction per metre at radius `r`, from the depth of the way
// straight up there and `AIR_RISE` higher, as one exponential layer: rays
// straight up never underflow the half-float table as grazing ones do.
@if(ATMOSPHERE)
fn air_extinction(r: f32) -> vec3<f32> {
    let here = max(-log(max(air_transmittance(r, 1.0), vec3(1e-20))), vec3(0.0));
    let above = max(-log(max(air_transmittance(r + AIR_RISE, 1.0), vec3(1e-20))), vec3(1e-7));
    return here * log(max(here / above, vec3(1.0))) / AIR_RISE;
}

// The air between the eye and `p`, as the atmosphere lays it over the ground
// before the sea is drawn: what it takes out is made up by the horizon's sky.
// The sky's map along the view itself holds the planet's lit ground.
fn through_air(lit: vec3<f32>, p: vec3<f32>) -> vec3<f32> {
    var seen = lit;
@if(ATMOSPHERE && ENVIRONMENT_MAP) {
    let eye = (atmosphere.world_to_atmosphere * vec4(view.world_position, 1.0)).xyz;
    let at = (atmosphere.world_to_atmosphere * vec4(p, 1.0)).xyz;
    let ground = atmosphere.inner_radius + 0.01;
    let stride = (at - eye) / f32(AIR_STEPS);
    var depth = vec3(0.0);
    for (var i = 0u; i < AIR_STEPS; i++) {
        depth += air_extinction(max(length(eye + stride * (f32(i) + 0.5)), ground));
    }
    let through = exp(-depth * length(stride));
    // A degree over the horizon, a texel or so of the map clear of the ground.
    let level = p.xz - view.world_position.xz;
    var toward = quat_rotate(light_probes.view_rotation, normalize(vec3(level.x, 0.018 * length(level) + 1e-4, level.y)));
    toward.z = -toward.z;
    var scattered = vec3(0.0);
@if(MULTIPLE_LIGHT_PROBES_IN_ARRAY) {
    if light_probes.view_cubemap_index >= 0 {
        scattered = textureSampleLevel(specular_environment_maps[light_probes.view_cubemap_index], environment_map_sampler, toward, 0.0).rgb;
    }
}
@if(!MULTIPLE_LIGHT_PROBES_IN_ARRAY) {
    scattered = textureSampleLevel(specular_environment_map, environment_map_sampler, toward, 0.0).rgb;
}
    seen = lit * through + scattered * (1.0 - through) * view.exposure;
}
    return seen;
}
