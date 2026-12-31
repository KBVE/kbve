//! What a pond's surface does when something moves through it: a warped arc
//! trailing whoever is wading, and a closed ring where something dropped in.
//! Both are cut off at the waterline like everything else drawn on water.
//!
//! The wake is paced like `scenery::footprints`, which is the same thing on dry
//! ground: one mark to a stride, and a tally that survives stopping so that
//! starting again does not restart mid-stride.

use bevy::asset::uuid_handle;
use bevy::ecs::system::SystemParam;
use bevy::mesh::{MeshTag, MeshVertexBufferLayoutRef};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use crate::GameSet;
use crate::actor::minion::Minion;
use crate::actor::player::{Character, Velocity};
use crate::iso;
use crate::iso::table::{Row, TABLE, Table};
use crate::world::chunk::TILE_SIZE;
use crate::world::wade::Wading;
use crate::world::water::{SCALE, Wet};

/// The quad a ring is drawn on, in world pixels a side.
const SPAN: f32 = 64.0;

/// Over the surface, which lies a hair over the floor every level is measured
/// from, and over a reflection laid on it.
const LIFT: f32 = 0.025;

/// World pixels walked between arcs. Shorter than the ring it replaced: an arc
/// is a length of a wave rather than a mark, and gaps in one read as bars.
const STRIDE: f32 = 9.0;

/// Seconds an arc lasts, how fast it opens in world pixels a second, how thick
/// it is, and how strongly it is drawn. Slow and short-lived: it is water
/// shouldered aside at walking pace, not something that fell in.
const WAKE_LIFE: f32 = 0.9;
const WAKE_SPEED: f32 = 9.0;
const WAKE_WIDTH: f32 = 1.3;
const WAKE_STRENGTH: f32 = 0.34;

/// How far round the back of a walker the arc reaches, as the cosine of the
/// angle from straight behind them, and how far its crest is warped off a
/// circle in world pixels.
const WAKE_ARC: f32 = -0.25;
const WAKE_WARP: f32 = 3.0;

/// The same four for a ring left by something dropping in, which opens faster,
/// further and brighter, and holds its circle better.
const SPLASH_LIFE: f32 = 1.5;
const SPLASH_SPEED: f32 = 17.0;
const SPLASH_WIDTH: f32 = 1.6;
const SPLASH_STRENGTH: f32 = 0.5;
const SPLASH_WARP: f32 = 1.1;

/// Ripples drawn at once: an army fording a river lays hundreds a second, and
/// each is blended over what is under it.
const MOST: usize = 160;

/// Seconds after which the clock the shader reads starts over: `Time`'s own
/// default, which nothing here changes.
const CLOCK_WRAP: f32 = 3600.0;

/// World pixels from the camera past which nobody's wake is laid, as far as
/// the cards deal sprites.
const FAR: f32 = 2.0 * crate::actor::camera::ONLINE_VIEW;

const _: () = assert!(WAKE_LIFE * WAKE_SPEED < SPAN / 2.0);
const _: () = assert!(SPLASH_LIFE * SPLASH_SPEED < SPAN / 2.0);

/// Something struck the surface at a point rather than moving through it: a
/// leaf settling on it, or a slime coming down out of a bound. `force` scales
/// how hard, with one being a body-sized thing falling.
#[derive(Message)]
pub struct Splash {
    pub at: Vec2,
    pub force: f32,
}

/// Something that does not walk cut through the surface at `at` going
/// `heading`, as a cart's wheel rolling through a pond does: the arc a wader
/// leaves, laid where it is known to have been cut.
#[derive(Message)]
pub struct Stirred {
    pub at: Vec2,
    pub heading: Vec2,
}

/// Every ripple on the water of one mask: when it was made, how it opens and
/// which way it faces are its row of [`iso::table`], read by its [`MeshTag`].
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct RippleMaterial {
    #[texture(0)]
    #[sampler(1)]
    mask: Handle<Image>,
    #[texture(2, sample_type = "u_int")]
    table: Handle<Image>,
}

impl Material for RippleMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Put together at startup: the view's constants go in front of the source.
const SHADER: Handle<Shader> = uuid_handle!("5f0c2b7e-91d4-4a63-b8e5-7d3a6c1e2f90");

#[derive(Resource)]
struct Rings(Handle<Mesh>);

