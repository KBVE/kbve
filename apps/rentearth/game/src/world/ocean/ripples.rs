//! Ripples: what is done to the water rather than what the weather does. A
//! square of sea round the camera's focus is a grid solving the wave
//! equation; whatever wades, swims, drops in or bobs pushes it down where it
//! is, and the rings that spread from that are added to the swell the shader
//! draws. They reflect off the shore, where the grid is land, and are soaked
//! up at the square's own edge so it can follow the camera.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;

use crate::world::anchor::{Carried, Rebased};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::actors::camera::Orbit;
use crate::world::terrain::SEA;
use crate::world::terrain::shore::Shore;

/// Cells a side, and metres a cell: a 32 m square, fine enough for a hand's
/// splash.
pub const SIDE: usize = 128;
pub const CELL: f32 = 0.25;
/// How fast a ripple runs, m/s, and the step it is solved at. The scheme is
/// stable while `SPEED·STEP/CELL` stays under 1/√2.
const SPEED: f32 = 1.6;
const STEP: f32 = 1.0 / 60.0;
// The leapfrog scheme blows up past this, so it is checked as it compiles.
const _: () = assert!(SPEED * STEP / CELL < std::f32::consts::FRAC_1_SQRT_2);
/// Of a ripple's height, the share kept each step: it fades over seconds.
const KEEP: f32 = 0.992;
/// Of a cell's curve, the share that flattens it each step.
const SMOOTH: f32 = 0.03;
/// Of the foam churned up round what is in the water, the share kept each
/// step, and the share that spreads to the cells beside it.
const LINGER: f32 = 0.9984;
const SPREAD: f32 = 0.022;
/// Cells at the square's edge over which a ripple is soaked up.
const SOAK: usize = 10;
/// The height and the foam under which the whole square counts as calm.
const CALM: f32 = 1e-4;

pub const TEXTURE: Handle<Image> = uuid_handle!("4c2b8e17-6a90-4f3d-b851-2e7d09a6c4f1");

/// On the same plane the square moves by whole cells, the water on it with
/// it; laid again, it is calm where it lands.
impl Carried for Ripples {
    fn carry(&mut self, by: &Rebased) {
        match by.cells(CELL) {
            Some(d) => self.origin += d,
            None => {
                let at = by.ground(self.corner());
                self.origin = (at / CELL).round().as_ivec2();
                self.now.fill(0.0);
                self.before.fill(0.0);
                self.foam.fill(0.0);
                self.laid = false;
            }
        }
        for (at, _) in &mut self.splashes {
            at.carry(by);
        }
        self.stale = true;
    }
}

#[derive(Resource)]
pub struct Ripples {
    /// The square's west and north cell, in whole cells of the world.
    origin: IVec2,
    now: Vec<f32>,
    before: Vec<f32>,
    /// Foam churned up where the water is struck, nought to one.
    foam: Vec<f32>,
    /// Where the water has been struck hard enough to throw spray, and how
    /// many droplets' worth, for `ocean::spray` to take up.
    splashes: Vec<(Vec3, f32)>,
    /// Where the grid is land, which a ripple turns back from.
    land: Vec<bool>,
    /// Whether `land` is whole for where the square lies: a moved square
    /// then reads only the strip that came in.
    laid: bool,
    behind: f32,
    /// Whether any of it is other than flat and clear: a calm square is
    /// neither stepped nor carried over as it moves.
    stirred: bool,
    /// Whether the texture is behind what is here.
    stale: bool,
    /// The step's own two grids, kept between steps.
    spare: [Vec<f32>; 2],
}

impl Default for Ripples {
    fn default() -> Self {
        Self {
            origin: IVec2::ZERO,
            now: vec![0.0; SIDE * SIDE],
            before: vec![0.0; SIDE * SIDE],
            foam: vec![0.0; SIDE * SIDE],
            splashes: Vec::new(),
            land: vec![false; SIDE * SIDE],
            laid: false,
            behind: 0.0,
            stirred: false,
            stale: true,
            spare: [vec![0.0; SIDE * SIDE], vec![0.0; SIDE * SIDE]],
        }
    }
}

impl Ripples {
    /// The square's west and north edge in metres.
    pub fn corner(&self) -> Vec2 {
        self.origin.as_vec2() * CELL
    }

