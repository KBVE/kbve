use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use rapier3d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier3d::parry::query::{DefaultQueryDispatcher, contact};
use rapier3d::prelude::*;

use crate::config::{SimbodyConfig, WorldConfig};
use crate::slide::Slide;
use crate::tiles::{SectorTiles, TileMask};

/// Static colliders for one block of tiles.
///
/// Walls are one cuboid per solid tile. Floors are merged into per-row runs
/// first: a collider per open tile would be ~2300 for a 48x48 sector and ~18k
/// across a resident 3x3 ring, and rooms are typically rectangular so runs
/// collapse that to a handful of boxes per row.
pub fn sector_colliders(d: &SectorTiles, world: &WorldConfig, mask: &TileMask) -> Vec<Collider> {
    let mut out = Vec::new();
    let tile = world.tile;
    let hx = tile / 2.0;
    let hy = world.wall_height / 2.0;

    for r in 0..d.rows {
        for c in 0..d.cols {
            if !mask.is_solid(d.at(c, r)) {
                continue;
            }
            out.push(
                ColliderBuilder::cuboid(hx, hy, hx)
                    .translation(Vector::new(
                        (d.origin_col + c) as f32 * tile + hx,
                        hy,
                        (d.origin_row + r) as f32 * tile + hx,
                    ))
                    .build(),
            );
        }
    }

    for r in 0..d.rows {
        let mut c = 0;
        while c < d.cols {
            if !mask.has_floor(d.at(c, r)) {
                c += 1;
                continue;
            }
            let mut end = c;
            while end + 1 < d.cols && mask.has_floor(d.at(end + 1, r)) {
                end += 1;
            }
            let len = (end - c + 1) as f32;
            out.push(
                ColliderBuilder::cuboid(len * tile / 2.0, world.floor_half, tile / 2.0)
                    .translation(Vector::new(
                        ((d.origin_col + c) as f32 + len / 2.0) * tile,
                        -world.floor_half,
                        (d.origin_row + r) as f32 * tile + tile / 2.0,
                    ))
                    .build(),
            );
            c = end + 1;
        }
    }

    out
}

#[derive(Clone, Copy, Debug)]
pub struct CharacterHandle {
    pub body: RigidBodyHandle,
    pub collider: ColliderHandle,
    grounded: bool,
    /// The static world's generation, the step's and the foot's bits where a
    /// grounded sweep wanting no move last left it in place.
    rest: Option<(u32, u32, [u32; 3])>,
}

impl CharacterHandle {
    pub fn grounded(&self) -> bool {
        self.grounded
    }

    /// Restores the grounded flag along with a teleport, so a replayed step
    /// starts from the same contact the original did.
    pub fn set_grounded(&mut self, grounded: bool) {
        self.grounded = grounded;
    }
}

/// Static tile geometry plus kinematic character capsules, resolved by rapier's
/// character controller.
pub struct PhysicsWorld {
    config: SimbodyConfig,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    islands: IslandManager,
    broad_phase: BroadPhaseBvh,
    narrow_phase: NarrowPhase,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    ccd_solver: CCDSolver,
    pipeline: PhysicsPipeline,
    integration: IntegrationParameters,
    dispatcher: DefaultQueryDispatcher,
    controller: KinematicCharacterController,
    sectors: HashMap<(i32, i32), RigidBodyHandle>,
    /// Bumped whenever static colliders come or go.
    generation: u32,
    casts: AtomicUsize,
    given_up: AtomicUsize,
}

