//! What a figure cannot walk through: the props stood about the world. A
//! figure is a capsule carried a step off its feet and slid along whatever it
//! meets; it stands on the higher of the ground and any prop's top under it,
//! and climbs what is too high to step onto but not too high to reach.
//!
//! Only the props are solid to a figure. The terrain is the ground under it,
//! read from `terrain::height`; a capsule cast against the terrain's own mesh
//! caught on every slope it walked up.

use avian3d::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::world::anchor::{Carried, Rebased};

#[derive(PhysicsLayer, Default, Clone, Copy, Debug)]
pub enum Layer {
    #[default]
    Default,
    /// Rocks, pillars, trunks: what a figure is slid along and stands on.
    Prop,
    /// Every figure's own capsule: what another figure is slid along, and
    /// never stood on.
    Figure,
}

/// A figure's girth.
pub const RADIUS: f32 = 0.3;
/// Highest a figure steps up onto without climbing: what its capsule, carried
/// this far off its feet, passes over.
pub const STEP: f32 = 0.35;
/// Highest a figure can climb onto.
pub const CLIMB: f32 = 2.2;
/// Highest over its feet a figure in the air catches a ledge: its hands, up.
pub const LEDGE: f32 = 2.6;
/// How far under a ledge a figure hanging from it has its feet: its hands
/// are 1.8 m over them at the start of Quaternius's `ClimbLedge`.
pub const HANG: f32 = 1.8;
/// How far under it a floor is still found from inside something solid.
const UNDERFOOT: f32 = 1.0;
/// How far past its girth a figure looks ahead for a top to climb onto.
pub const AHEAD: f32 = 0.35;
/// The capsule's length between its two caps: with them, a figure 1.8 m tall
/// once carried [`STEP`] off its feet.
const LENGTH: f32 = 1.8 - STEP - 2.0 * RADIUS;

/// What a prop is made solid with: static, on the [`Layer::Prop`] layer.
pub fn prop(collider: Collider) -> impl Bundle {
    (
        RigidBody::Static,
        collider,
        CollisionLayers::new(Layer::Prop, LayerMask::ALL),
    )
}

/// On a figure: its capsule, which every other figure is slid along and its
/// own slide passes through.
#[derive(Component, Clone, Copy, Debug)]
pub struct Body(pub Entity);

/// Makes `figure` solid to every other figure: its capsule, on a child where
/// the figure's own slide casts one, on the [`Layer::Figure`] layer and
/// touching nothing, so it is only ever met by another's slide and never
/// pushes a crate.
pub fn embody(commands: &mut Commands, figure: Entity) {
    let body = commands
        .spawn((
            Collider::capsule(RADIUS, LENGTH),
            CollisionLayers::new(Layer::Figure, LayerMask::NONE),
            Transform::from_xyz(0.0, STEP + RADIUS + LENGTH / 2.0, 0.0),
            ChildOf(figure),
        ))
        .id();
    commands
        .entity(figure)
        .insert((RigidBody::Kinematic, Body(body)));
}

/// How a figure gets up onto a top `rise` metres above its feet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// A knee-high step, up and over.
    Step,
    /// A waist- to chest-high top, pulled up onto.
    Climb1m,
    /// Overhead, hauled up onto.
    Climb2m,
    /// Caught in the air, hung from, and pulled up onto.
    Ledge,
}

impl Reach {
    /// The way up onto a top `rise` above the feet, if it can be got onto at
    /// all: below [`STEP`] it is walked onto, past [`CLIMB`] it cannot be.
    pub fn for_rise(rise: f32) -> Option<Self> {
        match rise {
            r if r < STEP => None,
            r if r < 0.6 => Some(Self::Step),
            r if r < 1.4 => Some(Self::Climb1m),
            r if r <= CLIMB => Some(Self::Climb2m),
            _ => None,
        }
    }

    /// Seconds it takes: the length of its clip, Quaternius's `StepUp`,
    /// `ClimbUp_1m` and `ClimbUp_2m`, so each plays at its own pace.
    pub fn seconds(self) -> f32 {
        match self {
            Self::Step => 0.667,
            // The mannequin's mantle, from its hands on the ledge to stood.
            Self::Climb1m => 1.0,
            Self::Climb2m => 1.3,
            Self::Ledge => 0.633,
        }
    }