    /// Push the water at `at` down by `depth` metres, spread over `radius`:
    /// a stone's splash, a swimmer's stroke, a bow's wake.
    pub fn push(&mut self, at: Vec2, radius: f32, depth: f32) {
        if depth == 0.0 {
            return;
        }
        let centre = (at - self.corner()) / CELL;
        let reach = (radius / CELL).ceil() as i32 + 1;
        let (ci, cj) = (centre.x.round() as i32, centre.y.round() as i32);
        for j in cj - reach..=cj + reach {
            for i in ci - reach..=ci + reach {
                if i < 0 || j < 0 || i >= SIDE as i32 || j >= SIDE as i32 {
                    continue;
                }
                let k = j as usize * SIDE + i as usize;
                if self.land[k] {
                    continue;
                }
                let d = (Vec2::new(i as f32, j as f32) - centre).length() * CELL / radius.max(CELL);
                self.now[k] -= depth * (-d * d * 2.0).exp();
                self.stirred = true;
            }
        }
    }

    /// Churn the water at `at` to foam, `amount` of it at the middle, spread
    /// over `radius`: what a wave breaking against a body leaves round it.
    pub fn froth(&mut self, at: Vec2, radius: f32, amount: f32) {
        if amount <= 0.0 {
            return;
        }
        let centre = (at - self.corner()) / CELL;
        let reach = (radius / CELL).ceil() as i32 + 1;
        let (ci, cj) = (centre.x.round() as i32, centre.y.round() as i32);
        for j in cj - reach..=cj + reach {
            for i in ci - reach..=ci + reach {
                if i < 0 || j < 0 || i >= SIDE as i32 || j >= SIDE as i32 {
                    continue;
                }
                let k = j as usize * SIDE + i as usize;
                if self.land[k] {
                    continue;
                }
                let d = (Vec2::new(i as f32, j as f32) - centre).length() * CELL / radius.max(CELL);
                self.foam[k] = (self.foam[k] + amount * (-d * d * 2.0).exp()).min(1.0);
                self.stirred = true;
            }
        }
    }

    /// Throw `drops` droplets' worth of spray up from `at`.
    pub fn splash(&mut self, at: Vec3, drops: f32) {
        if drops > 0.0 && self.splashes.len() < 64 {
            self.splashes.push((at, drops));
        }
    }

    /// The splashes since last asked, which are then forgotten.
    pub fn splashed(&mut self) -> Vec<(Vec3, f32)> {
        std::mem::take(&mut self.splashes)
    }

    /// The ripple's height at `p`, between cells.
    pub fn height(&self, p: Vec2) -> f32 {
        let f = (p - self.corner()) / CELL;
        if f.x < 0.0 || f.y < 0.0 || f.x >= (SIDE - 1) as f32 || f.y >= (SIDE - 1) as f32 {
            return 0.0;
        }
        let (i, j) = (f.x as usize, f.y as usize);
        let (tx, tz) = (f.x - i as f32, f.y - j as f32);
        let h = |i: usize, j: usize| self.now[j * SIDE + i];
        let a = h(i, j) + (h(i + 1, j) - h(i, j)) * tx;
        let b = h(i, j + 1) + (h(i + 1, j + 1) - h(i, j + 1)) * tx;
        a + (b - a) * tz
    }

    /// Move the square to be centred on `focus`, in whole cells, carrying
    /// the ripples already on it over; what comes in from the edge is calm.
    pub(super) fn follow(&mut self, focus: Vec2, shore: Option<&Shore>) {
        let wanted = (focus / CELL).round().as_ivec2() - IVec2::splat(SIDE as i32 / 2);
        let moved = wanted - self.origin;
        if moved == IVec2::ZERO && shore.is_none() {
            return;
        }
        if moved != IVec2::ZERO {
            if self.stirred {
                shifted(&mut self.now, moved);
                shifted(&mut self.before, moved);
                shifted(&mut self.foam, moved);
            }
            match (self.laid, shore) {
                (true, Some(_)) => shifted(&mut self.land, moved),
                _ => self.laid = false,
            }
            self.origin = wanted;
            self.stale = true;
        }
        if let Some(shore) = shore {
            let (corner, afloat) = (self.corner(), super::waves::Afloat::now());
            let whole = !self.laid;
            for j in 0..SIDE {
                for i in 0..SIDE {
                    if whole || !within(i as i32 + moved.x, j as i32 + moved.y) {
                        let p = corner + Vec2::new(i as f32, j as f32) * CELL;
                        self.land[j * SIDE + i] = afloat.bed(shore, p).x > SEA;
                    }
                }
            }
            self.laid = true;
        }
    }