impl PhysicsWorld {
    pub fn new(config: SimbodyConfig) -> Self {
        let ch = &config.character;
        let controller = KinematicCharacterController {
            offset: CharacterLength::Absolute(ch.offset),
            snap_to_ground: ch.snap_to_ground.map(CharacterLength::Absolute),
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Absolute(ch.autostep_max_height),
                min_width: CharacterLength::Absolute(ch.autostep_min_width),
                include_dynamic_bodies: ch.autostep_dynamic_bodies,
            }),
            ..Default::default()
        };

        Self {
            config,
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            islands: IslandManager::new(),
            broad_phase: BroadPhaseBvh::new(),
            narrow_phase: NarrowPhase::new(),
            impulse_joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            ccd_solver: CCDSolver::new(),
            pipeline: PhysicsPipeline::new(),
            integration: IntegrationParameters::default(),
            dispatcher: DefaultQueryDispatcher,
            controller,
            sectors: HashMap::new(),
            generation: 0,
            casts: AtomicUsize::new(0),
            given_up: AtomicUsize::new(0),
        }
    }

    pub fn config(&self) -> &SimbodyConfig {
        &self.config
    }

    pub fn add_sector(&mut self, key: (i32, i32), d: &SectorTiles) {
        if self.sectors.contains_key(&key) {
            return;
        }
        let colliders = sector_colliders(d, &self.config.world, &self.config.mask);
        self.add_colliders(key, colliders);
    }

    /// A sector of static colliders from any source, such as baked terrain.
    pub fn add_colliders(&mut self, key: (i32, i32), colliders: Vec<Collider>) {
        if self.sectors.contains_key(&key) {
            return;
        }
        let body = self.bodies.insert(RigidBodyBuilder::fixed().build());
        for collider in colliders {
            self.colliders
                .insert_with_parent(collider, body, &mut self.bodies);
        }
        self.sectors.insert(key, body);
        self.generation = self.generation.wrapping_add(1);
        self.settle();
    }

    pub fn remove_sector(&mut self, key: (i32, i32)) {
        let Some(body) = self.sectors.remove(&key) else {
            return;
        };
        self.bodies.remove(
            body,
            &mut self.islands,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            true,
        );
        self.generation = self.generation.wrapping_add(1);
        self.settle();
    }

    pub fn collider_count(&self) -> usize {
        self.colliders.len()
    }

    /// How many colliders all sweeps have cast a shape at, which is what they cost.
    pub fn casts(&self) -> usize {
        self.casts.load(Ordering::Relaxed)
    }

    /// How many sweeps were given up as going in circles.
    pub fn given_up(&self) -> usize {
        self.given_up.load(Ordering::Relaxed)
    }

    /// How far a sweep gets by rapier's own controller, and whether it is on the
    /// ground there: what this crate's sweeps are held to.
    pub fn as_rapier_goes(
        &self,
        ch: &CharacterHandle,
        foot: Vector,
        wanted: Vector,
    ) -> (Vector, bool) {
        let queries = self.broad_phase.as_query_pipeline(
            &self.dispatcher,
            &self.bodies,
            &self.colliders,
            QueryFilter::exclude_kinematic(),
        );
        let up = self.config.character.centre_offset();
        let went = self.controller.move_shape(
            1.0,
            &queries,
            self.colliders[ch.collider].shape(),
            &Pose::from_translation(foot + Vector::new(0.0, up, 0.0)),
            wanted,
            |_| {},
        );
        (went.translation, went.grounded)
    }

    pub fn sector_count(&self) -> usize {
        self.sectors.len()
    }

    /// Spawns a character capsule with its feet at `foot`. The body sits at the
    /// feet, so a foot read back and teleported to keeps its bits.
    pub fn spawn_character(&mut self, foot: Vector) -> CharacterHandle {
        let ch = &self.config.character;
        let body = self.bodies.insert(
            RigidBodyBuilder::kinematic_position_based()
                .translation(foot)
                .build(),
        );
        let collider = self.colliders.insert_with_parent(
            ColliderBuilder::capsule_y(ch.half_height, ch.radius)
                .translation(Vector::new(0.0, ch.centre_offset(), 0.0))
                .build(),
            body,
            &mut self.bodies,
        );
        self.settle();
        CharacterHandle {
            body,
            collider,
            grounded: false,
            rest: None,
        }
    }

    /// Removes a character's body and capsule.
    pub fn remove_character(&mut self, ch: &CharacterHandle) {
        self.bodies.remove(
            ch.body,
            &mut self.islands,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            true,
        );
        self.settle();
    }

    /// One substep of character movement. `desired_x`/`desired_z` are horizontal
    /// velocities; gravity is applied here. Kinematic bodies are excluded from
    /// the sweep so two characters never shove each other.
    pub fn step_character(
        &mut self,
        ch: &mut CharacterHandle,
        desired_x: f32,
        desired_z: f32,
        dt: f32,
    ) {
        // Grounded, snap-to-ground holds the capsule down; full gravity on a
        // slope would be resolved into a slide that cancels walking uphill.
        let fall = if ch.grounded {
            0.0
        } else {
            self.config.character.gravity * dt
        };
        self.sweep_character(ch, Vector::new(desired_x * dt, -fall, desired_z * dt), dt);
    }

    /// One substep moving by `velocity` as given, gravity left to the caller,
    /// as for a jump. Returns how far the capsule actually moved.
    pub fn step_character_free(
        &mut self,
        ch: &mut CharacterHandle,
        velocity: Vector,
        dt: f32,
    ) -> Vector {
        self.sweep_character(ch, velocity * dt, dt)
    }

    fn sweep_character(&mut self, ch: &mut CharacterHandle, wanted: Vector, dt: f32) -> Vector {
        let foot = self.bodies[ch.body].translation();
        let Some(moved) = self.sweep_from(ch, foot, wanted, dt) else {
            return Vector::ZERO;
        };
        // Teleport rather than setting a next kinematic target: the target only
        // lands on the next physics step, so a second substep in the same step
        // would read the same stale translation and overwrite the first's
        // result instead of accumulating it, silently halving the speed.
        // No settle: sweeps exclude kinematic bodies, and one per move is quadratic.
        self.bodies[ch.body].set_translation(foot + moved, true);
        moved
    }

    /// A character's sweep from `foot`, reading the world only; `None` when it
    /// rests where an earlier sweep left it.
    fn sweep_from(
        &self,
        ch: &mut CharacterHandle,
        foot: Vector,
        wanted: Vector,
        dt: f32,
    ) -> Option<Vector> {
        // A sweep that wants no move is a pure function of the foot and the
        // static world, as kinematic bodies are filtered out: once it has left a
        // grounded character in place, it would again.
        let still = rapier3d::utils::try_normalize_and_get_length(wanted, 1.0e-5).is_none();
        let here = (
            self.generation,
            dt.to_bits(),
            foot.to_array().map(f32::to_bits),
        );
        if still && ch.grounded && ch.rest == Some(here) {
            return None;
        }
        let was_grounded = ch.grounded;
        let centre = foot + Vector::new(0.0, self.config.character.centre_offset(), 0.0);
        let shape = self.colliders[ch.collider].shared_shape().clone();

        let queries = self.broad_phase.as_query_pipeline(
            &self.dispatcher,
            &self.bodies,
            &self.colliders,
            QueryFilter::exclude_kinematic(),
        );

        if !still {
            let ch_config = &self.config.character;
            let slide = Slide::new(&self.controller, ch_config, queries, shape.as_ref(), centre);
            let (moved, grounded) = slide.run(wanted);
            self.casts.fetch_add(slide.casts.get(), Ordering::Relaxed);
            self.given_up
                .fetch_add(usize::from(slide.given_up.get()), Ordering::Relaxed);
            ch.grounded = grounded;
            return Some(moved);
        }

        let movement = self.controller.move_shape(
            dt,
            &queries,
            shape.as_ref(),
            &Pose::from_translation(centre),
            wanted,
            |_| {},
        );

        ch.grounded = movement.grounded;
        if was_grounded && movement.grounded && movement.translation == Vector::ZERO {
            ch.rest = Some(here);
        }
        Some(movement.translation)
    }

    /// Starts sweeping `ch` apart from the world, from where it stands.
    pub fn sweep<'a>(&'a self, ch: &CharacterHandle) -> Sweep<'a> {
        Sweep {
            world: self,
            foot: self.foot_position(ch),
        }
    }

    /// Sets the feet a [`Sweep`] left a character at.
    pub fn land(&mut self, ch: &CharacterHandle, sweep_foot: Vector) {
        if self.bodies[ch.body].translation() != sweep_foot {
            self.bodies[ch.body].set_translation(sweep_foot, true);
        }
    }

    /// Foot position of a character.
    pub fn foot_position(&self, ch: &CharacterHandle) -> Vector {
        self.bodies[ch.body].translation()
    }

    /// Sets a character's feet at `foot` without settling the broad phase, which
    /// sweeps never ask about characters.
    pub fn place_character(&mut self, ch: &mut CharacterHandle, foot: Vector, grounded: bool) {
        self.bodies[ch.body].set_translation(foot, true);
        ch.grounded = grounded;
    }

    /// Whether a place is within anything of the static world.
    pub fn within(&self, at: Vector) -> bool {
        self.broad_phase
            .as_query_pipeline(
                &self.dispatcher,
                &self.bodies,
                &self.colliders,
                QueryFilter::exclude_kinematic(),
            )
            .intersect_point(at)
            .next()
            .is_some()
    }

    /// Whether a character with its feet at `foot` is `clear` metres off all of
    /// the static world.
    pub fn roomy(&self, foot: Vector, clear: f32) -> bool {
        let ch = &self.config.character;
        let at = Pose::from_translation(foot + Vector::new(0.0, ch.centre_offset(), 0.0));
        let shape = Capsule::new_y(ch.half_height, ch.radius + clear);
        self.broad_phase
            .as_query_pipeline(
                &self.dispatcher,
                &self.bodies,
                &self.colliders,
                QueryFilter::exclude_kinematic(),
            )
            .intersect_shape(at, &shape)
            .next()
            .is_none()
    }

    /// The way off whatever of the static world is nearest a character with its
    /// feet at `foot`, if anything is within `reach` metres of it.
    pub fn off_nearest(&self, foot: Vector, reach: f32) -> Option<Vector> {
        let ch = &self.config.character;
        let at = Pose::from_translation(foot + Vector::new(0.0, ch.centre_offset(), 0.0));
        let shape = Capsule::new_y(ch.half_height, ch.radius + reach);
        self.broad_phase
            .as_query_pipeline(
                &self.dispatcher,
                &self.bodies,
                &self.colliders,
                QueryFilter::exclude_kinematic(),
            )
            .intersect_shape(at, &shape)
            .filter_map(|(_, c)| contact(c.position(), c.shape(), &at, &shape, 0.0).ok()?)
            .min_by(|a, b| a.dist.total_cmp(&b.dist))
            .map(|hit| hit.normal1)
    }

    /// The foot height a character at `(x, z)` would rest at on the static
    /// world within `reach` below `top`: held off it by the controller's
    /// offset, and on a slope by where its round bottom touches.
    pub fn rest_height(&self, x: f32, z: f32, top: f32, reach: f32) -> Option<f32> {
        let ch = &self.config.character;
        let from = Vector::new(x, top, z);
        // Nobody stands on what the ray would begin within.
        let outside = |_, c: &Collider| !c.shape().contains_point(c.position(), from);
        let queries = self.broad_phase.as_query_pipeline(
            &self.dispatcher,
            &self.bodies,
            &self.colliders,
            QueryFilter::exclude_kinematic().predicate(&outside),
        );
        let ray = Ray::new(from, Vector::NEG_Y);
        let (_, hit) = queries.cast_ray_and_get_normal(&ray, reach, true)?;
        let up = hit.normal.y.max(0.2);
        Some(top - hit.time_of_impact + ch.offset + ch.radius * (1.0 / up - 1.0))
    }

    pub fn teleport_character(&mut self, ch: &CharacterHandle, foot: Vector) {
        self.bodies[ch.body].set_translation(foot, true);
        self.settle();
    }

    /// Advances the pipeline with a zero timestep so the broad-phase BVH picks
    /// up inserted, removed or teleported colliders before the next query.
    fn settle(&mut self) {
        let mut params = self.integration;
        params.dt = 0.0;
        self.pipeline.step(
            Vector::ZERO,
            &params,
            &mut self.islands,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            &mut self.ccd_solver,
            &(),
            &(),
        );
    }
}