    /// Of its time, how long the body crouches before it starts up: the
    /// two-metre climb gathers itself for its first four frames.
    fn gathering(self) -> f32 {
        match self {
            Self::Climb2m => 0.1,
            _ => 0.0,
        }
    }
}

/// A climb under way: from where, onto where, how, and how far through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Climb {
    pub from: Vec3,
    pub to: Vec3,
    pub reach: Reach,
    pub since: f32,
}

impl Climb {
    /// Where the feet are `since` seconds in: up first, over the edge after,
    /// so the body clears the top before it goes onto it.
    pub fn at(&self) -> Vec3 {
        let t = (self.since / self.reach.seconds()).clamp(0.0, 1.0);
        // A ledge is caught first: the body swung in under it to hang, then
        // pulled up from there.
        let from = match self.reach {
            Reach::Ledge => {
                let hang = Vec3::new(self.from.x, self.to.y - HANG, self.from.z);
                let caught = (t / CATCH).clamp(0.0, 1.0);
                if caught < 1.0 {
                    return self.from.lerp(hang, caught);
                }
                hang
            }
            _ => self.from,
        };
        let t = match self.reach {
            Reach::Ledge => (t - CATCH) / (1.0 - CATCH),
            _ => t,
        };
        let ease = |t: f32| {
            let t = t.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let gather = self.reach.gathering();
        let t = ((t - gather) / (1.0 - gather)).max(0.0);
        // The step and the climbs carry their root up and along together,
        // evenly, as Quaternius's root-motion clips do: any other path and
        // the legs stepped onto a top the body was not at. A ledge's pull is
        // all up, and over the edge only once clear of it.
        if self.reach == Reach::Climb1m {
            return self.mantled();
        }
        let (up, over) = match self.reach {
            Reach::Ledge => (ease(t / 0.75), ease((t - 0.35) / 0.65)),
            _ => (t, t),
        };
        let xz = from.xz().lerp(self.to.xz(), over);
        Vec3::new(xz.x, from.y + (self.to.y - from.y) * up, xz.y)
    }

    pub fn done(&self) -> bool {
        self.since >= self.reach.seconds()
    }

    /// Where the feet are in a mantle: where the sequence's own root is,
    /// which the body is drawn about. Up by its share of the rise, and as
    /// far short of the top as it is, once that is nearer than where the
    /// figure began: the sequence begins further off than a figure held by
    /// the ledge stands.
    fn mantled(&self) -> Vec3 {
        let step = MANTLE_EVERY;
        let at = (self.since / step).clamp(0.0, (MANTLE.len() - 1) as f32);
        let (a, b) = (
            MANTLE[at.floor() as usize],
            MANTLE[(at.ceil() as usize).min(MANTLE.len() - 1)],
        );
        let (short, up) = (
            a.0 + (b.0 - a.0) * at.fract(),
            a.1 + (b.1 - a.1) * at.fract(),
        );
        let along = self.to.xz() - self.from.xz();
        let run = along.length();
        let xz = self.to.xz() - along.normalize_or_zero() * short.min(run);
        Vec3::new(
            xz.x,
            self.from.y + (self.to.y - self.from.y) * up / MANTLE_RISE,
            xz.y,
        )
    }
}

/// The root of the mannequin's one-metre mantle from 0.4 s into it, its
/// hands on the ledge, every fifteenth of a second to stood: metres short of
/// where it ends, and metres up. As Blender measured it off the sequence.
/// The root is put up onto the ledge in a fifth of a second while the body
/// about it rises evenly, so any other path and the body is not where it is
/// drawn.
const MANTLE_EVERY: f32 = 1.0 / 15.0;
const MANTLE_RISE: f32 = 1.03;
const MANTLE: [(f32, f32); 16] = [
    (0.866, 0.0),
    (0.801, 0.029),
    (0.737, 0.255),
    (0.672, 0.646),
    (0.608, 0.967),
    (0.545, 1.03),
    (0.476, 1.03),
    (0.399, 1.03),
    (0.319, 1.03),
    (0.240, 1.03),
    (0.160, 1.03),
    (0.093, 1.03),
    (0.043, 1.03),
    (0.014, 1.03),
    (0.004, 1.03),
    (0.0, 1.03),
];

/// Of a ledge climb's time, how long the catch takes: the clip hangs still
/// for its first fifth before it pulls up.
const CATCH: f32 = 0.2;

/// The props, as a figure meets them.
#[derive(SystemParam)]
pub struct Solids<'w, 's> {
    slide: MoveAndSlide<'w, 's>,
    grounds: Option<Res<'w, Grounds>>,
}

/// Where figures may go, on the ground's plan: first the land, which runs
/// everywhere, then whatever else stands to be walked on (the city's decks),
/// each a rectangle in the world.
#[derive(Resource, Clone, Debug)]
pub struct Grounds(pub Vec<Rect>);

impl Default for Grounds {
    fn default() -> Self {
        let edge = f32::MAX / 4.0;
        Self(vec![Rect::new(-edge, -edge, edge, edge)])
    }
}

impl Carried for Grounds {
    fn carry(&mut self, by: &Rebased) {
        for deck in self.0.iter_mut().skip(1) {
            deck.carry(by);
        }
    }
}

impl Grounds {
    /// `to`, if it lies on a deck, or on the land from off every deck; else
    /// held to the deck `from` is on, or to the land: the land lies under
    /// the decks' plan, and a figure on one is not let off its edge.
    pub fn keep(&self, from: Vec2, to: Vec2) -> Vec2 {
        let Some((land, decks)) = self.0.split_first() else {
            return to;
        };
        if decks.iter().any(|deck| deck.contains(to)) {
            return to;
        }
        let held = match decks.iter().find(|deck| deck.contains(from)) {
            Some(deck) => deck,
            None if land.contains(to) => return to,
            None => land,
        };
        to.clamp(held.min, held.max)
    }
}

impl Solids<'_, '_> {
    fn filter() -> SpatialQueryFilter {
        SpatialQueryFilter::from_mask(Layer::Prop)
    }

