//! The world's origin kept by the eye, so its f32 numbers stay fine wherever
//! on the planet it goes. Past [`SHIFT_AT`] the world is moved back under the
//! eye between frames; past [`LAY_AT`] from the plane's middle the plane is
//! laid again on the cell under it, so it never bends far from the sphere.
//!
//! What holds a place in the world outside its own `Transform` says how it
//! is carried ([`Carried`]) and is registered with [`CarryApp`].

use bevy::ecs::component::Mutable;
use bevy::ecs::entity_disabling::Disabled;
use bevy::math::DVec3;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use std::collections::HashMap;

use crate::actors::camera::Eye;
use crate::world::planet::{Globe, publish};

/// Metres from the origin past which the world is moved back under the eye:
/// an f32 there still places to half a millimetre.
pub const SHIFT_AT: f32 = 4_000.0;
/// The world is moved by whole steps of this, so every grid laid on it (the
/// ground's tiles, the street's spots, the sea's cells) moves by whole cells.
pub const STEP: f32 = 64.0;
/// Metres from the plane's middle past which the plane is laid again: there
/// it measures the planet a hundredth of a percent long, so what is drawn on
/// it lies within a centimetre of where the next plane draws it, 100 m off.
pub const LAY_AT: f64 = 60_000.0;
/// Metres up or down past which a place is carried whole with the world
/// rather than over the planet: the atmosphere's middle, the ball's.
const OVER_THE_PLANET: f32 = 1_000_000.0;

/// The world moved: the globe it was laid out by and the one it is now.
#[derive(Message, Clone, Copy, Debug)]
pub struct Rebased {
    pub from: Globe,
    pub to: Globe,
}

impl Rebased {
    fn relaid(&self) -> bool {
        self.from.lays != self.to.lays || !self.from.same_plane(&self.to)
    }

    /// From one planet to another: what was placed keeps its place in the
    /// world, home's left as it was until the world is laid on it again.
    fn crossed(&self) -> bool {
        self.from.body != self.to.body
    }

    /// From the world as first laid out, at home, to the world as it is.
    pub fn from_home(globe: &Globe) -> Self {
        Self {
            from: globe.at_home(),
            to: *globe,
        }
    }

    /// Where a place in the old world is in the new.
    pub fn place(&self, at: Vec3) -> Vec3 {
        if self.crossed() {
            return at;
        }
        if !self.relaid() || at.y.abs() > OVER_THE_PLANET {
            return self.whole(at);
        }
        self.to
            .back(self.from.out(at))
            .unwrap_or_else(|| self.whole(at))
    }

    /// The turn from the old world's axes to the new one's, about its new
    /// origin. Each world's up is its own plane's, so only the bearing turns.
    pub fn turn(&self) -> Quat {
        if !self.relaid() || self.crossed() {
            return Quat::IDENTITY;
        }
        let Some(origin) = self.from.back(self.to.out(Vec3::ZERO)) else {
            return Quat::IDENTITY;
        };
        let east = self.over(origin + Vec3::X * 100.0) - self.over(origin);
        Quat::from_rotation_y((-east.z).atan2(east.x))
    }

    fn over(&self, at: Vec3) -> Vec3 {
        self.to.back(self.from.out(at)).unwrap_or(at)
    }

    /// Radians the world turned about its up.
    pub fn yaw(&self) -> f32 {
        self.turn().to_euler(EulerRot::YXZ).0
    }

    /// How far the world moved, on the same plane: none if it was laid again.
    pub fn shift(&self) -> Option<Vec2> {
        (!self.relaid()).then(|| self.to.from_plane(self.from.plane(Vec3::ZERO)))
    }

    /// Whole cells of `side` metres the world moved on the same plane.
    pub fn cells(&self, side: f32) -> Option<IVec2> {
        self.shift().map(|by| (by / side).round().as_ivec2())
    }