/// One character's substeps against a world it only reads, so characters on
/// other threads can step at the same time; [`PhysicsWorld::land`] writes the
/// foot back. Steps exactly as the world's own methods do.
pub struct Sweep<'a> {
    world: &'a PhysicsWorld,
    pub foot: Vector,
}

impl Sweep<'_> {
    pub fn config(&self) -> &SimbodyConfig {
        &self.world.config
    }

    /// As [`PhysicsWorld::step_character`].
    pub fn step_character(
        &mut self,
        ch: &mut CharacterHandle,
        desired_x: f32,
        desired_z: f32,
        dt: f32,
    ) {
        let fall = if ch.grounded {
            0.0
        } else {
            self.world.config.character.gravity * dt
        };
        self.sweep_by(ch, Vector::new(desired_x * dt, -fall, desired_z * dt), dt);
    }

    /// As [`PhysicsWorld::step_character_free`].
    pub fn step_character_free(
        &mut self,
        ch: &mut CharacterHandle,
        velocity: Vector,
        dt: f32,
    ) -> Vector {
        self.sweep_by(ch, velocity * dt, dt)
    }

    fn sweep_by(&mut self, ch: &mut CharacterHandle, wanted: Vector, dt: f32) -> Vector {
        let Some(moved) = self.world.sweep_from(ch, self.foot, wanted, dt) else {
            return Vector::ZERO;
        };
        self.foot += moved;
        moved
    }
}