/// One [`RippleMaterial`] a mask.
#[derive(Resource, Default)]
struct Ponds(HashMap<AssetId<Image>, Handle<RippleMaterial>>);

/// Distance walked since the last arc, per walker.
#[derive(Component, Default)]
struct Wake {
    since_last: f32,
}

#[derive(Component)]
struct Ripple {
    remaining: f32,
    /// Its row of the table.
    slot: u32,
}

pub struct RipplePlugin;

impl Plugin for RipplePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<RippleMaterial>::default())
            .init_resource::<Ponds>()
            .add_message::<Splash>()
            .add_message::<Stirred>()
            .add_systems(Startup, build)
            .add_systems(
                Update,
                (
                    stir,
                    cut,
                    struck,
                    fade,
                    drain.run_if(resource_changed::<Wet>),
                )
                    .in_set(GameSet::Present),
            );
    }
}

fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut shaders: ResMut<Assets<Shader>>,
    mut ripples: ResMut<Assets<RippleMaterial>>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(
            format!(
                "{}const TABLE_WIDE: u32 = {}u;\n\
                 const WAKE_WIDTH: f32 = {WAKE_WIDTH:?};\nconst WAKE_ARC: f32 = {WAKE_ARC:?};\n\
                 const WAKE_WARP: f32 = {WAKE_WARP:?};\nconst SPLASH_WIDTH: f32 = {SPLASH_WIDTH:?};\n\
                 const SPLASH_WARP: f32 = {SPLASH_WARP:?};\nconst MASK_SCALE: f32 = {SCALE:?};\n\
                 const CLOCK_WRAP: f32 = {CLOCK_WRAP:?};\n{}",
                iso::shader_constants(),
                iso::table::WIDE,
                include_str!("ripple.wesl")
            ),
            "rareicon/world/ripple.wesl",
        ),
    );
    let side = SPAN / TILE_SIZE as f32;
    let rings = meshes.add(Plane3d::default().mesh().size(side, side));
    // Drawn once under the cover: compiled on the first step into water, the
    // first wake held its frame.
    crate::rehearse::stage(
        &mut commands,
        rehearsing.as_deref(),
        rings.clone(),
        ripples.add(RippleMaterial {
            mask: Handle::default(),
            table: TABLE,
        }),
    );
    commands.insert_resource(Rings(rings));
}

/// A ripple as it is laid.
struct Laid {
    at: Vec2,
    /// Which way the walker was going, zero for something that fell in.
    heading: Vec2,
    life: f32,
    speed: f32,
    strength: f32,
}

impl Laid {
    fn wake(at: Vec2, heading: Vec2) -> Self {
        Self {
            at,
            heading,
            life: WAKE_LIFE,
            speed: WAKE_SPEED,
            strength: WAKE_STRENGTH,
        }
    }

    fn splash(at: Vec2, force: f32) -> Self {
        Self {
            at,
            heading: Vec2::ZERO,
            life: SPLASH_LIFE,
            speed: SPLASH_SPEED * force,
            strength: SPLASH_STRENGTH * force,
        }
    }

    /// `corner` is its mask's, in world pixels: chunks of open sea share a
    /// mask, so it cannot be the material's.
    fn row(&self, now: f32, corner: Vec2) -> Row {
        [
            now,
            self.life,
            self.speed,
            self.strength,
            self.heading.x,
            self.heading.y,
            corner.x,
            corner.y,
        ]
        .map(f32::to_bits)
    }
}

/// Everything both kinds share: the water test, the row, the material, the
/// quad.
#[derive(SystemParam)]
struct Surface<'w, 's> {
    commands: Commands<'w, 's>,
    time: Res<'w, Time>,
    rings: Res<'w, Rings>,
    wet: Res<'w, Wet>,
    ponds: ResMut<'w, Ponds>,
    ripples: ResMut<'w, Assets<RippleMaterial>>,
    table: ResMut<'w, Table>,
    live: Query<'w, 's, (), With<Ripple>>,
}

impl Surface<'_, '_> {
    /// How many more may be laid.
    fn room(&self) -> usize {
        MOST.saturating_sub(self.live.iter().count())
    }