    /// A way, a velocity, in the new world's axes: turned about up, or past
    /// the old world's horizon by the planet's own axes.
    pub fn way(&self, way: Vec3) -> Vec3 {
        if self.crossed() || self.relaid() && self.from.back(self.to.out(Vec3::ZERO)).is_none() {
            return self.to.turned(self.from.planetward(way));
        }
        self.turn() * way
    }

    /// The new world's x and z of a place on the ground.
    pub fn ground(&self, at: Vec2) -> Vec2 {
        self.place(Vec3::new(at.x, 0.0, at.y)).xz()
    }

    pub fn transform(&self, transform: &mut Transform) {
        transform.translation = self.place(transform.translation);
        transform.rotation = (self.turn() * transform.rotation).normalize();
    }

    /// Moved and turned as the origin was: for what lies far below or past the
    /// planet's side.
    fn whole(&self, at: Vec3) -> Vec3 {
        let ground = self.to.from_plane(self.from.plane(at));
        let origin = match self.relaid() {
            false => Vec3::new(ground.x, 0.0, ground.y),
            true => self
                .to
                .back(self.from.out(Vec3::ZERO))
                .map_or(Vec3::ZERO, |at| at.with_y(0.0)),
        };
        match self.relaid() {
            false => origin.with_y(at.y),
            true => origin + self.turn() * at,
        }
    }
}

/// Holds places in the world outside its `Transform`, and moves them with it.
pub trait Carried {
    fn carry(&mut self, by: &Rebased);
}

impl Carried for Vec3 {
    fn carry(&mut self, by: &Rebased) {
        *self = by.place(*self);
    }
}

impl Carried for Vec2 {
    fn carry(&mut self, by: &Rebased) {
        *self = by.ground(*self);
    }
}

impl Carried for Transform {
    fn carry(&mut self, by: &Rebased) {
        by.transform(self);
    }
}

impl Carried for Rect {
    fn carry(&mut self, by: &Rebased) {
        let (a, b) = (by.ground(self.min), by.ground(self.max));
        *self = Rect::from_corners(a, b);
    }
}

impl<T: Carried> Carried for Option<T> {
    fn carry(&mut self, by: &Rebased) {
        if let Some(held) = self {
            held.carry(by);
        }
    }
}

impl<T: Carried> Carried for Vec<T> {
    fn carry(&mut self, by: &Rebased) {
        for held in self {
            held.carry(by);
        }
    }
}

/// What is drawn for each key of a grid on the plane: kept as the world
/// shifts, since the keys are the plane's, and let go once the plane is laid
/// again, out with whatever replaces it ([`Shown::sweep`]).
pub struct Shown<K> {
    now: HashMap<K, Option<Entity>>,
    stale: Vec<Entity>,
}

impl<K> Default for Shown<K> {
    fn default() -> Self {
        Self {
            now: HashMap::new(),
            stale: Vec::new(),
        }
    }
}

impl<K> std::ops::Deref for Shown<K> {
    type Target = HashMap<K, Option<Entity>>;
    fn deref(&self) -> &Self::Target {
        &self.now
    }
}

impl<K> std::ops::DerefMut for Shown<K> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.now
    }
}

impl<K> Shown<K> {
    /// What was let go, despawned.
    pub fn sweep(&mut self, commands: &mut Commands) {
        for entity in self.stale.drain(..) {
            commands.entity(entity).despawn();
        }
    }
}

impl<K> Carried for Shown<K> {
    fn carry(&mut self, by: &Rebased) {
        if by.shift().is_none() {
            self.stale
                .extend(self.now.drain().filter_map(|(_, entity)| entity));
        }
    }
}

/// Every `T` carried with the world.
pub fn carry<T: Component<Mutability = Mutable> + Carried>(
    mut moved: MessageReader<Rebased>,
    mut held: Query<&mut T, Allow<Disabled>>,
) {
    for by in moved.read() {
        for mut held in &mut held {
            held.carry(by);
        }
    }
}