    /// One step of the wave equation, leapfrogged: the next height from this
    /// one, the one before, and how this one curves.
    fn step(&mut self) {
        if !self.stirred {
            return;
        }
        let c = (SPEED * STEP / CELL).powi(2);
        let [mut next, mut frothed] = std::mem::take(&mut self.spare);
        next.fill(0.0);
        frothed.fill(0.0);
        let mut loudest = 0.0_f32;
        for j in 1..SIDE - 1 {
            for i in 1..SIDE - 1 {
                let k = j * SIDE + i;
                if self.land[k] {
                    continue;
                }
                // Land reflects: its cell counts as this one's own height.
                let h = self.now[k];
                let side = |n: usize| if self.land[n] { h } else { self.now[n] };
                let curve = side(k - 1) + side(k + 1) + side(k - SIDE) + side(k + SIDE) - 4.0 * h;
                let edge = i.min(j).min(SIDE - 1 - i).min(SIDE - 1 - j);
                let soak = if edge < SOAK {
                    KEEP * (edge as f32 / SOAK as f32).powf(0.5)
                } else {
                    KEEP
                };
                // A little of the curve is taken straight off the height, as
                // water's own stickiness would: without it a sharp push rang on
                // as a cell-wide sawtooth the surface could not have held.
                next[k] = (2.0 * h - self.before[k] + c * curve) * soak + SMOOTH * curve;
                let f = self.foam[k];
                let beside = |n: usize| if self.land[n] { f } else { self.foam[n] };
                let spread =
                    beside(k - 1) + beside(k + 1) + beside(k - SIDE) + beside(k + SIDE) - 4.0 * f;
                frothed[k] = (f + SPREAD * spread) * LINGER;
                loudest = loudest.max(next[k].abs()).max(h.abs()).max(frothed[k]);
            }
        }
        let before = std::mem::replace(&mut self.before, std::mem::replace(&mut self.now, next));
        let foam = std::mem::replace(&mut self.foam, frothed);
        self.spare = [before, foam];
        if loudest < CALM {
            self.now.fill(0.0);
            self.before.fill(0.0);
            self.foam.fill(0.0);
            self.stirred = false;
        }
        self.stale = true;
    }

    fn image(&self) -> Image {
        let mut image = Image::new(
            Extent3d {
                width: SIDE as u32,
                height: SIDE as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            self.bytes(),
            TextureFormat::Rg32Float,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            mag_filter: ImageFilterMode::Nearest,
            min_filter: ImageFilterMode::Nearest,
            address_mode_u: ImageAddressMode::ClampToEdge,
            address_mode_v: ImageAddressMode::ClampToEdge,
            ..default()
        });
        image
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes: Vec<u8> = self
            .now
            .iter()
            .zip(&self.foam)
            .flat_map(|(h, f)| [h.to_le_bytes(), f.to_le_bytes()])
            .flatten()
            .collect();
        // The first texel carries where the square lies, so its place and
        // its contents reach the shader as one thing (`ocean.wesl`'s
        // `stirred`, which reads no ripple that near the square's edge).
        let corner = self.corner();
        bytes[..4].copy_from_slice(&corner.x.to_le_bytes());
        bytes[4..8].copy_from_slice(&corner.y.to_le_bytes());
        bytes
    }
}

pub struct RipplesPlugin;

impl Plugin for RipplesPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.carry_resource::<Ripples>();
        app.init_resource::<Ripples>()
            .add_systems(Startup, |mut images: ResMut<Assets<Image>>| {
                let _ = images.insert(&TEXTURE, Ripples::default().image());
            })
            .add_systems(Update, run)
            .add_systems(PostUpdate, upload);
    }
}

