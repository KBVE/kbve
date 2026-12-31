//! The sea's waves, defined once: the shader is handed this table, and the
//! same sums are taken here for whatever floats, swims or splashes, so a
//! crate rides exactly the swell that is drawn.

use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

use bevy::math::{DVec2, Vec2, Vec3, Vec4};

use crate::world::terrain::shore::{self, OPEN, Shore};

pub const GRAVITY: f32 = 9.81;
/// Waves in the open-sea sum; the shader's uniform array is this long.
pub const COUNT: usize = 48;
/// The sea the spectrum is scaled to: its significant wave height (the mean
/// of the highest third, crest to trough), and the wavelength its energy
/// peaks at.
const SIGNIFICANT: f32 = 1.2;
const PEAK: f32 = 35.0;
/// The shortest and longest waves summed, m.
const SHORTEST: f32 = 0.6;
const LONGEST: f32 = 80.0;

/// The open sea as `COUNT` waves drawn from a measured ocean spectrum
/// (JONSWAP, Hasselmann et al. 1973), each `[heading off the swell's own,
/// wavelength m, steepness k·a, phase]`. Nine hand-picked waves read as
/// rounded humps on a pool, all their crests lining up at the origin; here
/// each wavelength carries the energy the spectrum gives it, the long ones
/// near the swell's heading and the short ones fanning wide as wind chop
/// does, each at a phase of its own.
pub fn shape() -> &'static [[f32; 4]; COUNT] {
    static SHAPE: OnceLock<[[f32; 4]; COUNT]> = OnceLock::new();
    SHAPE.get_or_init(|| {
        let omega = |length: f32| (GRAVITY * TAU / length).sqrt();
        let peak = omega(PEAK);
        let jonswap = |w: f32| {
            let sigma = if w <= peak { 0.07 } else { 0.09 };
            let r = (-(w - peak).powi(2) / (2.0 * sigma * sigma * peak * peak)).exp();
            w.powi(-5) * (-1.25 * (peak / w).powi(4)).exp() * 3.3f32.powf(r)
        };
        // A fixed scatter, so the sea is the same sea each run.
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut draw = || {
            seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
        };
        let lengths: Vec<f32> = (0..COUNT)
            .map(|i| LONGEST * (SHORTEST / LONGEST).powf(i as f32 / (COUNT - 1) as f32))
            .collect();
        let mut table = [[0.0; 4]; COUNT];
        let mut energy = 0.0;
        for (i, &length) in lengths.iter().enumerate() {
            let w = omega(length);
            let below = omega(lengths[i.saturating_sub(1)]);
            let above = omega(lengths[(i + 1).min(COUNT - 1)]);
            let band = (above - below).abs() * 0.5;
            let amplitude = (2.0 * jonswap(w) * band).sqrt();
            energy += amplitude * amplitude / 2.0;
            // Directions spread with frequency: a triangle about the swell's
            // heading, narrow for the long waves and wide for the chop.
            let fan = 0.35 + 1.0 * (i as f32 / (COUNT - 1) as f32);
            let turn = fan * (draw() - draw());
            table[i] = [turn, length, amplitude, TAU * draw()];
        }
        // Scaled to the significant height asked for: 4·√(Σa²/2).
        let scale = SIGNIFICANT / (4.0 * energy.sqrt());
        for wave in &mut table {
            let k = TAU / wave[1];
            wave[2] *= scale * k;
        }
        table
    })
}
/// The swell runs in from the open sea in the east toward the land.
pub const HEADING: f32 = PI + 0.14;

/// The lag along the coast, radians a metre, of a swell that comes from one
/// side rather than square on, as `ocean.wesl`'s `ASLANT`: what the shore's
/// waves keep of the open swell's heading.
pub const ASLANT: f32 = 0.016;
/// The shore swell's amplitude where it starts to feel the bottom, and the
/// depth it starts to at.
pub const SHORE_SWELL: f32 = 0.55;
pub const SHORE_FEELS: f32 = 8.0;
/// Where a breaking wave gives up: a crest stands no taller than this share
/// of the water under it (McCowan's 0.78 for the whole height, crest to
/// trough, so half that for the amplitude).
pub const BREAKS: f32 = 0.39;

