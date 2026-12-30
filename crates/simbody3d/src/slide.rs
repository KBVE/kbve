//! Rapier's `KinematicCharacterController::move_shape` among fixed colliders,
//! without the casts whose answer is known, and given up where it goes in circles.

use std::cell::Cell;

use rapier3d::control::KinematicCharacterController;
use rapier3d::math::{Pose, Vector};
use rapier3d::parry::bounding_volume::BoundingVolume;
use rapier3d::parry::query::details::ShapeCastOptions;
use rapier3d::parry::query::{DefaultQueryDispatcher, PersistentQueryDispatcher, ShapeCastHit};
use rapier3d::pipeline::QueryPipeline;
use rapier3d::prelude::{Collider, ColliderHandle, ContactManifold, Shape};
use rapier3d::utils::try_normalize_and_get_length;

use crate::config::CharacterConfig;

/// As rapier has it.
const SLIDES: usize = 20;
/// Shorter than this is no way to go, metres.
const NONE: f32 = 1.0e-5;
/// Ways left from one place that differ by less, metres, lead to the same hits,
/// and how often it comes back to one before it is given up: rounding frees most
/// of those it frees at all within so many.
const SAME: f32 = 1.0e-6;
const ROUNDS: usize = 5;
/// What rounding may take off a gap, metres.
const SLACK: f32 = 1.0e-3;

pub(crate) struct Slide<'a> {
    controller: &'a KinematicCharacterController,
    character: &'a CharacterConfig,
    queries: QueryPipeline<'a>,
    shape: &'a dyn Shape,
    centre: Vector,
    /// How many colliders the shape has been cast at.
    pub casts: Cell<usize>,
    /// Whether it went in circles.
    pub given_up: Cell<bool>,
}

impl<'a> Slide<'a> {
    pub fn new(
        controller: &'a KinematicCharacterController,
        character: &'a CharacterConfig,
        queries: QueryPipeline<'a>,
        shape: &'a dyn Shape,
        centre: Vector,
    ) -> Self {
        Self {
            controller,
            character,
            queries,
            shape,
            centre,
            casts: Cell::new(0),
            given_up: Cell::new(false),
        }
    }

    /// How far it gets that wants to go `wanted`, which is some way, and whether
    /// it is on the ground there.
    pub fn run(&self, wanted: Vector) -> (Vector, bool) {
        let mut moved = Vector::ZERO;
        let mut left = wanted;
        let mut hits = 0;
        // What was left after each hit, and which was the first where it is.
        let mut tried = [Vector::ZERO; SLIDES];
        let mut since = 0;
        while let Some((way, far)) = try_normalize_and_get_length(left, NONE) {
            if hits == SLIDES {
                break;
            }
            let Some((what, hit)) = self.cast(moved + self.centre, way, far) else {
                moved += left;
                break;
            };
            let was = moved;
            let gone = way * hit.time_of_impact;
            moved += gone;
            left -= gone;
            if !self.steps(what, &hit, &mut left, &mut moved) {
                left = self.along(&hit, wanted, left);
            }
            if moved != was {
                since = hits;
            }
            // Between two that overlap it is sent to and fro for good.
            let again = |t: &&Vector| (**t - left).length_squared() < SAME * SAME;
            if tried[since..hits].iter().filter(again).count() >= ROUNDS {
                self.given_up.set(true);
                break;
            }
            tried[hits] = left;
            hits += 1;
        }
        let mut grounded = self.grounded(moved);
        if let Some(snap) = self.character.snap_to_ground
            && moved.dot(self.controller.up) <= 0.0
            && self.grounded(Vector::ZERO)
            && let Some((_, hit)) = self.cast(moved + self.centre, -self.controller.up, snap)
        {
            moved -= self.controller.up * hit.time_of_impact;
            grounded = true;
        }
        (moved, grounded)
    }

    fn cast(&self, at: Vector, way: Vector, far: f32) -> Option<(ColliderHandle, ShapeCastHit)> {
        self.cast_at(&|_, _| true, at, way, far)
    }

    /// Whether `what` alone is in the way.
    fn blocks(&self, what: ColliderHandle, at: Vector, way: Vector, far: f32) -> bool {
        self.cast_at(&|handle, _| handle == what, at, way, far)
            .is_some()
    }

    fn cast_at(
        &self,
        among: &dyn Fn(ColliderHandle, &Collider) -> bool,
        at: Vector,
        way: Vector,
        far: f32,
    ) -> Option<(ColliderHandle, ShapeCastHit)> {
        let near = |handle, c: &Collider| {
            let near = among(handle, c) && self.nears(c, at, way * far, self.character.offset);
            self.casts.set(self.casts.get() + usize::from(near));
            near
        };
        let options = ShapeCastOptions {
            target_distance: self.character.offset,
            stop_at_penetration: false,
            max_time_of_impact: far,
            compute_impact_geometry_on_penetration: true,
        };
        self.queries
            .with_filter(self.queries.filter.predicate(&near))
            .cast_shape(&Pose::from_translation(at), way, self.shape, options)
    }

