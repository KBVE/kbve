//! Where the land meets the sea, measured in two windows that keep about the
//! eye: the seabed's height, how far each point lies from the shoreline, and
//! the phase a wave coming in to that shore has reached there.
//!
//! Distance and phase are both arrival times of a front spreading from the
//! shoreline, solved by fast sweeping (Zhao 2005): distance at unit speed, the
//! phase at the local wavenumber, so the phase field's gradient is the wave's
//! heading and wavenumber at every point and waves bend round headlands into
//! bays, slowing and bunching as the water shoals, as a swell does.
//!
//! The windows lie on the patterns' plane (`Globe::pattern_origin`), which
//! keeps its place however the world is laid, so a window moved or a world
//! shifted leaves every wave where it was.

use std::sync::Arc;

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::math::DVec2;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::{EDGE, Ground, SEA, height_at, shelved, smoothstep};
use crate::actors::camera::Eye;
use crate::base::Offload;
use crate::world::planet::Globe;

/// Samples a side of a window, and metres between them: the near window as
/// wide as the island, the far one four times that.
pub const SIDE: usize = 2 * EDGE as usize + 1;
const NEAR: f32 = 1.0;
const FAR: f32 = 4.0;
/// Metres the eye goes from a window's middle before it is measured again:
/// well short of where the sea's shader leaves off reading it.
const NEAR_MOVED: f32 = 48.0;
const FAR_MOVED: f32 = 256.0;
/// Metres up past which the near window is too far below to be read, and past
/// which neither is.
const NEAR_SEEN: f32 = 160.0;
const FAR_SEEN: f32 = 1_500.0;
/// Metres from the windows' own origin past which it is put under the eye:
/// each move of it is another time for every wave.
const BASE_REACH: f64 = 30_000.0;
/// The period of the waves that come in to the shore, and their angular
/// frequency: a six-second swell, as a coast in light weather has.
pub const PERIOD: f32 = 6.0;
pub const OMEGA: f32 = std::f32::consts::TAU / PERIOD;
const GRAVITY: f32 = 9.81;
/// The furthest a shoreline is told, and what lies past the windows: the open
/// sea, as `ocean.wesl`'s `OPEN`.
const OFFING: f32 = 1_000.0;
pub const OPEN: Vec4 = Vec4::new(-60.0, OFFING, 0.0, 0.0);

/// The far window's first picture.
pub const SEABED: Handle<Image> = uuid_handle!("9b3e1f70-5c2a-4d86-a1e4-0f7c62b8d953");

/// Where the far window about `middle` lies, for a shader (`Window::field`).
pub fn field(middle: Vec2) -> Vec4 {
    field_of(middle, FAR)
}

fn field_of(middle: Vec2, spacing: f32) -> Vec4 {
    // The shaders read a texel's middle half a metre on from its sample.
    let corner = middle - Vec2::splat(EDGE * spacing + (spacing - 1.0) * 0.5);
    Vec4::new(corner.x, corner.y, SIDE as f32 * spacing, OMEGA)
}

/// The coast about the eye, for whatever needs the sea's waves on the CPU:
/// what floats, swims or splashes.
#[derive(Resource, Clone)]
pub struct Shore {
    /// Where on the patterns' plane the windows' own origin lies.
    base: DVec2,
    /// The world they were measured in: laid again, or on another planet, its
    /// ground is elsewhere on the plane.
    lays: u32,
    body: usize,
    near: Arc<Window>,
    far: Arc<Window>,
}

/// A square of coast, measured.
struct Window {
    spacing: f32,
    middle: Vec2,
    height: Vec<f32>,
    distance: Vec<f32>,
    phase: Vec<f32>,
}