    fn disturb(&mut self, room: &mut usize, laid: Laid) {
        if *room == 0 {
            return;
        }
        let Some((mask, corner, _)) = self.wet.mask_at(laid.at) else {
            return;
        };
        let Some(slot) = self.table.take() else {
            return;
        };
        *room -= 1;

        // Wrapped, as the shader's clock is.
        let now = self.time.elapsed_secs_wrapped();
        self.table.write(slot, laid.row(now, corner));
        let ripples = &mut self.ripples;
        let material = self
            .ponds
            .0
            .entry(mask.id())
            .or_insert_with(|| ripples.add(RippleMaterial { mask, table: TABLE }))
            .clone();
        self.commands.spawn((
            Ripple {
                remaining: laid.life,
                slot,
            },
            Mesh3d(self.rings.0.clone()),
            MeshMaterial3d(material),
            MeshTag::new(slot),
            // Its middle on a whole screen texel, which the shader measures its
            // pixels from: they land on the screen's.
            Transform::from_translation(
                iso::on_the_grid(iso::scene(laid.at / TILE_SIZE as f32, 0.0)) + Vec3::Y * LIFT,
            ),
        ));
    }
}

fn stir(
    mut surface: Surface,
    mut walkers: Query<
        (
            Entity,
            &Transform,
            &Velocity,
            Option<&Wading>,
            Option<&mut Wake>,
        ),
        Or<(With<Character>, With<Minion>)>,
    >,
    looking: Query<&crate::actor::camera::CameraAnchor>,
) {
    let mut room = surface.room();
    let looking = looking.iter().next().map(|anchor| anchor.0);
    for (who, transform, velocity, wading, wake) in &mut walkers {
        let Some(mut wake) = wake else {
            surface.commands.entity(who).insert(Wake::default());
            continue;
        };

        let travelled = velocity.0.length() * surface.time.delta_secs();
        if travelled <= 0.0 {
            // The tally is kept, so stopping and starting again does not lay an
            // arc at once.
            continue;
        }

        wake.since_last += travelled;
        if wake.since_last < STRIDE {
            continue;
        }
        // One arc a call even where a long frame covered two strides: the
        // second would open out of the first.
        wake.since_last -= STRIDE;

        let far = looking.is_some_and(|looking| {
            looking.distance_squared(transform.translation.truncate()) > FAR * FAR
        });
        if far || !wading.is_some_and(Wading::wet) {
            continue;
        }
        // In the water's own directions, which is what the shader measures the
        // arc in.
        let heading = velocity.0.normalize_or(Vec2::NEG_Y);

        surface.disturb(
            &mut room,
            // Where they stand is where the surface crosses them: the bed is
            // sunk under them, not the water raised up them.
            Laid::wake(transform.translation.truncate(), heading),
        );
    }
}

/// Arcs from whatever rolled through.
fn cut(mut surface: Surface, mut stirred: MessageReader<Stirred>) {
    let mut room = surface.room();
    for stir in stirred.read() {
        let heading = stir.heading.normalize_or(Vec2::NEG_Y);
        surface.disturb(&mut room, Laid::wake(stir.at, heading));
    }
}

/// Rings from whatever fell in. Sent from where the falling is known — a leaf
/// settling, a slime landing — because nothing here can tell a body that came
/// down from one that walked in.
fn struck(mut surface: Surface, mut splashes: MessageReader<Splash>) {
    let mut room = surface.room();
    for splash in splashes.read() {
        // Capped at one: the ring has to have faded before it runs off the edge
        // of the quad it is drawn on, and speed is what would carry it there.
        let force = splash.force.clamp(0.1, 1.0);
        surface.disturb(&mut room, Laid::splash(splash.at, force));
    }
}

/// The shader fades a ring on its own clock; this is only what clears it away
/// once there is nothing left of it to draw.
fn fade(
    mut commands: Commands,
    time: Res<Time>,
    mut table: ResMut<Table>,
    mut ripples: Query<(Entity, &mut Ripple)>,
) {
    for (who, mut ripple) in &mut ripples {
        ripple.remaining -= time.delta_secs();
        if ripple.remaining <= 0.0 {
            table.give(ripple.slot);
            commands.entity(who).despawn();
        }
    }
}