/// How far the waves' sideways pull is let sharpen their crests: their
/// steepnesses, summed, past one fold a crest through itself into a loop, so
/// the sideways part alone is scaled to stay under; each wave keeps the full
/// height the spectrum gives it.
pub fn chop() -> f32 {
    static CHOP: OnceLock<f32> = OnceLock::new();
    *CHOP.get_or_init(|| (0.85 / steepness()).min(1.0))
}

/// The waves' steepnesses summed.
pub fn steepness() -> f32 {
    shape().iter().map(|w| w[2]).sum()
}

/// The waves' slopes' variance, summed: where they are too fine to draw it is
/// the far sea's roughness (Bruneton, Neyret and Holzschuch 2010).
pub fn slope_variance() -> f32 {
    shape().iter().map(|w| w[2] * w[2] / 2.0).sum()
}

/// The table as the shader takes it.
pub fn uniforms() -> ([Vec4; COUNT], Vec4) {
    (
        shape().map(Vec4::from_array),
        Vec4::new(SHORE_SWELL, SHORE_FEELS, BREAKS, HEADING),
    )
}

/// What the shader would otherwise work out for each wave at every pixel
/// and never differently: the way it heads (x and z), its wavenumber, and
/// the rate its phase turns at. Found there, it was two turns of an angle, a
/// division and a root for each of forty-eight waves, at every pixel of sea.
pub fn rates() -> [Vec4; COUNT] {
    shape().map(|w| {
        let d = Vec2::from_angle(HEADING + w[0]);
        let k = TAU / w[1];
        Vec4::new(d.x, d.y, k, k * (9.81 / k).sqrt())
    })
}

fn turning() -> &'static [Vec4; COUNT] {
    static RATES: OnceLock<[Vec4; COUNT]> = OnceLock::new();
    RATES.get_or_init(rates)
}

/// The sea at a point of the still surface: where that point has moved to,
/// the surface's normal there and how fast it is moving.
#[derive(Clone, Copy, Debug)]
pub struct Sea {
    pub offset: Vec3,
    pub normal: Vec3,
    pub velocity: Vec3,
    pub depth: f32,
    /// How much of a bore of white water is passing, nought to one.
    pub surf: f32,
}

/// Metres off the shore within which its own swell stands, and from which it
/// gives way to the open sea's: past it a window moved could change which
/// shore a wave is coming in to.
const SHOREWARD: [f32; 2] = [90.0, 150.0];

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Sets of larger shore waves among smaller, not all along the coast at
/// once: a sum of sines both sides take alike, where a hashed noise came
/// out differently on the GPU and here.
pub fn sets(f: f32, p: Vec2) -> f32 {
    0.55 + 0.45 * (0.2 * f + 0.021 * p.x + 0.017 * p.y).sin()
}

/// The shore's clock at `p`, uneven in time and along the coast, as
/// `ocean.wesl`'s `clock`.
pub fn clock(p: Vec2, t: f32) -> f32 {
    shore::OMEGA * t
        + 0.8 * (0.23 * t).sin()
        + 0.5 * (0.091 * t + 1.0).sin()
        + 0.6 * (0.05 * p.y + 0.031 * p.x + 1.7).sin()
        + 0.35 * (0.117 * p.y - 0.043 * p.x).sin()
        + ASLANT * p.y
}

/// A wave's height along its crest, in peaks that run along it as it comes
/// in, as `ocean.wesl`'s `peaks`.
pub fn peaks(p: Vec2, phase: f32, f: f32) -> f32 {
    let wander = 0.4 * (0.9 * phase).sin();
    let hump = 0.5 + 0.5 * (0.13 * p.y + 0.05 * p.x + 0.12 * f + 1.1 + wander).sin();
    0.25 + 1.2
        * hump
        * hump
        * (3.0 - 2.0 * hump)
        * (1.0 + 0.2 * (0.31 * p.y - 0.11 * p.x - 0.3 * f - wander).sin())
}

/// What the shore's own swell adds at a point of the sea.
struct Shoreward {
    offset: Vec3,
    velocity: Vec3,
    along_x: Vec3,
    along_z: Vec3,
    surf: f32,
}