impl Window {
    /// The window about `at`, its samples on whole steps so that they fall on
    /// those of `was`, whose heights it takes where the two overlap. `rim` is
    /// a wider one, which knows of the shores past this one's edge.
    fn around(
        spacing: f32,
        at: Vec2,
        ground: impl Fn(Vec2) -> f32,
        was: Option<&Window>,
        rim: Option<&Window>,
    ) -> Self {
        let middle = (at / spacing).round() * spacing;
        let n = SIDE;
        let corner = middle - Vec2::splat(EDGE * spacing);
        let at = |i: usize, j: usize| corner + Vec2::new(i as f32, j as f32) * spacing;
        let overlap = was
            .filter(|was| was.spacing == spacing)
            .map(|was| (was, ((corner - was.corner()) / spacing).round().as_ivec2()));
        let mut height = vec![0.0; n * n];
        for j in 0..n {
            for i in 0..n {
                let held = overlap.and_then(|(was, by)| {
                    let (i, j) = (i as i32 + by.x, j as i32 + by.y);
                    let on = 0..n as i32;
                    (on.contains(&i) && on.contains(&j))
                        .then(|| was.height[j as usize * n + i as usize])
                });
                height[j * n + i] = held.unwrap_or_else(|| ground(at(i, j)));
            }
        }
        // The shoreline lies between samples of opposite sign; each sample
        // next to it starts at its own distance from the crossing, found from
        // how steeply the ground runs through it.
        let mut distance = vec![f32::INFINITY; n * n];
        for j in 0..n {
            for i in 0..n {
                let h = height[j * n + i];
                let mut steepest: f32 = 0.0;
                let mut crossed = false;
                for (di, dj) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let (x, z) = (i as i32 + di, j as i32 + dj);
                    if x < 0 || z < 0 || x >= n as i32 || z >= n as i32 {
                        continue;
                    }
                    let other = height[z as usize * n + x as usize];
                    if (other > 0.0) != (h > 0.0) {
                        crossed = true;
                        steepest = steepest.max((other - h).abs() / spacing);
                    }
                }
                if crossed {
                    distance[j * n + i] = (h.abs() / steepest.max(1e-3)).min(spacing);
                }
            }
        }
        // The phase is only carried through water; on land it stays at the
        // shore's, nought.
        let slowness: Vec<f32> = height.iter().map(|h| wavenumber(-h)).collect();
        let mut phase: Vec<f32> = (0..n * n)
            .map(|k| match height[k] <= 0.0 {
                true => distance[k] * slowness[k],
                false => f32::INFINITY,
            })
            .collect();
        if let Some(rim) = rim {
            let last = n - 1;
            for (i, j) in (0..n).flat_map(|k| [(k, 0), (k, last), (0, k), (last, k)]) {
                let k = j * n + i;
                let there = rim.at(at(i, j));
                if there.y.abs() >= OFFING || (there.y > 0.0) != (height[k] <= 0.0) {
                    continue;
                }
                distance[k] = distance[k].min(there.y.abs());
                if height[k] <= 0.0 {
                    phase[k] = phase[k].min(there.z);
                }
            }
        }
        sweep(&mut distance, spacing, |_| 1.0, |_| true);
        for (d, h) in distance.iter_mut().zip(&height) {
            *d = d.min(OFFING);
            if *h > 0.0 {
                *d = -*d;
            }
        }
        sweep(&mut phase, spacing, |k| slowness[k], |k| height[k] <= 0.0);
        // The phase is smoothed over the water before it is used. Each sample
        // by the shoreline starts from its own guess at how far off the
        // crossing lies, and those guesses do not agree from one row to the
        // next: the field came out ridged in lines running out to sea, a
        // wave's foam was cut across by slits where a ridge threw its timing
        // off, and its white water stood up in teeth along them.
        for _ in 0..6 {
            let before = phase.clone();
            for j in 1..n - 1 {
                for i in 1..n - 1 {
                    let k = j * n + i;
                    if !before[k].is_finite() {
                        continue;
                    }
                    let (mut sum, mut weight) = (0.0, 0.0);
                    for (dj, row) in [[1.0, 2.0, 1.0], [2.0, 4.0, 2.0], [1.0, 2.0, 1.0]]
                        .iter()
                        .enumerate()
                    {
                        for (di, w) in row.iter().enumerate() {
                            let near = before[(j + dj - 1) * n + i + di - 1];
                            if near.is_finite() {
                                sum += near * w;
                                weight += w;
                            }
                        }
                    }
                    phase[k] = sum / weight;
                }
            }
        }
        for p in &mut phase {
            if !p.is_finite() {
                *p = 0.0;
            }
        }
        Self {
            spacing,
            middle,
            height,
            distance,
            phase,
        }
    }

    fn corner(&self) -> Vec2 {
        self.middle - Vec2::splat(EDGE * self.spacing)
    }

    /// Where it lies, for a shader: its first sample's x and z, its side in
    /// metres a texel each, and the shore swell's angular frequency.
    fn field(&self) -> Vec4 {
        field_of(self.middle, self.spacing)
    }

    /// How much of its half side lies between its middle and `p`.
    fn out(&self, p: Vec2) -> f32 {
        (p - self.middle).abs().max_element() / (EDGE * self.spacing)
    }

    /// Seabed height, distance and phase at `p`, between samples as its
    /// picture filters them.
    fn at(&self, p: Vec2) -> Vec4 {
        let f =
            ((p - self.corner()) / self.spacing).clamp(Vec2::ZERO, Vec2::splat((SIDE - 1) as f32));
        let (fx, fz) = (f.x, f.y);
        let (i, j) = ((fx as usize).min(SIDE - 2), (fz as usize).min(SIDE - 2));
        let (tx, tz) = (fx - i as f32, fz - j as f32);
        let at = |i: usize, j: usize| {
            let k = j * SIDE + i;
            Vec4::new(self.height[k], self.distance[k], self.phase[k], 0.0)
        };
        let a = at(i, j).lerp(at(i + 1, j), tx);
        let b = at(i, j + 1).lerp(at(i + 1, j + 1), tx);
        a.lerp(b, tz)
    }

    /// The window packed four halves a texel, for the shaders. The ground's
    /// reads its edge drawn out past it, so there it is told as dry.
    fn image(&self) -> Image {
        let mut data = Vec::with_capacity(SIDE * SIDE * 8);
        for k in 0..SIDE * SIDE {
            let (i, j) = (k % SIDE, k / SIDE);
            let rim = i == 0 || j == 0 || i == SIDE - 1 || j == SIDE - 1;
            let distance = if rim { -OFFING } else { self.distance[k] };
            for v in [self.height[k], distance, self.phase[k], 0.0] {
                data.extend(half(v).to_le_bytes());
            }
        }
        let mut image = Image::new(
            Extent3d {
                width: SIDE as u32,
                height: SIDE as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba16Float,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            address_mode_u: ImageAddressMode::ClampToEdge,
            address_mode_v: ImageAddressMode::ClampToEdge,
            ..default()
        });
        image
    }
}