    /// Whether it comes within `gap` of the box about `c` on its way: in `c`'s own
    /// axes, as the broad phase's box about a long wall that is turned is wide.
    fn nears(&self, c: &Collider, at: Vector, way: Vector, gap: f32) -> bool {
        let to = c.position().inv_mul(&Pose::from_translation(at));
        let way = c.position().rotation.inverse() * way;
        let mut about = self.shape.compute_aabb(&to);
        about.mins = about.mins.min(about.mins + way);
        about.maxs = about.maxs.max(about.maxs + way);
        about
            .loosened(gap + SLACK)
            .intersects(&c.shape().compute_local_aabb())
    }

    /// Goes up onto what was hit, if it is a step and there is room on it.
    fn steps(
        &self,
        what: ColliderHandle,
        hit: &ShapeCastHit,
        left: &mut Vector,
        moved: &mut Vector,
    ) -> bool {
        let up = self.controller.up;
        let steepest = self.controller.max_slope_climb_angle;
        if up.angle_between(hit.normal1) < steepest || up.dot(hit.normal1) < 0.0 {
            return false;
        }
        let wide = self.character.autostep_min_width + self.character.offset;
        let high = self.character.autostep_max_height + self.character.offset;
        let Some(way) = (*left - up * left.dot(up)).try_normalize() else {
            return false;
        };
        let at = *moved + self.centre;
        let raised = at + up * high;
        // Mostly it is too high, which one cast tells.
        if self.blocks(what, raised, way, wide)
            || self.cast(at, up, high).is_some()
            || self.cast(raised, way, wide).is_some()
        {
            return false;
        }
        let mut rise = 0.0;
        if let Some((_, floor)) = self.cast(raised + way * wide, -up, high) {
            let upright = up * up.dot(*left);
            let level = *left - upright;
            let normal = floor.normal1;
            let off = |v: Vector| v + normal * ((-v).dot(normal).max(0.0) * (1.0 + 1.0e-5));
            if up.dot(off(level) + off(upright)) >= 0.0 && up.angle_between(normal) > steepest {
                return false;
            }
            rise = high - floor.time_of_impact;
        }
        let lift = up * rise;
        *left -= lift;
        let on = way * way.dot(*left).min(wide);
        *left -= on;
        *moved += lift + on;
        true
    }

    /// What is left of a way after a hit, along what was hit.
    fn along(&self, hit: &ShapeCastHit, wanted: Vector, left: Vector) -> Vector {
        let up = self.controller.up;
        let normal = hit.normal1;
        let sideways = normal.cross(up).try_normalize().unwrap_or_default();
        let split = |v: Vector| {
            let into = v.dot(normal);
            let off = into.max(0.0) * normal;
            let tangent = v - off - into.min(0.0) * normal;
            let level = tangent.dot(sideways) * sideways;
            (off, level, tangent - level)
        };
        let rises = up * up.dot(wanted);
        let (_, _, meant) = split(wanted - rises);
        let (off, level, upright) = split(left);
        let steep = up.angle_between(normal);
        let wall = steep >= self.controller.max_slope_climb_angle && up.dot(normal) >= 0.0;
        let holds = steep <= self.controller.min_slope_slide_angle;
        let climbs = up.dot(upright) > 0.0 && up.dot(rises) <= 0.0;
        let slips = up.dot(upright) < 0.0 && up.dot(meant) >= 0.0;
        let kept = if (wall && climbs) || (holds && slips) {
            level + off
        } else {
            off + level + upright
        };
        kept + normal * self.controller.normal_nudge_factor
    }

    fn grounded(&self, moved: Vector) -> bool {
        let near = self.character.offset + 0.05;
        let at = Pose::from_translation(moved + self.centre);
        let mut manifolds: Vec<ContactManifold> = Vec::new();
        let about = self.shape.compute_aabb(&at).loosened(near);
        self.queries
            .intersect_aabb_conservative(about)
            .filter(|(_, c)| self.nears(c, moved + self.centre, Vector::ZERO, near))
            .any(|(_, c)| {
                manifolds.clear();
                let _ = DefaultQueryDispatcher.contact_manifolds(
                    &at.inv_mul(c.position()),
                    self.shape,
                    c.shape(),
                    near,
                    &mut manifolds,
                    &mut None,
                );
                manifolds.iter().any(|m| {
                    (-m.local_n1).dot(self.controller.up) >= 1.0e-3
                        && m.points.iter().any(|p| p.dist <= near)
                })
            })
    }
}
