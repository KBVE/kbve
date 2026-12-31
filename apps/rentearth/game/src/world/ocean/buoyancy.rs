//! What floats. A body is held up by points spread through it, each standing
//! for its share of the body's volume: Archimedes' force for as much of its
//! share as lies under the sea's real surface (`waves::surface`, the swell
//! that is drawn), and a drag against the water's own motion, so a crate
//! rides the swell, is carried by it, and tilts with the slope under it.
//! Hitting the water rings the ripples, and bobbing keeps stirring them.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::ripples::Ripples;
use super::waves;
use crate::world::terrain::shore::Shore;

/// Sea water, kg/m³.
const WATER: f32 = 1025.0;
/// How hard water drags at what moves through it, per second.
const DRAG: f32 = 2.2;

pub struct BuoyancyPlugin;

impl Plugin for BuoyancyPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, float.run_if(resource_exists::<Shore>));
    }
}

#[derive(Component)]
pub struct Buoyant {
    /// Points through the body, in its own frame, each with an equal share
    /// of `volume`.
    points: Vec<Vec3>,
    /// Each point stands for a slab this tall of the body.
    slab: f32,
    volume: f32,
    /// Whether any of it was in the water last step, to know a splash.
    wet: bool,
    /// Seconds of its plunge still to run: the foam of a splash is laid as
    /// the hole it made closes, not all at the instant it struck.
    plunge: f32,
}

impl Buoyant {
    /// A box's eight octants' middles.
    pub fn cuboid(size: Vec3) -> Self {
        let h = size / 4.0;
        let points = (0..8)
            .map(|i| {
                Vec3::new(
                    if i & 1 == 0 { -h.x } else { h.x },
                    if i & 2 == 0 { -h.y } else { h.y },
                    if i & 4 == 0 { -h.z } else { h.z },
                )
            })
            .collect();
        Self {
            points,
            slab: size.y / 2.0,
            volume: size.x * size.y * size.z,
            wet: false,
            plunge: 0.0,
        }
    }

    /// An upright cylinder, as eight points round two rings.
    pub fn cylinder(radius: f32, height: f32) -> Self {
        let points = (0..8)
            .map(|i| {
                let turn = (i % 4) as f32 * std::f32::consts::FRAC_PI_2;
                let y = if i < 4 { -height / 4.0 } else { height / 4.0 };
                Vec3::new(turn.cos() * radius * 0.6, y, turn.sin() * radius * 0.6)
            })
            .collect();
        Self {
            points,
            slab: height / 2.0,
            volume: std::f32::consts::PI * radius * radius * height,
            wet: false,
            plunge: 0.0,
        }
    }
}

/// How long a body's plunge lays foam for.
const PLUNGE: f32 = 0.35;

fn float(
    time: Res<Time<Virtual>>,
    fixed: Res<Time<Fixed>>,
    shore: Res<Shore>,
    mut ripples: ResMut<Ripples>,
    mut bodies: Query<(Forces, &GlobalTransform, &mut Buoyant)>,
) {
    // The shader's clock, so the swell felt is the swell drawn.
    let t = time.elapsed_secs_wrapped();
    let dt = fixed.delta_secs();
    for (mut forces, at, mut body) in &mut bodies {
        let centre = at.translation();
        let (v, w) = (forces.linear_velocity(), forces.angular_velocity());
        let share = body.volume / body.points.len() as f32;
        let mut under = 0.0;
        let mut rush: f32 = 0.0;
        let mut surf: f32 = 0.0;
        for &local in &body.points {
            let point = at.transform_point(local);
            let (surface, sea) = waves::surface(&shore, point.xz(), t);
            if sea.depth <= 0.0 {
                continue;
            }
            let deep = ((surface - point.y) / body.slab + 0.5).clamp(0.0, 1.0);
            if deep <= 0.0 {
                continue;
            }
            under += deep;
            let lift = Vec3::Y * WATER * 9.81 * share * deep;
            let moving = v + w.cross(point - centre) - sea.velocity;
            rush = rush.max((moving.length() - 0.4).clamp(0.0, 2.0) * 0.8 + sea.surf * 4.0);
            surf = surf.max(sea.surf);
            let drag = -moving * WATER * share * DRAG * deep;
            forces.apply_force_at_point(lift + drag, point);
        }
        let wet = under > 0.0;
        let size = body.volume.cbrt();
        if wet && !body.wet && v.y < -1.0 {
            ripples.push(centre.xz(), size * 0.8, (-v.y).min(12.0) * 0.012 * size);
            body.plunge = PLUNGE;
            ripples.splash(centre, (-v.y).min(12.0) * 7.0 * size);
        } else if wet {
            ripples.push(centre.xz(), size * 0.6, v.y.abs() * dt * 0.1);
            ripples.froth(centre.xz(), size * 1.2, rush * dt);
            ripples.splash(
                centre + Vec3::Y * size * 0.3,
                (surf - 0.7).max(0.0) * 300.0 * size * dt,
            );
        }
        // A splash's foam spreads outward from where the body went in, over
        // the third of a second its plunge takes. Laid whole at the instant
        // it struck, it was a white disc that stood on the water full-sized
        // and broke up at once.
        if body.plunge > 0.0 {
            let run = 1.0 - body.plunge / PLUNGE;
            ripples.froth(centre.xz(), size * (0.5 + 0.9 * run), 5.0 * dt);
            body.plunge -= dt;
        }
        body.wet = wet;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CRATE: Vec3 = Vec3::splat(0.8);
    const BARREL: (f32, f32) = (0.35, 0.9);

    #[test]
    fn points_share_the_volume_round_the_middle() {
        for body in [
            Buoyant::cuboid(CRATE),
            Buoyant::cylinder(BARREL.0, BARREL.1),
        ] {
            let middle: Vec3 = body.points.iter().sum::<Vec3>() / body.points.len() as f32;
            assert!(middle.length() < 1e-5);
            assert_eq!(body.points.len(), 8);
        }
    }
}