/// The shore swell at `p` from the shore's origin, where the seabed there is
/// `here` and the water `depth` deep, as `ocean.wesl`'s `swell` draws it; none on land or where
/// the bed is level.
fn shoreward(shore: &Shore, here: Vec4, depth: f32, p: Vec2, t: f32) -> Option<Shoreward> {
    if depth <= 0.0 || here.y >= SHOREWARD[1] {
        return None;
    }
    let e = Vec2::X;
    let g = Vec2::new(
        shore.sample(p + e).z - shore.sample(p - e).z,
        shore.sample(p + e.perp()).z - shore.sample(p - e.perp()).z,
    ) * 0.5;
    let k = g.length();
    if k <= 1e-3 {
        return None;
    }
    let d = -g / k;
    let f = -(here.z + clock(p, t));
    let rises = smoothstep(0.0, 0.3, depth);
    // Breaking is judged by the wave as it has grown, `rises` only
    // flattening the drawn surface, and varied along the crest; as
    // `ocean.wesl`'s `swell`.
    let grown = SHORE_SWELL
        * (SHORE_FEELS / depth.max(0.2)).powf(0.25)
        * sets(f, p)
        * peaks(p, here.z, f)
        * (1.0 - smoothstep(SHOREWARD[0], SHOREWARD[1], here.y));
    let mut a = grown * rises;
    let most = BREAKS * depth;
    let over = grown / most.max(1e-3)
        * (1.0 + 0.16 * (0.37 * p.y + 0.13 * p.x + 1.3).sin() * (0.11 * p.y - 0.07 * p.x).sin());
    let breaking = smoothstep(0.6, 0.95, over) * rises;
    // The bore's white water, heaviest as its crest passes: as
    // `ocean.wesl`'s `bore`, without the lace ahead of it.
    let inshore = 1.0 - smoothstep(0.6, 1.0, depth / SHORE_FEELS);
    let broken = smoothstep(0.55, 1.9, over) * inshore;
    let since = ((std::f32::consts::FRAC_PI_2 - f) / TAU).rem_euclid(1.0);
    let surf = smoothstep(0.4, 1.0, broken) * (-3.2 * since).exp();
    a = a.min(most);
    // Peaked at the crest, flat in the trough and leaning forward as it
    // nears breaking, its water sliding to and fro in flat orbits: as
    // `ocean.wesl`'s `swell`, which says why.
    let shallow = (1.0 - smoothstep(0.3, 1.0, k * depth)) * rises;
    let peaked = 1.0 + 1.3 * shallow;
    let skew = (0.25 * shallow + 0.4 * breaking).min(0.6);
    let phi = f - std::f32::consts::FRAC_PI_2;
    let quickens = 1.0 + skew * phi.sin();
    let theta = phi + skew * (1.0 - phi.cos());
    let high = (0.5 + 0.5 * theta.cos()).max(1e-4);
    let mean = 0.5 / (1.0 + 0.33 * (peaked - 1.0));
    let lift = 2.0 * a * (high.powf(peaked) - mean);
    let lift_on = -a * peaked * high.powf(peaked - 1.0) * theta.sin() * quickens;
    let reach =
        (a * (1.0 + 1.5 * breaking) / (k * depth).tanh().max(0.25)).min(0.5 / (k * (1.0 + skew)));
    let slide = -reach * theta.sin();
    let slide_on = -reach * theta.cos() * quickens;
    Some(Shoreward {
        offset: Vec3::new(d.x * slide, lift, d.y * slide),
        // The turn falls at ω a second.
        velocity: Vec3::new(d.x * slide_on, lift_on, d.y * slide_on) * -shore::OMEGA,
        along_x: Vec3::new(
            d.x * d.x * k * slide_on,
            d.x * k * lift_on,
            d.x * d.y * k * slide_on,
        ),
        along_z: Vec3::new(
            d.x * d.y * k * slide_on,
            d.y * k * lift_on,
            d.y * d.y * k * slide_on,
        ),
        surf,
    })
}

/// The phase each wave stands at where the world's origin is on the
/// patterns, in f64 so the open sea is the same sea however far the world
/// has moved; what `ocean.wesl` reads as each wave's phase.
pub fn phases(origin: DVec2) -> [f32; COUNT] {
    let mut out = [0.0; COUNT];
    for (n, (w, rate)) in shape().iter().zip(turning()).enumerate() {
        let along = rate.z as f64 * (rate.x as f64 * origin.x + rate.y as f64 * origin.y);
        out[n] = (w[3] as f64 + along).rem_euclid(std::f64::consts::TAU) as f32;
    }
    out
}