impl Shore {
    /// The island's coast, on home's plane.
    pub fn measure() -> Self {
        Self::taken(Globe::home(), DVec2::ZERO, Vec2::ZERO, true, None)
    }

    /// The coast about `at`, from the windows' origin `base`: whichever of the
    /// windows of `was` still reach far enough kept.
    fn taken(globe: &Globe, base: DVec2, at: Vec2, close: bool, was: Option<&Shore>) -> Self {
        let was = was.filter(|was| was.measured_in(globe) && was.base == base);
        let origin = globe.plane(Vec3::ZERO) - globe.pattern_origin() + base;
        let ground = |p: Vec2| height_at(globe, origin + p.as_dvec2()) - SEA;
        let kept = |of: fn(&Shore) -> &Arc<Window>, moved: f32| {
            was.map(of)
                .filter(|window| (at - window.middle).abs().max_element() <= moved)
                .cloned()
        };
        let far = kept(|was| &was.far, FAR_MOVED).unwrap_or_else(|| {
            let was = was.map(|was| &*was.far);
            Arc::new(Window::around(FAR, at, ground, was, None))
        });
        let near =
            kept(|was| &was.near, if close { NEAR_MOVED } else { f32::MAX }).unwrap_or_else(|| {
                let was = was.map(|was| &*was.near);
                Arc::new(Window::around(NEAR, at, ground, was, Some(&far)))
            });
        Self {
            base,
            lays: globe.lays,
            body: globe.body,
            near,
            far,
        }
    }

    fn measured_in(&self, globe: &Globe) -> bool {
        self.lays == globe.lays && self.body == globe.body
    }