/// Lets go of the materials, and so the masks, of water no longer surfaced.
fn drain(wet: Res<Wet>, mut ponds: ResMut<Ponds>) {
    ponds
        .0
        .retain(|mask, _| wet.masks().any(|held| held == *mask));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::camera::CameraAnchor;

    const HERE: Vec2 = Vec2::new(8.0, 8.0);
    const NEAR: Vec2 = Vec2::new(HERE.x + FAR - 1.0, HERE.y);
    const BEYOND: Vec2 = Vec2::new(HERE.x + FAR + 1.0, HERE.y);

    fn pond() -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<RippleMaterial>>()
            .init_resource::<Table>()
            .init_resource::<Ponds>()
            .insert_resource(Rings(Handle::default()))
            .insert_resource(Wet::flooded([HERE, NEAR, BEYOND]))
            .add_message::<Splash>()
            .add_message::<Stirred>();
        app
    }

    /// A walker who covers more than a stride every [`second`].
    fn wader(app: &mut App, at: Vec2, depth: f32) {
        let mut wading = Wading::touching(crate::world::wade::SOLE);
        wading.depth = depth;
        app.world_mut().spawn((
            Character,
            Transform::from_translation(at.extend(0.0)),
            Velocity(Vec2::X * STRIDE * 1.5),
            wading,
            Wake::default(),
        ));
    }

    fn second(app: &mut App) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(1));
        app.update();
    }

    fn live(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<(), With<Ripple>>()
            .iter(app.world())
            .count()
    }

    #[test]
    fn an_army_fording_lays_no_more_arcs_than_the_most() {
        let mut app = pond();
        app.add_systems(Update, stir);
        for _ in 0..MOST + 40 {
            wader(&mut app, HERE, 5.0);
        }
        second(&mut app);
        assert_eq!(live(&mut app), MOST);
        second(&mut app);
        assert_eq!(live(&mut app), MOST, "arcs already out were not counted");
    }

    #[test]
    fn ripples_on_one_mask_share_a_material_and_hold_a_row_each() {
        let mut app = pond();
        app.add_systems(Update, stir);
        for _ in 1..MOST {
            wader(&mut app, HERE, 5.0);
        }
        // Another chunk of the same mask, as the open sea's are.
        wader(&mut app, NEAR, 5.0);
        second(&mut app);
        assert_eq!(app.world().resource::<Assets<RippleMaterial>>().len(), 1);
        let slots: std::collections::HashSet<_> = app
            .world_mut()
            .query::<(&Ripple, &MeshTag)>()
            .iter(app.world())
            .map(|(ripple, tag)| {
                assert_eq!(ripple.slot, tag.value);
                ripple.slot
            })
            .collect();
        assert_eq!(slots.len(), MOST);
    }

    #[test]
    fn a_row_says_where_its_own_chunks_mask_lies() {
        let mut app = pond();
        app.add_systems(Update, struck);
        for at in [HERE, NEAR] {
            app.world_mut().write_message(Splash { at, force: 0.5 });
        }
        second(&mut app);
        let rows: Vec<_> = app
            .world_mut()
            .query::<&Ripple>()
            .iter(app.world())
            .map(|ripple| ripple.slot)
            .collect();
        let mut rows: Vec<_> = rows
            .into_iter()
            .map(|slot| {
                app.world()
                    .resource::<Table>()
                    .row(slot)
                    .map(f32::from_bits)
            })
            .collect();
        rows.sort_by(|a, b| a[6].total_cmp(&b[6]));
        let wet = app.world().resource::<Wet>();
        for (row, at) in rows.iter().zip([HERE, NEAR]) {
            let (_, corner, _) = wet.mask_at(at).unwrap();
            let (speed, strength) = (SPLASH_SPEED * 0.5, SPLASH_STRENGTH * 0.5);
            assert_eq!(
                *row,
                [
                    1.0,
                    SPLASH_LIFE,
                    speed,
                    strength,
                    0.0,
                    0.0,
                    corner.x,
                    corner.y
                ]
            );
        }
        assert_eq!(rows.len(), 2);
    }

    /// Twin of the shader's.
    fn age_at(clock: f32, start: f32) -> f32 {
        let age = clock - start;
        if age < 0.0 { age + CLOCK_WRAP } else { age }
    }

    #[test]
    fn a_ripple_ages_on_across_the_clocks_wrap() {
        let mut app = pond();
        app.add_systems(Update, struck);
        let wrap = app.world().resource::<Time>().wrap_period();
        assert_eq!(wrap.as_secs_f32(), CLOCK_WRAP);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(wrap - std::time::Duration::from_millis(1500));
        app.world_mut().write_message(Splash {
            at: HERE,
            force: 1.0,
        });
        second(&mut app);
        let slot = app
            .world_mut()
            .query::<&Ripple>()
            .single(app.world())
            .unwrap()
            .slot;
        let start = f32::from_bits(app.world().resource::<Table>().row(slot)[0]);
        assert_eq!(start, CLOCK_WRAP - 0.5);
        second(&mut app);
        let clock = app.world().resource::<Time>().elapsed_secs_wrapped();
        assert_eq!(clock, 0.5, "the clock did not wrap");
        assert_eq!(age_at(clock, start), 1.0);

        let shader = include_str!("ripple.wesl");
        for line in [
            "let age = clock - start;",
            "return select(age, age + CLOCK_WRAP, age < 0.0);",
            "let age = age_at(globals.time, in.ring.x);",
        ] {
            assert!(shader.contains(line), "the shader no longer reads {line:?}");
        }
    }

    #[test]
    fn a_spent_ripple_hands_its_row_back() {
        let mut app = pond();
        app.add_systems(Update, (struck, fade).chain());
        for _ in 0..3 {
            app.world_mut().write_message(Splash {
                at: HERE,
                force: 1.0,
            });
            second(&mut app);
        }
        second(&mut app);
        second(&mut app);
        assert_eq!(live(&mut app), 0);
        let mut table = app.world_mut().resource_mut::<Table>();
        let free = std::iter::from_fn(|| table.take()).count();
        assert_eq!(free, iso::table::HELD as usize);
    }

    #[test]
    fn water_no_longer_surfaced_lets_its_material_go() {
        let mut app = pond();
        app.add_systems(
            Update,
            (struck, drain.run_if(resource_changed::<Wet>)).chain(),
        );
        app.world_mut().write_message(Splash {
            at: HERE,
            force: 1.0,
        });
        second(&mut app);
        assert_eq!(app.world().resource::<Ponds>().0.len(), 1);
        app.insert_resource(Wet::default());
        second(&mut app);
        assert!(app.world().resource::<Ponds>().0.is_empty());
    }

    #[test]
    fn a_ripple_gone_makes_room_for_another() {
        let mut app = pond();
        app.add_systems(Update, fade);
        let spawned: Vec<_> = (0..MOST)
            .map(|_| {
                let slot = app.world_mut().resource_mut::<Table>().take().unwrap();
                app.world_mut()
                    .spawn(Ripple {
                        remaining: 0.5,
                        slot,
                    })
                    .id()
            })
            .collect();
        app.world_mut()
            .get_mut::<Ripple>(spawned[0])
            .unwrap()
            .remaining = 5.0;
        second(&mut app);
        assert_eq!(live(&mut app), 1, "a spent ripple is still drawn");
        app.add_systems(Update, stir);
        for _ in 0..MOST {
            wader(&mut app, HERE, 5.0);
        }
        second(&mut app);
        assert_eq!(live(&mut app), MOST, "the one still out takes a place");
    }

    #[test]
    fn wheels_and_splashes_are_held_to_the_most() {
        let mut app = pond();
        app.add_systems(Update, cut);
        for _ in 0..MOST + 40 {
            app.world_mut().write_message(Stirred {
                at: HERE,
                heading: Vec2::X,
            });
        }
        second(&mut app);
        assert_eq!(live(&mut app), MOST);

        let mut app = pond();
        app.add_systems(Update, struck);
        for _ in 0..MOST + 40 {
            app.world_mut().write_message(Splash {
                at: HERE,
                force: 1.0,
            });
        }
        second(&mut app);
        assert_eq!(live(&mut app), MOST);
    }

    #[test]
    fn nobody_far_from_the_camera_leaves_a_wake() {
        let laid = |looking: Vec2, walker: Vec2| {
            let mut app = pond();
            app.add_systems(Update, stir);
            app.world_mut().spawn(CameraAnchor(looking));
            wader(&mut app, walker, 5.0);
            second(&mut app);
            live(&mut app)
        };
        assert_eq!(laid(HERE, NEAR), 1);
        assert_eq!(laid(HERE, BEYOND), 0);
        assert_eq!(laid(BEYOND, BEYOND), 1, "the far pond is not one");
    }

    #[test]
    fn nobody_on_dry_ground_leaves_a_wake() {
        let mut app = pond();
        app.add_systems(Update, stir);
        wader(&mut app, HERE, 0.0);
        second(&mut app);
        assert_eq!(live(&mut app), 0);
    }
}