/// The `T` carried with the world.
pub fn carry_resource<T: Resource + Component<Mutability = Mutable> + Carried>(
    mut moved: MessageReader<Rebased>,
    held: Option<ResMut<T>>,
) {
    // Read even with nothing held: one put in later is placed in the world
    // as it is by then, and carried by a move it never saw would be moved
    // twice.
    let moves: Vec<Rebased> = moved.read().copied().collect();
    let Some(mut held) = held else {
        return;
    };
    for by in &moves {
        held.carry(by);
    }
}

/// A place out from the planet's middle the world is to be laid under next:
/// where the fighter comes down out of the air.
#[derive(Resource, Default)]
pub struct LayUnder(pub Option<DVec3>);

/// Run after the world is moved and before anything reads it: at the head of
/// a fixed step, so physics has the colliders where they now are before
/// anything casts a ray against them.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Rebase;

/// Left where it is when the world moves: what is not placed in it.
#[derive(Component, Default)]
pub struct Unmoored;

/// A material extension whose patterns are read from the world's origin.
pub trait Patterned: MaterialExtension {
    fn anchored(&mut self, globe: &Globe);
}

/// Every material drawn with `E` told where the world's origin now lies.
pub fn anchor_patterns<E: Patterned>(
    mut moved: MessageReader<Rebased>,
    mut materials: ResMut<Assets<ExtendedMaterial<StandardMaterial, E>>>,
) {
    let Some(by) = moved.read().last() else {
        return;
    };
    for (_, material) in materials.iter_mut() {
        material.extension.anchored(&by.to);
    }
}

pub trait CarryApp {
    fn carry<T: Component<Mutability = Mutable> + Carried>(&mut self) -> &mut Self;
    fn carry_resource<T: Resource + Component<Mutability = Mutable> + Carried>(
        &mut self,
    ) -> &mut Self;
    fn carry_patterns<E: Patterned>(&mut self) -> &mut Self;
}

impl CarryApp for App {
    fn carry<T: Component<Mutability = Mutable> + Carried>(&mut self) -> &mut Self {
        self.add_systems(FixedFirst, carry::<T>.in_set(Rebase).after(rebase))
    }

    fn carry_resource<T: Resource + Component<Mutability = Mutable> + Carried>(
        &mut self,
    ) -> &mut Self {
        self.add_systems(FixedFirst, carry_resource::<T>.in_set(Rebase).after(rebase))
    }

    fn carry_patterns<E: Patterned>(&mut self) -> &mut Self {
        self.add_systems(
            FixedFirst,
            anchor_patterns::<E>.in_set(Rebase).after(rebase),
        )
    }
}

/// The world it would move to, eye at `eye`: none while the eye is near.
pub fn next(globe: &Globe, eye: Vec3) -> Option<Globe> {
    if eye.xz().length() < SHIFT_AT {
        return None;
    }
    let shifted = globe.shifted((eye.xz() / STEP).round() * STEP);
    let way = globe.way(eye.with_y(0.0));
    // Coming back, the plane goes back to home's well before the island.
    let homeward = !globe.homely()
        && globe
            .from_home(way)
            .is_some_and(|home| home.length() < LAY_AT / 2.0);
    Some(match homeward || shifted.off_middle() > LAY_AT {
        true => laid_for(globe, way),
        false => shifted,
    })
}

/// The plane laid again under `way`: home's own while home is near, where
/// the island and its shore lie on the patterns, else the cell's under it.
fn laid_for(globe: &Globe, way: hexglobe::Way) -> Globe {
    if let Some(home) = globe.from_home(way).filter(|home| home.length() < LAY_AT) {
        let mut to = globe
            .at_home()
            .shifted((home.as_vec2() / STEP).round() * STEP)
            .patterned_after(globe);
        to.lays = globe.lays.wrapping_add(1);
        return to;
    }
    globe.laid_over(DVec3::from_array(way))
}