    /// Metres from the island's shoreline at `(x, z)` on home's plane, of its
    /// own coast: positive out to sea.
    pub fn distance(&self, x: f32, z: f32) -> f32 {
        self.near.at(Vec2::new(x, z)).y
    }

    /// The windows' origin from the world's, `origin` being where the world's
    /// lies on the patterns: what turns a place in the world into one on them.
    pub fn origin(&self, origin: DVec2) -> Vec2 {
        (origin - self.base).as_vec2()
    }

    /// Seabed height, distance and phase at `p` from the windows' origin: the
    /// near window's, past it the far one's, and past that the open sea.
    pub fn sample(&self, p: Vec2) -> Vec4 {
        let eased = |window: &Window, from: f32| {
            let t = ((window.out(p) - from) / (1.0 - from)).clamp(0.0, 1.0);
            1.0 - t * t * (3.0 - 2.0 * t)
        };
        let near = eased(&self.near, 0.95);
        if near >= 1.0 {
            return self.near.at(p);
        }
        let far = eased(&self.far, 0.9);
        let past = match far {
            1.0.. => self.far.at(p),
            f if f > 0.0 => OPEN.lerp(self.far.at(p), f),
            _ => OPEN,
        };
        match near > 0.0 {
            true => past.lerp(self.near.at(p), near),
            false => past,
        }
    }

    /// The far window's picture.
    pub fn image(&self) -> Image {
        self.far.image()
    }
}

/// The windows as the shaders read them: each one's picture and where it lies
/// from their origin, and the world's origin from that.
#[derive(Resource, Clone, Default)]
pub struct Laid {
    pub near: (Handle<Image>, Vec4),
    pub far: (Handle<Image>, Vec4),
    pub origin: Vec2,
}

/// The coast measured about the eye, with the pictures of what is new in it.
struct Taken {
    shore: Shore,
    near: Option<Image>,
    far: Option<Image>,
}

/// Run once the windows are where the eye wants them, [`Laid`] with them.
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Followed;

pub struct ShorePlugin;

impl Plugin for ShorePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Laid>().add_systems(
            Update,
            follow.in_set(Followed).run_if(resource_exists::<Shore>),
        );
    }
}

/// The windows moved along with the eye: measured off the frame thread, and
/// with the pictures handed to the sea and the ground in the one frame.
#[allow(clippy::too_many_arguments)]
fn follow(
    globe: Res<Globe>,
    space: Option<Res<crate::world::space::Space>>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut shore: ResMut<Shore>,
    mut laid: ResMut<Laid>,
    mut grounds: ResMut<Assets<Ground>>,
    mut images: ResMut<Assets<Image>>,
    mut taking: Local<Offload<Taken>>,
    mut pictured: Local<bool>,
) {
    let mut moved = globe.is_changed();
    if let Some(taken) = taking.done() {
        moved = true;
        *pictured = true;
        *shore = taken.shore;
        if let Some(image) = taken.near {
            laid.near = (images.add(image), shore.near.field());
        }
        if let Some(image) = taken.far {
            laid.far = (images.add(image), shore.far.field());
        }
    }
    if moved && *pictured {
        laid.origin = match globe.land.sea {
            true => shore.origin(globe.pattern_origin()),
            false => ELSEWHERE,
        };
        for (_, ground) in grounds.iter_mut() {
            let terrain = &mut ground.extension;
            terrain.seabed = laid.far.0.clone();
            terrain.field = laid.far.1;
            (terrain.origin.z, terrain.origin.w) = (laid.origin.x, laid.origin.y);
        }
    }
    if taking.busy() || !globe.land.sea || space.is_some_and(|space| space.at.is_some()) {
        return;
    }
    let Ok(eye) = eye.single().map(GlobalTransform::translation) else {
        return;
    };
    if eye.y > SEA + FAR_SEEN && *pictured {
        return;
    }
    let on = globe.pattern_origin() + eye.xz().as_dvec2();
    let base = match (on - shore.base).abs().max_element() > BASE_REACH {
        true => on.round(),
        false => shore.base,
    };
    let at = (on - base).as_vec2();
    let close = eye.y < SEA + NEAR_SEEN;
    let off = |window: &Window, moved: f32| (at - window.middle).abs().max_element() > moved;
    let stale = base != shore.base
        || !shore.measured_in(&globe)
        || off(&shore.far, FAR_MOVED)
        || close && off(&shore.near, NEAR_MOVED);
    if stale || !*pictured {
        let (globe, was, pictured) = (*globe, shore.clone(), *pictured);
        taking.start(move || {
            let shore = Shore::taken(&globe, base, at, close, Some(&was));
            let new = |now: &Arc<Window>, was: &Arc<Window>| {
                (!pictured || !Arc::ptr_eq(now, was)).then(|| now.image())
            };
            Taken {
                near: new(&shore.near, &was.near),
                far: new(&shore.far, &was.far),
                shore,
            }
        });
    }
}