#[cfg(all(test, feature = "presets"))]
mod tests {
    use super::*;
    use crate::motor::{FixedStep, approach};
    use crate::presets::herbmail;
    use crate::presets::herbmail_tiles::{FLOOR, PIT, WALL};

    const N: i32 = 8;

    fn open_sector() -> SectorTiles {
        SectorTiles::filled(N, N, 0, 0, FLOOR)
    }

    fn world() -> PhysicsWorld {
        PhysicsWorld::new(herbmail())
    }

    /// Walks the capsule for `secs` at a constant horizontal intent, using the
    /// configured substep cadence and acceleration curve.
    fn walk(world: &mut PhysicsWorld, ch: &mut CharacterHandle, vx: f32, vz: f32, secs: f32) {
        let cfg = *world.config();
        let mut stepper = FixedStep::from_config(cfg.step);
        let mut vel = (0.0f32, 0.0f32);
        let frames = (secs / (1.0 / 60.0)).round() as i32;
        for _ in 0..frames {
            stepper.run(1.0 / 60.0, |dt| {
                vel.0 = approach(vel.0, vx, cfg.character.accel, dt);
                vel.1 = approach(vel.1, vz, cfg.character.accel, dt);
                world.step_character(ch, vel.0, vel.1, dt);
            });
        }
    }