/// Moves the world back under the eye once it has gone far enough from the
/// origin, out of the air excepted: there the world is put out of sight and
/// the fighter's place is the planet's (`space`).
pub fn rebase(world: &mut World) {
    let Some(globe) = world.get_resource::<Globe>().copied() else {
        return;
    };
    if let Some(body) = world
        .get_resource_mut::<crate::world::space::Landfall>()
        .and_then(|mut asked| asked.0.take())
    {
        crate::world::space::land_on(world, globe, body);
        return;
    }
    if let Some(place) = world
        .get_resource_mut::<LayUnder>()
        .and_then(|mut asked| asked.0.take())
    {
        let place = globe.grounded(place) - globe.centre;
        move_to(world, laid_for(&globe, place.normalize().to_array()));
        return;
    }
    if world
        .get_resource::<crate::world::space::Space>()
        .is_some_and(|space| space.at.is_some())
    {
        return;
    }
    let Ok(eye) = world
        .query_filtered::<&GlobalTransform, With<Eye>>()
        .single(world)
        .map(GlobalTransform::translation)
    else {
        return;
    };
    if let Some(to) = next(&globe, eye) {
        move_to(world, to);
    }
}

/// Lays the world out by `to`, moving every placed thing with it.
pub fn move_to(world: &mut World, to: Globe) {
    let Some(from) = world.get_resource::<Globe>().copied() else {
        return;
    };
    let by = Rebased { from, to };
    let mut roots = world.query_filtered::<&mut Transform, (Moored, Allow<Disabled>)>();
    for mut transform in roots.iter_mut(world) {
        by.transform(&mut transform);
    }
    // And where they were last drawn, which is read before it is worked out
    // again this frame.
    let turn = by.turn();
    let mut drawn = world.query_filtered::<&mut GlobalTransform, (
        Without<Node>,
        Without<Unmoored>,
        Allow<Disabled>,
    )>();
    for mut global in drawn.iter_mut(world) {
        let (scale, rotation, translation) = global.to_scale_rotation_translation();
        *global = GlobalTransform::from(Transform {
            translation: by.place(translation),
            rotation: (turn * rotation).normalize(),
            scale,
        });
    }
    world.insert_resource(to);
    publish(to);
    world.write_message(by);
    info!(
        "anchor: the world moved, {:.0} m from the plane's middle{}",
        to.off_middle(),
        if by.relaid() { ", laid again" } else { "" }
    );
}

/// A root of what is placed in the world.
type Moored = (
    Without<ChildOf>,
    Without<Node>,
    Without<Camera2d>,
    Without<Unmoored>,
);

pub struct AnchorPlugin;

impl Plugin for AnchorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LayUnder>()
            .add_message::<Rebased>()
            .add_systems(FixedFirst, rebase.before(Rebase));
    }
}

/// An app whose world can be moved in a test: every schedule run on the
/// calling thread, where a test's own `planet::now` is kept.
#[cfg(test)]
pub(crate) fn test_app() -> App {
    use bevy::ecs::schedule::SingleThreadedExecutor;
    let mut app = App::new();
    app.add_plugins(AnchorPlugin)
        .insert_resource(Globe::starter());
    app.edit_schedule(FixedFirst, |s| {
        s.set_executor(SingleThreadedExecutor::new());
    });
    app.edit_schedule(Update, |s| {
        s.set_executor(SingleThreadedExecutor::new());
    });
    app
}