/// Where the windows lie from a world whose planet has no sea.
const ELSEWHERE: Vec2 = Vec2::splat(1.0e7);

/// Metres from home from which the mainland has beaches of its own, and by
/// which they are whole: past the city's sea.
const STRAND: [f32; 2] = [1_800.0, 2_200.0];

/// A planet's land `h` as it lies by its sea, `out` metres from home. Its
/// coasts come down at one in eighty, which shelved as the island's is would
/// leave no water to break in; so the sea drops away and the beach rises over
/// the first hundred metres, and both give way again further off.
pub(super) fn strand(h: f32, out: f32) -> f32 {
    let shelf = shelved(h);
    let share = smoothstep(STRAND[0], STRAND[1], out);
    if share <= 0.0 {
        return shelf;
    }
    let off = h - SEA;
    shelf
        + share
            * match off >= 0.0 {
                true => 2.0 * (1.0 - (-2.5 * off).exp()) * (1.0 - smoothstep(3.0, 12.0, off)),
                false => -4.0 * (1.0 - (0.8 * off).exp()) * (1.0 - smoothstep(10.0, 30.0, -off)),
            }
}

/// The wavenumber of the shore's swell where the water is `depth` deep: the
/// root of the dispersion relation `ω² = g·k·tanh(k·h)`, Eckart's
/// approximation polished by two Newton steps (alone it is 7% off at
/// middling depths). In deep water the swell's own, growing as the water
/// shoals and the wave slows.
pub fn wavenumber(depth: f32) -> f32 {
    let h = depth.max(0.05);
    let deep = OMEGA * OMEGA / GRAVITY;
    let mut k = deep / (deep * h).tanh().sqrt();
    for _ in 0..2 {
        let t = (k * h).tanh();
        let f = GRAVITY * k * t - OMEGA * OMEGA;
        let slope = GRAVITY * (t + k * h * (1.0 - t * t));
        k -= f / slope;
    }
    k
}

/// Arrival times on the grid from the finite seeds already in `times`, at
/// `slowness(k)` seconds a metre, through samples `open(k)` lets through:
/// Gauss-Seidel sweeps in the four diagonal orders, the Godunov upwind
/// update for `|∇T| = s` at each sample.
fn sweep(
    times: &mut [f32],
    spacing: f32,
    slowness: impl Fn(usize) -> f32,
    open: impl Fn(usize) -> bool,
) {
    let n = SIDE;
    let orders: [(bool, bool); 4] = [(false, false), (true, false), (false, true), (true, true)];
    for _ in 0..2 {
        for (flip_i, flip_j) in orders {
            for jj in 0..n {
                let j = if flip_j { n - 1 - jj } else { jj };
                for ii in 0..n {
                    let i = if flip_i { n - 1 - ii } else { ii };
                    let k = j * n + i;
                    if !open(k) {
                        continue;
                    }
                    let along = |a: Option<usize>, b: Option<usize>| {
                        let t = |x: Option<usize>| x.map_or(f32::INFINITY, |x| times[x]);
                        t(a).min(t(b))
                    };
                    let a = along(
                        i.checked_sub(1).map(|x| j * n + x),
                        (i + 1 < n).then(|| j * n + i + 1),
                    );
                    let b = along(
                        j.checked_sub(1).map(|z| z * n + i),
                        (j + 1 < n).then(|| (j + 1) * n + i),
                    );
                    if !a.is_finite() && !b.is_finite() {
                        continue;
                    }
                    let step = slowness(k) * spacing;
                    let t = if (a - b).abs() >= step || !a.is_finite() || !b.is_finite() {
                        a.min(b) + step
                    } else {
                        (a + b + (2.0 * step * step - (a - b) * (a - b)).sqrt()) / 2.0
                    };
                    if t < times[k] {
                        times[k] = t;
                    }
                }
            }
        }
    }
}