    #[test]
    fn a_sweep_steps_a_character_exactly_as_the_world_does() {
        let mut w = world();
        let angle = 20f32.to_radians();
        let ramp = ColliderBuilder::cuboid(50.0, 0.5, 50.0)
            .rotation(Vector::new(0.0, 0.0, angle))
            .build();
        w.add_colliders((0, 0), vec![ramp]);
        let start = Vector::new(0.0, 0.5 / angle.cos() + 0.3, 0.0);
        let (mut a, mut b) = (w.spawn_character(start), w.spawn_character(start));
        let dt = 1.0 / 120.0;
        for i in 0..240 {
            let (x, z) = if i % 60 < 45 { (3.0, 1.0) } else { (0.0, 0.0) };
            w.step_character(&mut a, x, z, dt);
            let mut sweep = w.sweep(&b);
            sweep.step_character(&mut b, x, z, dt);
            if i % 50 == 0 {
                sweep.step_character_free(&mut b, Vector::new(x, 4.0, z), dt);
                w.land(&b, sweep.foot);
                w.step_character_free(&mut a, Vector::new(x, 4.0, z), dt);
            } else {
                w.land(&b, sweep.foot);
            }
            assert_eq!(w.foot_position(&a), w.foot_position(&b), "step {i}");
            assert_eq!(a.grounded(), b.grounded(), "step {i}");
        }
    }

    /// Whole numbers under `n`, the same each time.
    fn dice() -> impl FnMut(u64) -> f32 {
        let mut own = 7u64;
        move |n| {
            own = own * 16_807 % 2_147_483_647;
            (own % n) as f32
        }
    }