    /// Where a figure going from `from` to `to` may end: see [`Grounds::keep`].
    pub fn keep(&self, from: Vec2, to: Vec2) -> Vec2 {
        match &self.grounds {
            Some(grounds) => grounds.keep(from, to),
            None => Grounds::default().keep(from, to),
        }
    }

    /// Where a figure with its feet at `feet` gets to going `velocity` over the
    /// ground for `dt`: along it, or slid along whatever prop or other figure
    /// is in the way, its own [`Body`] passed through.
    pub fn slide(&self, feet: Vec3, velocity: Vec2, dt: f32, own: Option<&Body>) -> Vec2 {
        if velocity == Vec2::ZERO {
            return feet.xz();
        }
        let filter = SpatialQueryFilter::from_mask([Layer::Prop, Layer::Figure])
            .with_excluded_entities(own.map(|b| b.0));
        self.moved(feet, velocity, dt, &filter)
    }

    /// Where a figure with its feet at `feet` gets to on the way to `to`:
    /// there, or short of the prop in its way. Other figures are passed
    /// through.
    pub fn past(&self, feet: Vec3, to: Vec2) -> Vec2 {
        let way = to - feet.xz();
        if way == Vec2::ZERO {
            return to;
        }
        self.moved(feet, way, 1.0, &Self::filter())
    }

    fn moved(&self, feet: Vec3, velocity: Vec2, dt: f32, filter: &SpatialQueryFilter) -> Vec2 {
        let body = Collider::capsule(RADIUS, LENGTH);
        let middle = feet + Vec3::Y * (STEP + RADIUS + LENGTH / 2.0);
        let out = self.slide.move_and_slide(
            &body,
            middle,
            Quat::IDENTITY,
            Vec3::new(velocity.x, 0.0, velocity.y),
            std::time::Duration::from_secs_f32(dt.max(0.0)),
            &MoveAndSlideConfig::default(),
            filter,
            |_| MoveAndSlideHitResponse::Accept,
        );
        out.position.xz()
    }