/// An `f32` as IEEE half-precision bits, rounded to nearest; enough for
/// heights, distances and phases in the hundreds.
fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let mantissa = bits & 0x007f_ffff;
    if exponent <= 0 {
        return sign;
    }
    if exponent >= 31 {
        return sign | 0x7c00;
    }
    let rounded = (mantissa + 0x1000) >> 13;
    sign + (((exponent as u32) << 10) + rounded) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn past_the_windows_is_the_open_sea() {
        let shore = Shore::measure();
        for p in [
            Vec2::new(1_100.0, 0.0),
            Vec2::new(0.0, -3_000.0),
            Vec2::new(-40_000.0, 12.0),
        ] {
            assert_eq!(shore.sample(p), OPEN, "{p}");
        }
        let near = Vec2::new(10.0, -20.0);
        assert_eq!(shore.sample(near), shore.near.at(near));
        let far = Vec2::new(500.0, -20.0);
        assert_eq!(shore.sample(far), shore.far.at(far));
    }

    #[test]
    fn half_round_trips_what_the_field_holds() {
        let back = |h: u16| {
            let e = ((h >> 10) & 0x1f) as i32;
            let m = (h & 0x3ff) as f32;
            let s = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
            s * (1.0 + m / 1024.0) * 2f32.powi(e - 15)
        };
        for v in [1.0, -12.5, 0.37, 255.0, -0.004, 300.75] {
            assert!((back(half(v)) - v).abs() <= v.abs() / 1000.0, "{v}");
        }
    }

    #[test]
    fn shallow_water_shortens_the_wave() {
        let deep = wavenumber(200.0);
        assert!((deep - OMEGA * OMEGA / GRAVITY).abs() < 1e-3);
        assert!(wavenumber(2.0) > 2.0 * deep);
        for h in [0.5, 2.0, 8.0, 30.0] {
            let k = wavenumber(h);
            let err = (GRAVITY * k * (k * h).tanh() - OMEGA * OMEGA).abs() / (OMEGA * OMEGA);
            assert!(err < 1e-3, "{h} m: {err}");
        }
    }

    #[test]
    fn the_field_knows_land_from_sea() {
        let shore = Shore::measure();
        assert!(
            shore.distance(0.0, 0.0) < -50.0,
            "the middle is well inland"
        );
        assert!(
            shore.distance(EDGE - 4.0, 0.0) > 50.0,
            "the east edge is well out"
        );
        let phase = |x: f32| shore.sample(Vec2::new(x, 0.0)).z;
        assert!(phase(230.0) > phase(180.0), "the phase grows out to sea");
        let (near, far) = (Vec2::new(240.0, 10.0), Vec2::new(270.0, 10.0));
        assert!(
            (shore.near.at(near).y - shore.far.at(near).y).abs() < 3.0,
            "the two windows agree how far off the shore lies"
        );
        assert!(shore.sample(far).y > shore.sample(near).y);
    }

    /// Where a wave is seen to break it is the same wave after the windows
    /// move, or it would jump.
    #[test]
    fn a_window_moved_leaves_the_surf_where_it_was() {
        let globe = Globe::home();
        let island = Shore::measure();
        let by = Vec2::new(NEAR_MOVED + 2.3, -NEAR_MOVED - 1.8);
        let moved = Shore::taken(globe, DVec2::ZERO, by, true, Some(&island));
        assert!(Arc::ptr_eq(&moved.far, &island.far) && !Arc::ptr_eq(&moved.near, &island.near));
        let mut surf = 0;
        for n in 0..4_000 {
            let way = Vec2::from_angle(n as f32 * 2.4) * (n as f32 / 4_000.0).sqrt() * 150.0;
            let (a, b) = (island.sample(way), moved.sample(way));
            assert!((a.x - b.x).abs() < 1e-3, "{way}: seabed {a} {b}");
            if a.y.abs() < 60.0 {
                surf += 1;
                assert!((a.y - b.y).abs() < 0.05, "{way}: {a} {b}");
                assert!((a.z - b.z).abs() < 0.05, "{way}: {a} {b}");
            }
        }
        assert!(surf > 100, "{surf} of them by the shore");
        let far = Shore::taken(globe, DVec2::ZERO, Vec2::splat(300.0), false, Some(&island));
        assert!(Arc::ptr_eq(&far.near, &island.near) && !Arc::ptr_eq(&far.far, &island.far));
    }

    /// The world moved from under it, the coast is read where it was.
    #[test]
    fn a_coast_far_off_is_measured_where_the_ground_lies() {
        let globe = Globe::starter().shifted(Vec2::new(-34_048.0, 1_024.0));
        let base = globe.pattern_origin();
        let shore = Shore::taken(&globe, base, Vec2::new(40.0, -8.0), true, None);
        for p in [Vec2::ZERO, Vec2::new(120.0, -33.0), Vec2::new(-90.0, 64.0)] {
            let there = p - shore.origin(globe.pattern_origin());
            let ground = super::super::height_on(&globe, there.x, there.y) - SEA;
            assert_eq!(shore.sample(p).x, ground, "{p}");
        }
        let on = globe.shifted(Vec2::new(640.0, -64.0));
        let moved = shore.origin(on.pattern_origin()) - shore.origin(globe.pattern_origin());
        assert_eq!(moved, Vec2::new(640.0, -64.0));
    }

    /// The ground as it lies without the mainland's beaches.
    fn unstranded(globe: &Globe, on: DVec2) -> f32 {
        use super::super::{ISLAND_SEA, Spot, barred, island};
        let at = Spot::of(globe, on);
        let isle = || island(at.home.x as f32, at.home.y as f32);
        if at.out <= EDGE {
            return isle();
        }
        let land = barred(shelved(globe.land.height(at.way)), at.home);
        match at.out >= ISLAND_SEA {
            true => land,
            false => isle().lerp(land, smoothstep(EDGE, ISLAND_SEA, at.out)),
        }
    }

    #[test]
    fn the_island_and_every_place_stand_where_they_stood() {
        let globe = Globe::home();
        let mut about = vec![(DVec2::ZERO, 1_200.0)];
        let maps = crate::base::rows::maps();
        for def in &maps.object_defs {
            if def.extensions.iter().any(|e| e.key == "anchor_x") {
                let placed = crate::places::scene::places_of(&def.r#ref);
                let at = placed.iter().find_map(|place| place.anchor);
                let (at, _) = at.expect("an anchored place has its anchor");
                about.push((at.xz().as_dvec2(), 600.0));
            }
        }
        assert!(about.len() > 1, "the city has its place");
        for (middle, reach) in about {
            for j in -40..=40 {
                for i in -40..=40 {
                    let on = middle + DVec2::new(i as f64, j as f64) * reach / 40.0;
                    assert_eq!(height_at(globe, on), unstranded(globe, on), "{on}");
                }
            }
        }
    }

    #[test]
    fn a_strand_keeps_its_waterline_and_deepens_enough_to_break_on() {
        assert_eq!(strand(SEA, f32::MAX), SEA);
        let mut last = strand(-40.0, f32::MAX);
        for n in -3_999..=4_000 {
            let raw = n as f32 * 0.01;
            let h = strand(raw, f32::MAX);
            assert!(h > last, "{raw}: {h} after {last}");
            assert_eq!(h > SEA, raw > SEA, "{raw}: {h}");
            last = h;
        }
        assert!(strand(-1.0, f32::MAX) < -1.5);
        for raw in [-40.0, 15.0, 900.0] {
            assert_eq!(strand(raw, f32::MAX), shelved(raw));
        }
    }
}