/// How the sea is read in the world as it is laid now: each open wave's
/// phase, and where its origin lies on the patterns, which the shore is read
/// on.
#[derive(Clone, Copy)]
pub(super) struct Afloat {
    phases: [f32; COUNT],
    origin: DVec2,
    sea: bool,
}

impl Afloat {
    pub(super) fn now() -> Self {
        static HELD: std::sync::RwLock<Option<(DVec2, [f32; COUNT])>> =
            std::sync::RwLock::new(None);
        let globe = crate::world::planet::now();
        let origin = globe.pattern_origin();
        let held = *HELD.read().unwrap_or_else(|e| e.into_inner());
        let phases = match held {
            Some((at, phases)) if at == origin => phases,
            _ => {
                let phases = phases(origin);
                *HELD.write().unwrap_or_else(|e| e.into_inner()) = Some((origin, phases));
                phases
            }
        };
        Self {
            phases,
            origin,
            sea: globe.land.sea,
        }
    }

    /// The seabed field under `p` in the world.
    pub(super) fn bed(&self, shore: &Shore, p: Vec2) -> Vec4 {
        match self.sea {
            true => shore.sample(self.on(shore, p)),
            false => OPEN,
        }
    }

    fn on(&self, shore: &Shore, p: Vec2) -> Vec2 {
        p + shore.origin(self.origin)
    }
}

/// The seabed field under a place in the world, as the sea reads it.
pub fn bed(shore: &Shore, p: Vec2) -> Vec4 {
    Afloat::now().bed(shore, p)
}

/// How deep the water at `p` is and how much of a bore is passing, as
/// [`sea`] has them, without the open waves they do not depend on.
pub fn surf(shore: &Shore, p: Vec2, t: f32) -> (f32, f32) {
    let afloat = Afloat::now();
    let here = afloat.bed(shore, p);
    let depth = (-here.x).max(0.0);
    let surf = shoreward(shore, here, depth, afloat.on(shore, p), t).map_or(0.0, |s| s.surf);
    (depth, surf)
}

/// The sea at `p` on the still surface at time `t`, as `ocean.wesl`'s
/// `swell` draws it (with nothing faded for distance or pixel size).
pub fn sea(shore: &Shore, p: Vec2, t: f32) -> Sea {
    sea_at(shore, Afloat::now(), p, t)
}

fn sea_at(shore: &Shore, afloat: Afloat, p: Vec2, t: f32) -> Sea {
    let here = afloat.bed(shore, p);
    let depth = (-here.x).max(0.0);
    let mut offset = Vec3::ZERO;
    let mut velocity = Vec3::ZERO;
    let mut along_x = Vec3::X;
    let mut along_z = Vec3::Z;
    let mut surf = 0.0;
    let chop = chop();
    for ((&[_, length, steep, _], rate), phase) in shape().iter().zip(turning()).zip(afloat.phases)
    {
        let (d, k, omega) = (Vec2::new(rate.x, rate.y), rate.z, rate.w);
        let s = steep * smoothstep(0.05 * length, 0.5 * length, depth);
        let a = s / k;
        let f = k * d.dot(p) - omega * t + phase;
        let (n, c) = f.sin_cos();
        let (h, hs) = (a * chop, s * chop);
        offset += Vec3::new(d.x * h * c, a * n, d.y * h * c);
        velocity += Vec3::new(d.x * h * n, -a * c, d.y * h * n) * omega;
        along_x += Vec3::new(-d.x * d.x * hs * n, d.x * s * c, -d.x * d.y * hs * n);
        along_z += Vec3::new(-d.x * d.y * hs * n, d.y * s * c, -d.y * d.y * hs * n);
    }
    if let Some(shoreward) = shoreward(shore, here, depth, afloat.on(shore, p), t) {
        offset += shoreward.offset;
        velocity += shoreward.velocity;
        along_x += shoreward.along_x;
        along_z += shoreward.along_z;
        surf = shoreward.surf;
    }
    Sea {
        offset,
        normal: along_z.cross(along_x).normalize(),
        velocity,
        depth,
        surf,
    }
}