    /// How far one got, and whether it is on the ground there.
    type Went = (Vector, bool);

    /// A character of `config`'s among `colliders`, as rapier's own controller
    /// and as this crate moves it, and how many casts that took.
    fn both(
        config: SimbodyConfig,
        colliders: Vec<Collider>,
        sweeps: &[(Vector, Vector)],
    ) -> Vec<(Went, Went, usize)> {
        let mut w = PhysicsWorld::new(config);
        w.add_colliders((0, 0), colliders);
        let mut ch = w.spawn_character(Vector::ZERO);
        sweeps
            .iter()
            .map(|&(foot, wanted)| {
                let theirs = w.as_rapier_goes(&ch, foot, wanted);
                let before = w.casts();
                let ours = w.sweep_from(&mut ch, foot, wanted, 1.0).unwrap();
                (theirs, (ours, ch.grounded), w.casts() - before)
            })
            .collect()
    }

    #[test]
    fn a_character_goes_exactly_as_rapiers_own_controller_has_it() {
        let mut level = herbmail();
        level.character.autostep_max_height = 0.0;
        level.character.autostep_min_width = 1.0;
        level.character.snap_to_ground = None;
        for config in [herbmail(), level] {
            let mut d = dice();
            let mut within = |a: f32, b: f32| a + (b - a) * d(10_000) / 10_000.0;
            let solids = (0..220)
                .map(|i| {
                    let half = [within(0.05, 1.0), within(0.05, 0.6), within(0.05, 1.0)];
                    let at = [within(-4.0, 4.0), within(-0.5, 2.0), within(-4.0, 4.0)];
                    let solid = if i % 4 == 0 {
                        ColliderBuilder::cylinder(half[1] * 3.0, half[0])
                    } else {
                        ColliderBuilder::cuboid(half[0], half[1], half[2])
                    };
                    solid
                        .rotation(Vector::new(within(-0.3, 0.3), within(0.0, 3.0), 0.0))
                        .translation(at.into())
                        .build()
                })
                .collect();
            let sweeps: Vec<_> = (0..4000)
                .map(|_| {
                    let foot = [within(-4.0, 4.0), within(-0.5, 2.5), within(-4.0, 4.0)];
                    let way = [within(-0.1, 0.1), within(-0.1, 0.05), within(-0.1, 0.1)];
                    (foot.into(), way.into())
                })
                .collect();
            for (i, (theirs, ours, _)) in both(config, solids, &sweeps).into_iter().enumerate() {
                assert_eq!(theirs, ours, "sweep {i}: {:?}", sweeps[i]);
            }
        }
    }

    #[test]
    fn a_character_held_between_two_that_overlap_is_soon_given_up() {
        let slab = |x: f32| {
            ColliderBuilder::cuboid(0.5, 5.0, 5.0)
                .translation(Vector::new(x, 0.0, 0.0))
                .build()
        };
        let slabs = vec![slab(-0.55), slab(0.55)];
        let sweeps = [(Vector::ZERO, Vector::new(0.02, 0.0, 0.03))];
        let (theirs, ours, casts) = both(herbmail(), slabs, &sweeps)[0];
        assert_eq!(theirs, ours);
        assert_eq!(ours.0, Vector::ZERO);
        assert!(casts <= 28, "{casts} casts");
    }

    #[test]
    fn a_grounded_capsule_walks_up_a_slope() {
        let mut w = world();
        let angle = 25f32.to_radians();
        let ramp = ColliderBuilder::cuboid(50.0, 0.5, 50.0)
            .rotation(Vector::new(0.0, 0.0, angle))
            .build();
        w.add_colliders((0, 0), vec![ramp]);
        let top = 0.5 / angle.cos();
        let mut ch = w.spawn_character(Vector::new(0.0, top + 0.05, 0.0));
        let speed = w.config().character.walk_speed;
        walk(&mut w, &mut ch, speed, 0.0, 2.0);
        let f = w.foot_position(&ch);
        assert!(ch.grounded());
        assert!(
            f.x > speed * 2.0 * angle.cos() * 0.8,
            "only reached x = {}",
            f.x
        );
        assert!(f.y > top + f.x * angle.tan() - 0.2, "sank to y = {}", f.y);
    }