    /// Whether a figure can stand with its feet at `feet`: a top under most
    /// of where it stands, and room for its body over it. The top found a
    /// step ahead of a figure may be a rail's or a lip's, a hand's width of
    /// it, with a wall behind: climbed onto, the figure was put in that wall
    /// and thrown back off, in the air, where it caught the next such ledge
    /// up and went up a stack of them.
    pub fn stands(&self, feet: Vec3) -> bool {
        let under = [Vec2::ZERO, Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y]
            .into_iter()
            .filter(|off| {
                self.top(feet.xz() + *off * RADIUS * 0.8, feet.y + STEP)
                    .is_some_and(|top| (feet.y - top).abs() <= STEP)
            })
            .count();
        let body = Collider::capsule(RADIUS, LENGTH);
        let middle = feet + Vec3::Y * (STEP + RADIUS + LENGTH / 2.0);
        under >= 4
            && self
                .slide
                .spatial_query
                .shape_intersections(&body, middle, Quat::IDENTITY, &Self::filter())
                .is_empty()
    }

    /// Whether there is room for a figure's body with its feet at `feet`,
    /// whatever it stands on there.
    pub fn room(&self, feet: Vec3) -> bool {
        let body = Collider::capsule(RADIUS, LENGTH);
        let middle = feet + Vec3::Y * (STEP + RADIUS + LENGTH / 2.0);
        self.slide
            .spatial_query
            .shape_intersections(&body, middle, Quat::IDENTITY, &Self::filter())
            .is_empty()
    }

    /// Whether a prop stands between two points.
    pub fn between(&self, from: Vec3, to: Vec3) -> bool {
        let Ok(way) = Dir3::new(to - from) else {
            return false;
        };
        let reach = from.distance(to);
        let hit = self
            .slide
            .spatial_query
            .cast_ray(from, way, reach, true, &Self::filter());
        hit.is_some()
    }

    /// Whether a figure with its feet at `feet` has room over its head up to
    /// `top`, to climb onto something that high: under a ceiling, the top
    /// looked for over it was the floor above, and the figure was climbed
    /// up through the ceiling onto it, a deck up.
    pub fn headroom(&self, feet: Vec3, top: f32) -> bool {
        !self.between(feet + Vec3::Y * 1.0, Vec3::new(feet.x, top + 0.5, feet.z))
    }