/// The sea's surface over `p`: the waves carry the surface sideways as well
/// as up, so the point of the still sea that ends up over `p` is found by
/// stepping back by its own sideways drift a few times.
pub fn surface(shore: &Shore, p: Vec2, t: f32) -> (f32, Sea) {
    let afloat = Afloat::now();
    let mut from = p;
    let mut at = sea_at(shore, afloat, from, t);
    for _ in 0..3 {
        from = p - Vec2::new(at.offset.x, at.offset.z);
        at = sea_at(shore, afloat, from, t);
    }
    (crate::world::terrain::SEA + at.offset.y, at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sea_is_as_rough_as_cox_and_munk_measured_a_light_breeze() {
        let wind = |v: f32| 0.003 + 0.00512 * v;
        let rough = slope_variance();
        assert!(rough > wind(1.0) && rough < wind(6.0), "{rough}");
    }

    #[test]
    fn the_open_sea_is_the_same_sea_however_the_world_is_laid() {
        let shore = Shore::measure();
        let from = crate::world::planet::Globe::starter().shifted(Vec2::new(30_016.0, -9_984.0));
        let (shifted, relaid) = (
            from.shifted(Vec2::new(4_096.0, 1_280.0)),
            from.laid_under(Vec3::new(500.0, 0.0, 200.0)),
        );
        let at = Vec3::new(37.0, 0.0, -12.0);
        crate::world::planet::publish(from);
        let was = sea(&shore, Vec2::new(at.x, at.z), 3.25);
        for to in [shifted, relaid] {
            let there = crate::world::anchor::Rebased { from, to }.place(at);
            crate::world::planet::publish(to);
            let now = sea(&shore, Vec2::new(there.x, there.z), 3.25);
            assert!(
                was.offset.distance(now.offset) < 2e-3,
                "{:?} {:?}",
                was.offset,
                now.offset
            );
        }
        crate::world::planet::publish(crate::world::planet::Globe::starter());
    }

    /// Each noise drawn on the world whose lattice is wrapped is wrapped on
    /// a whole number of its cells across `planet::TILE`, and each sine laid
    /// on it turns a whole number of times: or the world's origin, told
    /// within TILE, would make it jump.
    #[test]
    fn the_shaders_patterns_repeat_on_the_tile() {
        for (name, text) in [
            ("ocean.wesl", include_str!("ocean.wesl")),
            ("terrain.wesl", include_str!("../terrain/terrain.wesl")),
            ("surface.wesl", include_str!("../surface/surface.wesl")),
        ] {
            let mut rest = text;
            while let Some(at) = rest.find("tiled(") {
                rest = &rest[at + 6..];
                let call = &rest[..rest.find(';').unwrap_or(rest.len()).min(160)];
                if let (Some(a), Some(m)) = (call.find("* ("), call.find(" / TILE),")) {
                    let scale: f64 = call[a + 3..m].trim().parse().unwrap();
                    let cells: f64 = call[m + 9..]
                        .trim_start()
                        .split(')')
                        .next()
                        .unwrap()
                        .trim()
                        .parse()
                        .unwrap();
                    assert_eq!(scale % cells, 0.0, "{name}: {call}");
                }
            }
            for line in text.lines().filter(|l| l.contains("(TAU / TILE)")) {
                let inside = line
                    .split("vec2(")
                    .nth(1)
                    .unwrap()
                    .split(')')
                    .next()
                    .unwrap();
                for n in inside.split(',') {
                    let n: f64 = n.trim().parse().unwrap();
                    assert_eq!(n.fract(), 0.0, "{name}: {line}");
                }
            }
        }
    }

    /// A wave drawn at `keep` of its height keeps `keep²` of its slopes' variance.
    #[test]
    fn the_drawn_waves_keep_the_square_of_their_slopes_variance() {
        let line = include_str!("ocean.wesl")
            .lines()
            .find(|l| l.contains("kept_slopes +="))
            .unwrap();
        assert_eq!(line.matches("keep").count(), 2, "{line}");
    }

    /// The horizon's direction has height even with no level distance, so a
    /// sea straight below the eye does not normalize zero.
    #[test]
    fn the_horizon_lookup_is_never_zero() {
        let line = include_str!("ocean.wesl")
            .lines()
            .find(|l| l.contains("normalize(vec3(level.x"))
            .unwrap();
        let up = line
            .split("level.x,")
            .nth(1)
            .unwrap()
            .split(',')
            .next()
            .unwrap();
        assert!(up.contains("length(level) +"), "{line}");
    }

    fn shader_const(name: &str) -> f32 {
        let line = include_str!("ocean.wesl")
            .lines()
            .find(|l| l.starts_with(&format!("const {name}:")))
            .unwrap();
        let value = line.split('=').nth(1).unwrap().trim().trim_end_matches(';');
        value.trim_end_matches('u').parse().unwrap()
    }

    fn half(x: f32) -> f32 {
        let tiny = 2f32.powi(-24);
        if x < 2f32.powi(-14) {
            return (x / tiny).round() * tiny;
        }
        f32::from_bits((x.to_bits() + 0x1000) & !0x1fff)
    }

    /// `ocean.wesl`'s `through_air` over a half-float table of an air that
    /// thins as `exp(-h / 1200)`: rain's 1.4e-4 per metre at the sea.
    #[test]
    fn a_kilometre_of_rain_at_the_sea_lets_most_light_through() {
        let (steps, rise) = (shader_const("AIR_STEPS"), shader_const("AIR_RISE"));
        let (sea, scale) = (1.4e-4f32, 1200.0f32);
        let up = |h: f32| half((-(sea * scale) * (-h.max(0.0) / scale).exp()).exp());
        let extinction = |h: f32| {
            let here = (-up(h).ln()).max(0.0);
            let above = (-up(h + rise).ln()).max(1e-7);
            here * (here / above).max(1.0).ln() / rise
        };
        let (eye, far) = (2.0f32, 1000.0f32);
        let stride = far / steps;
        let depth: f32 = (0..steps as u32)
            .map(|i| extinction(eye * (1.0 - (i as f32 + 0.5) / steps)))
            .sum::<f32>()
            * stride;
        let through = (-depth).exp();
        let truth = (-sea * far).exp();
        assert!((through - truth).abs() < 0.02, "{through} vs {truth}");
    }

    #[test]
    fn crests_never_fold() {
        assert!(shape().iter().map(|w| w[2]).sum::<f32>() * chop() < 1.0);
    }

    #[test]
    fn the_spectrum_makes_the_sea_asked_for() {
        let energy: f32 = shape()
            .iter()
            .map(|w| {
                let a = w[2] / (TAU / w[1]);
                a * a / 2.0
            })
            .sum();
        assert!((4.0 * energy.sqrt() - SIGNIFICANT).abs() < 1e-3);
        // Its energy is in the waves near the peak, not the chop.
        let biggest = shape()
            .iter()
            .max_by(|a, b| (a[2] / a[1].recip()).total_cmp(&(b[2] / b[1].recip())))
            .unwrap();
        assert!(biggest[1] > 15.0 && biggest[1] < 60.0, "{}", biggest[1]);
    }

    #[test]
    fn the_surface_found_is_over_the_point() {
        let shore = Shore::measure();
        for (x, z, t) in [(200.0, 10.0, 3.0), (150.0, -40.0, 7.5), (240.0, 60.0, 0.4)] {
            let p = Vec2::new(x, z);
            let (_, at) = surface(&shore, p, t);
            let back = p - Vec2::new(at.offset.x, at.offset.z);
            let moved = back + Vec2::new(at.offset.x, at.offset.z);
            assert!(moved.distance(p) < 1e-4);
            // and the still point it came from does drift onto p.
            let from = sea(&shore, back, t);
            let landed = back + Vec2::new(from.offset.x, from.offset.z);
            assert!(landed.distance(p) < 0.05, "{landed} vs {p}");
        }
    }

    #[test]
    fn the_surf_alone_is_the_seas() {
        let shore = Shore::measure();
        for i in 0..400 {
            let p = Vec2::new(150.0 + (i % 40) as f32 * 2.5, (i % 97) as f32 - 48.0);
            let t = i as f32 * 0.37;
            let whole = sea(&shore, p, t);
            assert_eq!(surf(&shore, p, t), (whole.depth, whole.surf));
        }
    }

    #[test]
    fn land_is_still() {
        let shore = Shore::measure();
        let at = sea(&shore, Vec2::ZERO, 5.0);
        assert_eq!(at.depth, 0.0);
        assert!(at.offset.y.abs() < 1e-6);
    }
}