    #[test]
    fn floors_merge_into_row_runs_not_per_tile_colliders() {
        let cfg = herbmail();
        let colliders = sector_colliders(&open_sector(), &cfg.world, &cfg.mask);
        // One run per row, no walls. Per-tile would be N*N = 64.
        assert_eq!(colliders.len(), N as usize);
    }

    #[test]
    fn a_floorless_tile_splits_a_row_run_and_emits_no_slab_over_it() {
        let cfg = herbmail();
        let mut d = open_sector();
        d.set(4, 0, PIT);
        let runs = sector_colliders(&d, &cfg.world, &cfg.mask).len();
        // Row 0 splits into two runs; the other N-1 rows stay whole.
        assert_eq!(runs, (N + 1) as usize);
    }

    #[test]
    fn a_solid_tile_emits_a_wall_cuboid_at_the_tile_centre() {
        let cfg = herbmail();
        let mut d = open_sector();
        d.set(3, 5, WALL);
        let colliders = sector_colliders(&d, &cfg.world, &cfg.mask);
        let wall = colliders
            .iter()
            .find(|c| c.translation().y > 0.0)
            .expect("a wall collider sits above the floor slabs");
        assert!((wall.translation().x - 10.5).abs() < 1e-4);
        assert!((wall.translation().z - 16.5).abs() < 1e-4);
        assert!((wall.translation().y - 4.5).abs() < 1e-4);
    }

    #[test]
    fn the_tile_mask_decides_what_blocks_rather_than_a_fixed_flag_set() {
        // A consumer whose bitfield puts "solid" on a different bit gets walls
        // there and nowhere else. This is what makes the crate reusable.
        let mut cfg = herbmail();
        cfg.mask = TileMask {
            solid: 1 << 7,
            no_floor: 1 << 6,
        };
        let mut d = SectorTiles::filled(N, N, 0, 0, 0);
        // herbmail's SOLID bit must now mean nothing.
        d.set(2, 2, 1 << 0);
        let walls = sector_colliders(&d, &cfg.world, &cfg.mask)
            .iter()
            .filter(|c| c.translation().y > 0.0)
            .count();
        assert_eq!(walls, 0);

        d.set(2, 2, 1 << 7);
        let walls = sector_colliders(&d, &cfg.world, &cfg.mask)
            .iter()
            .filter(|c| c.translation().y > 0.0)
            .count();
        assert_eq!(walls, 1);
    }

    #[test]
    fn removing_a_sector_invalidates_a_stationary_characters_floor() {
        let mut w = world();
        w.add_sector((0, 0), &open_sector());
        let mut ch = w.spawn_character(Vector::new(4.5, 0.0, 4.5));
        walk(&mut w, &mut ch, 0.0, 0.0, 1.0);
        assert!(ch.grounded() && ch.rest.is_some());

        w.remove_sector((0, 0));
        walk(&mut w, &mut ch, 0.0, 0.0, 0.25);
        assert!(!ch.grounded());
        assert!(w.foot_position(&ch).y < -1.0);
    }

    #[test]
    fn replaying_above_a_pit_does_not_reuse_the_previous_floor() {
        let mut w = world();
        let mut tiles = open_sector();
        tiles.set(3, 3, PIT);
        w.add_sector((0, 0), &tiles);
        let mut ch = w.spawn_character(Vector::new(4.5, 0.0, 4.5));
        walk(&mut w, &mut ch, 0.0, 0.0, 1.0);
        assert!(ch.grounded() && ch.rest.is_some());

        let tile = w.config().world.tile;
        let above_pit = Vector::new(3.5 * tile, w.foot_position(&ch).y, 3.5 * tile);
        w.place_character(&mut ch, above_pit, true);
        walk(&mut w, &mut ch, 0.0, 0.0, 0.25);
        assert!(!ch.grounded());
        assert!(w.foot_position(&ch).y < -1.0);
    }