/// A move to `to`, by hand, as `rebase` would write it.
#[cfg(test)]
pub(crate) fn moved(app: &mut App, to: Globe) {
    move_to(app.world_mut(), to);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource)]
    struct Held(Vec3);

    impl Carried for Held {
        fn carry(&mut self, by: &Rebased) {
            self.0.carry(by);
        }
    }

    #[test]
    fn far_from_the_origin_everything_placed_moves_back_with_the_eye() {
        let mut app = test_app();
        app.insert_resource(Held(Vec3::new(5_050.0, 1.0, 0.0)))
            .carry_resource::<Held>();
        let eye = Transform::from_xyz(5_000.0, 10.0, 0.0);
        app.world_mut()
            .spawn((Eye, eye, GlobalTransform::from(eye)));
        let at = Transform::from_xyz(5_100.0, 0.0, -30.0);
        let root = app.world_mut().spawn((at, GlobalTransform::from(at))).id();
        let child = app
            .world_mut()
            .spawn((Transform::from_xyz(1.0, 0.0, 0.0), ChildOf(root)))
            .id();
        app.world_mut().run_schedule(FixedFirst);
        // 5,000 is 78 whole steps and a bit: the world moved 4,992 west.
        let world = app.world();
        let moved = |e: Entity| world.get::<Transform>(e).unwrap().translation;
        assert!(moved(root).distance(Vec3::new(108.0, 0.0, -30.0)) < 1e-3);
        assert_eq!(moved(child), Vec3::new(1.0, 0.0, 0.0));
        assert!(
            world
                .resource::<Held>()
                .0
                .distance(Vec3::new(58.0, 1.0, 0.0))
                < 1e-3
        );
        assert!((world.resource::<Globe>().off_middle() - 4_992.0).abs() < 1e-6);
    }

    #[test]
    fn far_out_and_back_the_world_is_laid_on_home_again() {
        let mut globe = Globe::starter();
        let east = Vec3::new(SHIFT_AT + 100.0, 0.0, 0.0);
        while globe.homely() {
            globe = next(&globe, east).unwrap();
        }
        let west = Vec3::new(-SHIFT_AT - 100.0, 0.0, 0.0);
        let mut steps = 0;
        while !globe.homely() {
            globe = next(&globe, west).unwrap();
            steps += 1;
            assert!(steps < 100);
        }
        let home = globe.to_home(Vec3::ZERO);
        assert!(
            home.length() < LAY_AT / 2.0 + SHIFT_AT as f64 * 2.0,
            "{home}"
        );
    }

    #[test]
    fn systems_after_a_move_read_the_ground_where_it_now_is() {
        #[derive(Resource, Default)]
        struct Read(f32);
        let mut app = test_app();
        app.init_resource::<Read>()
            .add_systems(Update, |mut read: ResMut<Read>| {
                read.0 = crate::world::terrain::height(0.0, 0.0);
            });
        let from = Globe::starter();
        let to = from.shifted(Vec2::new(6_400.0, -1_280.0));
        moved(&mut app, to);
        app.world_mut().run_schedule(Update);
        let there = crate::world::terrain::height_on(&from, 6_400.0, -1_280.0);
        assert!((app.world().resource::<Read>().0 - there).abs() < 1e-3);
    }

    #[test]
    fn a_resource_put_in_after_a_move_is_not_moved_by_it() {
        let mut app = test_app();
        app.carry_resource::<Held>();
        let to = Globe::starter().shifted(Vec2::new(STEP * 10.0, 0.0));
        moved(&mut app, to);
        app.world_mut().run_schedule(FixedFirst);
        app.insert_resource(Held(Vec3::new(3.0, 0.0, 0.0)));
        app.world_mut().run_schedule(FixedFirst);
        assert_eq!(app.world().resource::<Held>().0, Vec3::new(3.0, 0.0, 0.0));
    }

    #[test]
    fn a_plane_laid_again_on_the_same_cell_is_no_shift() {
        let from = Globe::starter();
        let mut to = from.shifted(Vec2::new(10.0, 3.0));
        to.lays += 1;
        let by = Rebased { from, to };
        assert_eq!(by.shift(), None);
        assert_eq!(by.cells(4.0), None);
        let at = Vec3::new(100.0, 2.0, -50.0);
        assert!((to.out(by.place(at)) - from.out(at)).length() < 1e-3);
    }

    #[test]
    fn a_plane_laid_again_far_out_neither_turns_nor_moves_the_patterns() {
        let far = Globe::starter().shifted(Vec2::new(LAY_AT as f32 + 5_000.0, -3_000.0));
        let eye = Vec3::new(40.0, 0.0, -25.0);
        let to = far.laid_under(eye);
        let by = Rebased { from: far, to };
        assert!(by.yaw().abs() < 1e-5, "{}", by.yaw());
        for at in [
            eye,
            eye + Vec3::new(300.0, 0.0, 0.0),
            eye + Vec3::new(0.0, 0.0, -800.0),
        ] {
            let was = at.xz().as_dvec2() + far.pattern_origin();
            let now = by.place(at).xz().as_dvec2() + to.pattern_origin();
            let off = at.distance(eye) as f64;
            assert!(was.distance(now) < 0.01 + off * 1.5e-4, "{at}: {was} {now}");
        }
    }

    /// Moved onto another planet, what was placed keeps its place in the
    /// world, and a way keeps its way along the planets' axes.
    #[test]
    fn onto_another_planet_places_stay_and_ways_keep_their_bearing() {
        use crate::world::space::{ochre_at, ochre_radius};
        let from = Globe::starter();
        let over = ochre_at() - ochre_at().normalize() * (ochre_radius() + 18_000.0);
        let to = from.landing(
            1,
            ochre_at(),
            ochre_radius(),
            crate::world::terrain::land::OCHRE,
            over,
        );
        let by = Rebased { from, to };
        let at = Vec3::new(812.0, 3_500.0, -90.0);
        assert_eq!(by.place(at), at);
        let way = Vec3::new(3.0, -1.0, 2.0);
        assert!(to.planetward(by.way(way)).distance(from.planetward(way)) < 1e-4);
    }

    #[test]
    fn near_the_origin_the_world_stays() {
        assert!(next(&Globe::starter(), Vec3::new(3_000.0, 50.0, -1_000.0)).is_none());
    }

    #[test]
    fn a_shift_moves_a_place_back_by_where_the_eye_was() {
        let from = Globe::starter();
        let eye = Vec3::new(4_100.0, 300.0, -250.0);
        let to = next(&from, eye).unwrap();
        assert!(to.same_plane(&from));
        let by = Rebased { from, to };
        // By whole steps: 4,096 east and 256 north.
        assert_eq!(by.shift(), Some(Vec2::new(-4_096.0, 256.0)));
        assert_eq!(by.cells(4.0), Some(IVec2::new(-1_024, 64)));
        assert!(by.place(eye).distance(Vec3::new(4.0, 300.0, 6.0)) < 1e-3);
        let there = Vec3::new(4_150.0, 2.0, -200.0);
        assert!(by.place(there).distance(Vec3::new(54.0, 2.0, 56.0)) < 1e-3);
        assert!((to.out(by.place(there)) - from.out(there)).length() < 1e-3);
        assert_eq!(by.turn(), Quat::IDENTITY);
    }

    #[test]
    fn far_from_the_middle_the_plane_is_laid_again_and_places_keep_their_spot() {
        let mut globe = Globe::starter();
        for _ in 0..(LAY_AT / SHIFT_AT as f64) as usize + 2 {
            globe = globe.shifted(Vec2::new(SHIFT_AT, 0.0));
        }
        assert!(globe.off_middle() > LAY_AT);
        let eye = Vec3::new(SHIFT_AT + 1.0, 500.0, 0.0);
        let to = next(&globe, eye).unwrap();
        assert_ne!(to.lays, globe.lays);
        assert!(to.off_middle() < 1_000.0);
        let by = Rebased { from: globe, to };
        let here = by.place(eye);
        assert!(here.xz().length() < 1.0, "{here}");
        assert!((here.y - 500.0).abs() < 0.5, "{here}");
        let there = eye + Vec3::new(300.0, 0.0, -120.0);
        assert!((to.out(by.place(there)) - globe.out(there)).length() < 0.01);
        assert!(by.way(Vec3::Y).distance(Vec3::Y) < 1e-6);
        let east = by.place(eye + Vec3::X * 100.0) - by.place(eye);
        assert!(by.way(Vec3::X).dot(east.normalize()) > 0.99999);
    }
}