    /// The top of whatever prop is under `at`, no higher than `under`.
    pub fn top(&self, at: Vec2, under: f32) -> Option<f32> {
        let from = Vec3::new(at.x, under, at.y);
        let props = &self.slide.spatial_query;
        let cast = |filter| props.cast_ray(from, Dir3::NEG_Y, CLIMB + 50.0, true, &filter);
        let hit = cast(Self::filter())?;
        if hit.distance > 0.0 {
            return Some(under - hit.distance);
        }
        // Looked for from inside something solid: what that stands on.
        let inside = props.point_intersections(from, &Self::filter());
        let hit = cast(Self::filter().with_excluded_entities(inside))?;
        (hit.distance <= UNDERFOOT).then_some(under - hit.distance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_figure_on_a_deck_over_the_land_is_held_to_the_deck() {
        let grounds = Grounds(vec![
            Rect::new(-1_000.0, -1_000.0, 1_000.0, 1_000.0),
            Rect::new(100.0, -10.0, 120.0, 10.0),
        ]);
        let on_deck = Vec2::new(119.0, 0.0);
        assert_eq!(
            grounds.keep(on_deck, Vec2::new(121.0, 0.0)),
            Vec2::new(120.0, 0.0)
        );
        let ashore = Vec2::new(300.0, 0.0);
        assert_eq!(
            grounds.keep(ashore, Vec2::new(301.0, 0.0)),
            Vec2::new(301.0, 0.0)
        );
    }

    #[test]
    fn a_figure_keeps_to_the_grounds_and_drops_off_a_decks_edge() {
        let grounds = Grounds(vec![
            Rect::new(-10.0, -10.0, 10.0, 10.0),
            Rect::new(100.0, -10.0, 120.0, 10.0),
        ]);
        let on_island = Vec2::new(9.0, 0.0);
        assert_eq!(
            grounds.keep(on_island, Vec2::new(12.0, 0.0)),
            Vec2::new(10.0, 0.0)
        );
        let on_deck = Vec2::new(119.0, 0.0);
        assert_eq!(
            grounds.keep(on_deck, Vec2::new(118.0, 0.0)),
            Vec2::new(118.0, 0.0)
        );
        assert_eq!(
            grounds.keep(on_deck, Vec2::new(121.0, 0.0)),
            Vec2::new(120.0, 0.0)
        );
        // Off everywhere: held to the first ground.
        assert_eq!(
            grounds.keep(Vec2::new(50.0, 0.0), Vec2::new(51.0, 0.0)),
            Vec2::new(10.0, 0.0)
        );
    }

    #[test]
    fn what_is_stepped_climbed_or_too_high() {
        assert_eq!(Reach::for_rise(0.2), None, "walked onto");
        assert_eq!(Reach::for_rise(0.5), Some(Reach::Step));
        assert_eq!(Reach::for_rise(1.0), Some(Reach::Climb1m));
        assert_eq!(Reach::for_rise(1.8), Some(Reach::Climb2m));
        assert_eq!(Reach::for_rise(3.2), None, "a pillar is too high");
    }

    #[test]
    fn a_climb_starts_where_it_was_and_ends_on_top() {
        let climb = Climb {
            from: Vec3::new(0.0, 1.0, 0.0),
            to: Vec3::new(0.0, 2.0, -0.6),
            reach: Reach::Climb1m,
            since: 0.0,
        };
        assert_eq!(climb.at(), climb.from);
        let done = Climb {
            since: Reach::Climb1m.seconds(),
            ..climb
        };
        assert!(done.done());
        assert!(done.at().distance(climb.to) < 1e-5);
    }

    #[test]
    fn a_mantle_is_up_before_it_is_over() {
        let climb = Climb {
            from: Vec3::ZERO,
            to: Vec3::new(0.0, 1.0, -0.65),
            reach: Reach::Climb1m,
            since: 0.3,
        };
        let at = climb.at();
        assert!(at.y > 0.9 && at.z > -0.15, "{at}");
    }

    #[test]
    fn a_climb_rises_and_goes_along_together_as_its_clip_does() {
        let climb = Climb {
            from: Vec3::ZERO,
            to: Vec3::new(0.0, 1.0, -0.6),
            reach: Reach::Climb2m,
            since: Reach::Climb2m.seconds() * 0.55,
        };
        let at = climb.at();
        assert!(
            (at.y - 0.5).abs() < 1e-5 && (at.z + 0.3).abs() < 1e-5,
            "{at}"
        );
    }

    #[test]
    fn a_ledge_is_cleared_before_it_is_gone_onto() {
        let from = Vec3::ZERO;
        let to = Vec3::new(0.0, 2.5, -0.6);
        for i in 0..=100 {
            let at = Climb {
                from,
                to,
                reach: Reach::Ledge,
                since: i as f32 / 100.0 * Reach::Ledge.seconds(),
            }
            .at();
            let over = (at.z / to.z).clamp(0.0, 1.0);
            if over > 0.3 {
                assert!(at.y > 2.0, "went onto the top below it at {i}: {at}");
            }
        }
    }

    #[test]
    fn a_climb_moves_by_steps_not_jumps() {
        let mut last = None;
        for i in 0..=120 {
            let at = Climb {
                from: Vec3::ZERO,
                to: Vec3::new(0.0, 2.0, -0.6),
                reach: Reach::Climb2m,
                since: i as f32 / 60.0,
            }
            .at();
            if let Some(last) = last {
                assert!(at.distance(last) < 0.1, "jumped at frame {i}");
            }
            last = Some(at);
        }
    }

    #[test]
    fn the_capsule_stands_a_step_off_the_feet_and_a_body_tall() {
        let bottom = STEP;
        let top = STEP + 2.0 * RADIUS + LENGTH;
        assert!((top - 1.8).abs() < 1e-5);
        assert!(bottom > 0.0);
    }

    // -- against avian itself: props in a world, met by a figure's capsule.

    use bevy::ecs::system::RunSystemOnce;

    fn world_with(props: Vec<(Vec3, Collider)>) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            bevy::asset::AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::default(),
        ))
        // Each update a sixtieth, so the physics' fixed step runs on each.
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f32(1.0 / 60.0),
        ));
        // As `App::run` would: avian's diagnostics are added as its plugins
        // finish, and without them its systems refuse to run.
        app.finish();
        app.cleanup();
        for (at, collider) in props {
            app.world_mut()
                .spawn((Transform::from_translation(at), prop(collider)));
        }
        for _ in 0..5 {
            app.update();
        }
        app
    }

    /// Where a figure at `feet` going `velocity` is after `seconds` of
    /// sixtieths.
    fn walked(app: &mut App, feet: Vec3, velocity: Vec2, seconds: f32) -> Vec2 {
        let steps = (seconds * 60.0) as usize;
        app.world_mut()
            .run_system_once(move |solids: Solids| {
                let mut at = feet;
                for _ in 0..steps {
                    let to = solids.slide(at, velocity, 1.0 / 60.0, None);
                    at = Vec3::new(to.x, feet.y, to.y);
                }
                at.xz()
            })
            .unwrap()
    }

    /// A pillar 0.8 m square and 3.2 m tall, its near face 1.6 m north.
    fn pillar() -> (Vec3, Collider) {
        (Vec3::new(0.0, 1.6, -2.0), Collider::cuboid(0.8, 3.2, 0.8))
    }

    /// A low ledge in the open is climbed; the floor over a ceiling is not.
    #[test]
    fn a_figure_does_not_climb_through_a_ceiling_onto_the_floor_above() {
        let ceiling = (Vec3::new(0.0, 2.3, 0.0), Collider::cuboid(6.0, 0.2, 6.0));
        let mut app = world_with(vec![ceiling]);
        let (open, under) = app
            .world_mut()
            .run_system_once(|solids: Solids| {
                (
                    solids.headroom(Vec3::new(10.0, 0.0, 0.0), 2.0),
                    solids.headroom(Vec3::ZERO, 2.4),
                )
            })
            .unwrap();
        assert!(open, "nothing over it in the open");
        assert!(!under, "climbed through the ceiling");
    }

    #[test]
    fn a_figure_walked_into_a_pillar_stops_at_its_face() {
        let mut app = world_with(vec![pillar()]);
        let at = walked(&mut app, Vec3::ZERO, Vec2::new(0.0, -2.0), 2.0);
        let face = -2.0 + 0.4 + RADIUS;
        assert!(at.y > face - 0.05, "went into it: {at}");
        assert!(at.y < face + 0.1, "stopped short: {at}");
    }

    #[test]
    fn a_figure_walked_at_a_pillar_slantwise_slides_along_it() {
        let mut app = world_with(vec![pillar()]);
        let mut at = Vec3::new(-0.2, 0.0, 0.0);
        let mut slid = false;
        for _ in 0..120 {
            let was = at;
            let to = walked(&mut app, at, Vec2::new(0.5, -2.0), 1.0 / 60.0);
            at = Vec3::new(to.x, 0.0, to.y);
            let outside = Vec2::new(at.x.abs() - 0.4, (at.z + 2.0).abs() - 0.4).max(Vec2::ZERO);
            let inside = outside.length() < RADIUS - 0.02;
            assert!(!inside, "went into it at {at}");
            // Held at the face, it goes along it faster than it was asked to.
            if (at.z - was.z).abs() < 0.005 && at.x - was.x > 0.5 / 60.0 {
                slid = true;
            }
        }
        assert!(slid, "never slid along the face");
        assert!(at.z < -2.0, "never got past it: {at}");
    }

    #[test]
    fn a_figure_walks_clear_of_what_is_not_in_its_way() {
        let mut app = world_with(vec![pillar()]);
        let at = walked(
            &mut app,
            Vec3::new(2.0, 0.0, 0.0),
            Vec2::new(0.0, -2.0),
            1.0,
        );
        assert!((at - Vec2::new(2.0, -2.0)).length() < 0.05, "{at}");
    }

    #[test]
    fn a_figure_passes_over_a_rock_lower_than_a_step_and_finds_its_top() {
        let rock = (Vec3::new(0.0, 0.1, -1.5), Collider::cuboid(1.0, 0.2, 1.0));
        let mut app = world_with(vec![rock]);
        let at = walked(&mut app, Vec3::ZERO, Vec2::new(0.0, -2.0), 0.75);
        assert!(at.y < -1.4, "a knee-high rock stopped it: {at}");
        let top = app
            .world_mut()
            .run_system_once(move |solids: Solids| solids.top(at, STEP + 0.05))
            .unwrap();
        assert!(top.is_some_and(|top| (top - 0.2).abs() < 0.02), "{top:?}");
    }

    #[test]
    fn a_figure_inside_a_counter_still_has_the_floor_under_it() {
        let floor = (Vec3::Y * -0.1, Collider::cuboid(20.0, 0.2, 20.0));
        let counter = (Vec3::Y * 0.5, Collider::cuboid(2.0, 1.0, 2.0));
        let mut app = world_with(vec![floor, counter]);
        let (feet, high) = app
            .world_mut()
            .run_system_once(|solids: Solids| {
                (
                    solids.top(Vec2::ZERO, STEP + 0.05),
                    solids.top(Vec2::ZERO, 0.0),
                )
            })
            .unwrap();
        assert!(feet.is_some_and(|top| top.abs() < 1e-3), "{feet:?}");
        assert!(high.is_none_or(|top| top <= 0.0));
    }

    #[test]
    fn a_top_too_high_to_step_onto_is_not_stood_on() {
        let mut app = world_with(vec![pillar()]);
        let top = app
            .world_mut()
            .run_system_once(|solids: Solids| solids.top(Vec2::new(0.0, -2.0), STEP + 0.05))
            .unwrap();
        assert_eq!(top, None, "stood on a pillar from its foot");
        let from_above = app
            .world_mut()
            .run_system_once(|solids: Solids| solids.top(Vec2::new(0.0, -2.0), CLIMB + 2.0))
            .unwrap();
        assert!(
            from_above.is_some_and(|top| (top - 3.2).abs() < 0.02),
            "{from_above:?}"
        );
    }

    #[test]
    fn a_ledge_is_caught_hung_from_and_pulled_up_onto() {
        let climb = Climb {
            from: Vec3::new(0.0, 1.0, 0.0),
            to: Vec3::new(0.0, 3.2, -0.65),
            reach: Reach::Ledge,
            since: 0.0,
        };
        let at = |t: f32| {
            Climb {
                since: t * Reach::Ledge.seconds(),
                ..climb
            }
            .at()
        };
        assert_eq!(at(0.0), climb.from);
        assert!(
            (at(CATCH).y - (3.2 - HANG)).abs() < 1e-5,
            "not hanging: {}",
            at(CATCH)
        );
        assert!(at(1.0).distance(climb.to) < 1e-5);
        let mut last = at(0.0);
        for i in 1..=100 {
            let now = at(i as f32 / 100.0);
            assert!(now.distance(last) < 0.2, "jumped at {i}");
            last = now;
        }
    }

    #[test]
    fn a_figure_is_slid_along_another_and_through_its_own_body() {
        let mut app = world_with(vec![]);
        let stood = app
            .world_mut()
            .spawn(Transform::from_xyz(0.0, 0.0, -2.0))
            .id();
        let walker = app.world_mut().spawn(Transform::default()).id();
        app.world_mut()
            .run_system_once(move |mut commands: Commands| {
                embody(&mut commands, stood);
                embody(&mut commands, walker);
            })
            .unwrap();
        for _ in 0..5 {
            app.update();
        }
        let own = *app.world().get::<Body>(walker).unwrap();
        let at = app
            .world_mut()
            .run_system_once(move |solids: Solids| {
                let mut at = Vec3::ZERO;
                for _ in 0..120 {
                    let to = solids.slide(at, Vec2::new(0.0, -2.0), 1.0 / 60.0, Some(&own));
                    at = Vec3::new(to.x, 0.0, to.y);
                }
                at
            })
            .unwrap();
        let apart = at.xz().distance(Vec2::new(0.0, -2.0));
        assert!(
            apart > 2.0 * RADIUS - 0.05,
            "walked into the other: {apart} apart"
        );
        assert!(at.z < -0.5, "held by its own body: {at}");
    }

    #[test]
    fn a_figure_is_never_stood_on() {
        let mut app = world_with(vec![]);
        let stood = app.world_mut().spawn(Transform::default()).id();
        app.world_mut()
            .run_system_once(move |mut commands: Commands| embody(&mut commands, stood))
            .unwrap();
        for _ in 0..5 {
            app.update();
        }
        let top = app
            .world_mut()
            .run_system_once(|solids: Solids| solids.top(Vec2::ZERO, 2.5))
            .unwrap();
        assert_eq!(top, None, "a head was taken for a rock");
    }
}