    #[test]
    fn the_capsule_rests_on_the_floor_instead_of_sinking_or_hovering() {
        let mut w = world();
        w.add_sector((0, 0), &open_sector());
        let mut ch = w.spawn_character(Vector::new(4.5, 0.0, 4.5));
        walk(&mut w, &mut ch, 0.0, 0.0, 1.0);
        let foot = w.foot_position(&ch);
        assert!(
            foot.y.abs() < 0.05,
            "foot drifted off the floor plane: y = {}",
            foot.y
        );
        assert!(ch.grounded(), "capsule should report grounded on a slab");
    }

    #[test]
    fn constant_intent_travels_about_the_expected_distance() {
        let mut w = world();
        w.add_sector((0, 0), &open_sector());
        let mut ch = w.spawn_character(Vector::new(4.5, 0.0, 4.5));
        walk(&mut w, &mut ch, 1.8, 0.0, 2.0);
        let travelled = w.foot_position(&ch).x - 4.5;
        // 2s at 1.8 m/s minus the acceleration ramp, which costs well under one
        // step's worth at accel 12.
        assert!(
            travelled > 3.3 && travelled < 3.6,
            "expected ~3.5m of travel, got {travelled}"
        );
    }

    #[test]
    fn a_wall_stops_the_capsule_at_its_radius_plus_the_controller_offset() {
        let mut d = open_sector();
        for r in 0..N {
            d.set(4, r, WALL);
        }
        let mut w = world();
        w.add_sector((0, 0), &d);
        let mut ch = w.spawn_character(Vector::new(4.5, 0.0, 4.5));
        walk(&mut w, &mut ch, 4.5, 0.0, 4.0);

        // Literal, not recomputed from the config under test: wall face at
        // x=12.0, capsule radius 0.35, controller offset 0.02. Deriving it from
        // the config would make the assertion move with the bug.
        let expected = 11.63;
        let x = w.foot_position(&ch).x;
        assert!(
            (x - expected).abs() < 0.05,
            "expected to stop at {expected}, stopped at {x}"
        );
    }

    #[test]
    fn a_floorless_region_is_walked_into_and_fallen_through_rather_than_blocked() {
        let mut d = open_sector();
        for r in 0..N {
            for c in 4..N {
                d.set(c, r, PIT);
            }
        }
        let mut w = world();
        w.add_sector((0, 0), &d);
        let mut ch = w.spawn_character(Vector::new(4.5, 0.0, 4.5));
        walk(&mut w, &mut ch, 4.5, 0.0, 3.0);

        let foot = w.foot_position(&ch);
        assert!(
            foot.x > 12.0,
            "should have crossed into the pit at x=12, stopped at {}",
            foot.x
        );
        assert!(foot.y < -1.0, "should have fallen, y = {}", foot.y);
        assert!(!ch.grounded(), "should not report grounded over a pit");
    }

    #[test]
    fn sectors_can_be_added_and_removed_without_leaking_colliders() {
        let mut w = world();
        assert_eq!(w.collider_count(), 0);
        w.add_sector((0, 0), &open_sector());
        let with_one = w.collider_count();
        assert_eq!(with_one, N as usize);
        w.add_sector((1, 0), &SectorTiles::filled(N, N, N, 0, FLOOR));
        assert_eq!(w.collider_count(), with_one * 2);
        assert_eq!(w.sector_count(), 2);
        w.remove_sector((1, 0));
        assert_eq!(w.collider_count(), with_one);
        assert_eq!(w.sector_count(), 1);
    }

    #[test]
    fn a_removed_character_takes_its_capsule_with_it() {
        let mut w = world();
        let before = w.collider_count();
        let ch = w.spawn_character(Vector::new(0.0, 1.0, 0.0));
        assert_eq!(w.collider_count(), before + 1);
        w.remove_character(&ch);
        assert_eq!(w.collider_count(), before);
    }

    #[test]
    fn an_unmounted_neighbour_reads_as_solid_rather_than_walkable() {
        // Out-of-bounds must not become a hole a player can walk out through.
        let cfg = herbmail();
        let d = open_sector();
        assert!(cfg.mask.is_solid(d.at(-1, 0)));
        assert!(cfg.mask.is_solid(d.at(N, 0)));
        assert!(!cfg.mask.has_floor(d.at(-1, 0)));
    }
}