fn run(
    time: Res<Time>,
    orbit: Res<Orbit>,
    shore: Option<Res<Shore>>,
    mut ripples: ResMut<Ripples>,
    mut placed: Local<bool>,
) {
    // The land mask is taken again only when the square moves or the shore
    // is measured again; a moved square is a whole cell at most a frame.
    let fresh = shore.as_ref().filter(|s| s.is_changed() || !*placed);
    let moving = (orbit.focus.xz() / CELL).round().as_ivec2() - IVec2::splat(SIDE as i32 / 2)
        != ripples.origin;
    if fresh.is_some() {
        ripples.laid = false;
    }
    // High over the sea and it calm, nothing about the square is wanted.
    if orbit.focus.y > SEA + RESTS_ABOVE && !ripples.stirred {
        return;
    }
    let shore_now = if fresh.is_some() || moving {
        shore.as_deref()
    } else {
        None
    };
    ripples.follow(orbit.focus.xz(), shore_now);
    *placed |= shore.is_some();
    ripples.behind = (ripples.behind + time.delta_secs()).min(STEP * 4.0);
    while ripples.behind >= STEP {
        ripples.behind -= STEP;
        ripples.step();
    }
}

/// Metres over the sea past which a calm square is left where it was.
const RESTS_ABOVE: f32 = 40.0;

/// Whether cell `(i, j)` lies on the square.
fn within(i: i32, j: i32) -> bool {
    (0..SIDE as i32).contains(&i) && (0..SIDE as i32).contains(&j)
}

/// `cells` moved over by `moved` in place, each cell taking the one
/// `moved` from it, and those with none taking the default: walked in the
/// order that reads every cell before it is written over.
fn shifted<T: Copy + Default>(cells: &mut [T], moved: IVec2) {
    let side = SIDE as i32;
    let walk = |n: i32, ahead: bool| if ahead { n } else { side - 1 - n };
    for row in 0..side {
        let j = walk(row, moved.y > 0);
        for column in 0..side {
            let i = walk(column, moved.x > 0);
            let (si, sj) = (i + moved.x, j + moved.y);
            cells[(j * side + i) as usize] = match within(si, sj) {
                true => cells[(sj * side + si) as usize],
                false => T::default(),
            };
        }
    }
}

fn upload(mut ripples: ResMut<Ripples>, mut images: ResMut<Assets<Image>>) {
    if !ripples.stale {
        return;
    }
    if let Some(mut image) = images.get_mut(&TEXTURE) {
        image.data = Some(ripples.bytes());
        ripples.stale = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifted_in_place_is_the_copy_shifted() {
        let side = SIDE as i32;
        let start: Vec<u32> = (0..SIDE * SIDE).map(|n| n as u32 + 1).collect();
        for moved in [(1, 0), (-1, 0), (0, 3), (2, -5), (-7, -1), (0, 0), (200, 1)] {
            let moved = IVec2::from(moved);
            let mut cells = start.clone();
            shifted(&mut cells, moved);
            for j in 0..side {
                for i in 0..side {
                    let (si, sj) = (i + moved.x, j + moved.y);
                    let want = match within(si, sj) {
                        true => start[(sj * side + si) as usize],
                        false => 0,
                    };
                    assert_eq!(cells[(j * side + i) as usize], want, "{moved} at {i},{j}");
                }
            }
        }
    }

    #[test]
    fn a_splash_dies_away_to_a_calm_square_that_is_left_alone() {
        let mut r = Ripples::default();
        assert!(!r.stirred);
        let middle = r.corner() + Vec2::splat(SIDE as f32 * CELL / 2.0);
        r.push(middle, 0.5, 0.2);
        r.froth(middle, 0.5, 0.01);
        assert!(r.stirred);
        for _ in 0..6000 {
            r.step();
        }
        assert!(!r.stirred, "still stirred a hundred seconds on");
        assert!(r.now.iter().chain(&r.foam).all(|v| *v == 0.0));
        r.stale = false;
        r.step();
        assert!(!r.stale, "a calm square was stepped");
        r.follow(middle + Vec2::X, None);
        assert!(r.stale, "its new place was not sent");
    }

    #[test]
    fn a_splash_spreads_and_settles() {
        let mut r = Ripples::default();
        let middle = r.corner() + Vec2::splat(SIDE as f32 * CELL / 2.0);
        r.push(middle, 0.5, 0.2);
        assert!(r.height(middle) < -0.1);
        let ring = middle + Vec2::new(2.0, 0.0);
        let mut reached = 0.0_f32;
        for _ in 0..120 {
            r.step();
            reached = reached.max(r.height(ring).abs());
        }
        assert!(reached > 1e-3, "the ring got 2 m out within two seconds");
        for _ in 0..1800 {
            r.step();
        }
        assert!(r.now.iter().all(|h| h.abs() < 0.01), "it settles");
    }
}
