//! The airship, drawn. Where it is comes from [`rareicon_world::transport::airship`], off
//! the world's clock, so every player sees it at the same mast. It is a sprite
//! like any other and the isometric cards stand it up; all this owns is how
//! high that puts it on screen and which of its thirty-two renders faces the
//! way it is going. Its shadow is the shown canvas's, beside the clouds'.
//!
//! The stern wings flap, so they are a second sprite over the hull: rendered on
//! their own with the hull held out, cropped, and packed with an
//! `airship.wings` saying where each facing's crop sits in the hull's cell.
//!
//! Over water it is shown again in it, a quad a layer, by `airship.wesl`.

use crate::iso::Sprite;
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use bevy::sprite::Anchor;

use crate::GameSet;
use crate::actor::memao::STACK;
use crate::iso::packed::{self, Layout, Packed, show};
use crate::iso::{self, Indexed, Overhead};
use crate::world::chunk::{CHUNK_SPAN, ChunkCoord, TILE_SIZE};
use crate::world::clock::Clock;
use crate::world::water::Wet;
use rareicon_world::transport::vehicle::{Pose, Run};

/// Each layer as `pack_indexed.py` packs it: `<base>.wings` and its sheets,
/// `<base>-<n>.idx`, of indices into the one palette.
const HULL: &str = "airship/hull";
const WINGS: &str = "airship/wings";
const PALETTE: &str = "airship/palette.png";
/// What of the ship is drawn apart from the hull, cropped and packed as the
/// wings are: the rail nearer the camera, in front of whoever is aboard, and
/// each gate, the one behind them and the one in front; and the envelope over
/// their heads, which the hull alone drew behind them. A gate is drawn while
/// the ship flies and left off while it is tied up, the rail open to the
/// tower's gangway.
const OVERLAYS: [(&str, bool, f32); 4] = [
    ("airship/gates_back", true, 0.0),
    ("airship/fore", false, FORE),
    ("airship/gates_fore", true, FORE),
    ("airship/envelope", false, FORE),
];

/// How much nearer the camera the near rail is drawn than the hull, in scene
/// units: past whoever is aboard, who are drawn a little in front of the hull.
const FORE: f32 = 0.8;
/// The ship from underneath, as the water shows it: rendered turned over under
/// a level plane, at half the size, and laid out as the upright sheets are.
const UNDERSIDE: &str = "airship/reflection.png";
const UNDERSIDE_WINGS: &str = "airship/reflection_wings.png";
const UNDERSIDE_LAYOUT: &str = "airship/reflection.wings";
const CELL: u32 = 1280;
/// Art pixels to a world pixel, as the kit draws: rendered at twice the
/// world's density and drawn at half the size, so its planks and rails are
/// as fine as the stone and boards round it.
const DENSITY: f32 = 2.0;
/// The cell as the world measures it.
const SEEN: f32 = CELL as f32 / DENSITY;

/// Rendered bow toward the camera first, then turning clockwise as seen from
/// above, a thirty-second of a turn each: south, then west at eight, north at
/// sixteen and east at twenty-four. Sixteen was a visible jump at this size.
const FACINGS: u32 = rareicon_world::transport::airship::FACINGS;
/// Square rather than one row, as wide as WebGL2 promises a texture can be
/// and no wider: six of these is 3840.
const COLUMNS: u32 = 6;

/// Pixels of art between the ground and the bottom of the cell tied up, at
/// the cell's density: the deck is 452 pixels up the cell and has to come
/// level with a tower's, four storeys of three tiles up. Aloft it is raised
/// by the world's height for it, so a body aboard is drawn on its deck.
const MOORED: f32 = 18.0;
/// Pixels of art between the ground and the bottom of the cell with the deck
/// `up` tiles above where it ties up: as far up the screen as the view tilts
/// that height.
fn raised(up: f32) -> f32 {
    MOORED + up * (iso::view() * Vec3::Y).y * iso::K * DENSITY
}

/// How high the ship's picture is carried off its foot, in world pixels: what
/// it and every part of it is drawn as near the camera for, so a ship over a
/// body on the ground is drawn over it rather than under its feet, and so
/// whoever is aboard is drawn among its layers at the same height.
pub fn aloft(up: f32) -> f32 {
    raised(up) / DENSITY
}

/// How far above its feet the middle of a body is, in scene units.
const BODY_MIDDLE: f32 = 0.8;

/// Where the player is, for what of a ship over them to be seen through, and
/// nothing while they are aboard one: their own ship stays solid round them.
fn under(
    player: Query<
        (&Transform, Option<&rareicon_world::structures::Storey>),
        With<crate::actor::player::Player>,
    >,
    mut globals: ResMut<iso::globals::Globals>,
) {
    let under = player.single().map_or(Vec4::ZERO, |(at, storey)| {
        let world = at.translation.truncate();
        let storey = storey
            .copied()
            .unwrap_or_else(|| rareicon_world::structures::storey_at(world));
        if storey == rareicon_world::structures::Storey::ABOARD {
            return Vec4::ZERO;
        }
        (iso::standing_on(world, storey) + iso::view() * Vec3::Y * BODY_MIDDLE).extend(1.0)
    });
    iso::globals::Globals::set(&mut globals, iso::globals::Slot::Under, under);
}

/// Which pose, by index into the layout's `poses`, through one beat: level, up,
/// level, down.
const FLAP: [usize; 4] = [1, 0, 1, 2];
/// Seconds a pose is held. Slow, for wings this size.
pub(crate) const BEAT: f32 = 0.22;

/// Seconds into the wings' beat, for a ship whose beat is kept by whoever
/// shows it rather than by the world's clock: the museum's, which slows,
/// pauses and steps it.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
pub struct Beating(pub f32);

/// The reflection's, as a figure's in `world::reflect`, so a ship over a pond
/// is shown by it as faintly as the person on the bank.
const STRENGTH: f32 = 0.38;
const TINT: f32 = 0.55;
/// Art pixels a row of the reflection is pulled sideways at most, and how fast.
const SWAY: f32 = 10.0;
const SWAY_SPEED: f32 = 0.9;
/// Sort distance a layer: the wings' reflection is drawn first, and the hull's
/// is kept from showing through it.
const RANK_STEP: f32 = 0.001;

/// The chunks a reflection is cut from, around the one its middle lands in.
/// Each has a water mask of its own and a reflection this size crosses a
/// chunk's edge almost wherever it lies; one mask cut it off in a straight line
/// across open water.
const AROUND: [IVec2; 9] = [
    IVec2::new(-1, -1),
    IVec2::new(0, -1),
    IVec2::new(1, -1),
    IVec2::new(-1, 0),
    IVec2::new(0, 0),
    IVec2::new(1, 0),
    IVec2::new(-1, 1),
    IVec2::new(0, 1),
    IVec2::new(1, 1),
];

/// True on the first frame the realm's ground can be asked after, and never again.
fn launch_due(mut done: Local<bool>) -> bool {
    if *done || !crate::world::ground_ready() || !rareicon_world::warm::ROUTES.done() {
        return false;
    }
    *done = true;
    true
}

const SHADER: Handle<Shader> = uuid_handle!("8d3e5a17-6c92-4b0f-a1e4-2f7b9c0d6e35");

pub struct AirshipPlugin;

impl Plugin for AirshipPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Reflection>::default())
            .add_systems(Startup, (compile, rehearse))
            // Once the ground is: a ship's mooring is found on it.
            .add_systems(
                Update,
                (rareicon_world::transport::vehicle::spawn, launch)
                    .chain()
                    .run_if(launch_due),
            )
            .add_systems(
                Update,
                (steer, sail, (flap, overlay))
                    .chain()
                    .in_set(GameSet::Simulate),
            )
            .add_systems(PostUpdate, mirror.in_set(iso::Placing))
            .add_systems(Update, under.in_set(GameSet::Present));
    }
}

/// A ship's reflection drawn once under the cover, so its pipeline is
/// compiled there: compiled on the frame the first ship came over water, it
/// held one 0.7 s.
fn rehearse(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut reflections: ResMut<Assets<Reflection>>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
) {
    let material = reflections.add(Reflection {
        cell: Vec4::ZERO,
        shape: Vec4::ZERO,
        pond: Vec4::ZERO,
        sway: Vec4::ZERO,
        sheet: assets.load(UNDERSIDE),
        mask: Handle::default(),
        rank: Vec4::ZERO,
        core: Vec4::ZERO,
    });
    crate::rehearse::stage(
        &mut commands,
        rehearsing.as_deref(),
        meshes.add(unit()),
        material,
    );
}

#[derive(Component)]
struct Airship {
    facing: usize,
    /// Pixels of art between its foot and the bottom of its cell.
    lift: f32,
    /// The hull's reflection, a quad for each chunk `AROUND`, then the wings'.
    shown_in_water: Vec<Entity>,
    underside: Handle<Layout>,
    underside_wings: Handle<Image>,
    hull: Packed,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, PartialEq)]
pub(crate) struct Reflection {
    /// Origin in `xy`, size in `zw`, in texture coordinates.
    #[uniform(0)]
    cell: Vec4,
    /// Across and down from the foot in `xy`, size in `zw`, in art pixels.
    #[uniform(0)]
    shape: Vec4,
    /// The mask's corner in world `xy`, one world pixel in its coordinates in
    /// `z`, and how strongly to draw at all in `w`.
    #[uniform(0)]
    pond: Vec4,
    #[uniform(0)]
    sway: Vec4,
    #[texture(4)]
    #[sampler(5)]
    sheet: Handle<Image>,
    #[texture(6)]
    #[sampler(7)]
    mask: Handle<Image>,
    #[uniform(0)]
    rank: Vec4,
    /// The chunk this quad draws in, in world: its mask reaches over the edge
    /// into the next one's, which draws there itself.
    #[uniform(0)]
    core: Vec4,
}

impl Material for Reflection {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    /// As a figure's layers in `world::reflect`: outermost first and writing
    /// depth, or the hull shows through the wings and doubles where they cross.
    fn depth_bias(&self) -> f32 {
        -self.rank.x * RANK_STEP
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_write_enabled = Some(true);
        }
        Ok(())
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(
            format!(
                "{}{}",
                iso::shader_constants(),
                include_str!("airship.wesl")
            ),
            "rareicon/transport/airship.wesl",
        ),
    );
}

/// The unit square the shader stretches to a layer's shape.
fn unit() -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
    )
    .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]))
}

#[derive(Component)]
struct Wings(Packed);

#[derive(Component)]
struct Overlay {
    packed: Packed,
    /// A gate, left off while the ship is tied up.
    gate: bool,
}

fn launch(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut reflections: ResMut<Assets<Reflection>>,
    ships: Query<(Entity, &Run), Without<Airship>>,
) {
    for (ship, run) in &ships {
        if !matches!(run, Run::Airship(_)) {
            continue;
        }
        let _ = dress(&mut commands, &assets, &mut meshes, &mut reflections, ship);
    }
}

/// The airship's pictures on the vehicle the world launched: the hull, the
/// wings over it and its reflection a quad a chunk, which stand apart from
/// it and are what it returns.
pub(crate) fn dress(
    commands: &mut Commands,
    assets: &AssetServer,
    meshes: &mut Assets<Mesh>,
    reflections: &mut Assets<Reflection>,
    ship: Entity,
) -> Vec<Entity> {
    let palette = Indexed(assets.load(PALETTE));
    let wings = commands
        .spawn((
            Wings(Packed::new(assets, WINGS)),
            Sprite::default(),
            palette.clone(),
            // A layer in front of the hull at the same foot. What of the wings
            // the hull hides was cut out when they were rendered.
            Transform::from_xyz(0.0, 0.0, STACK),
            Visibility::Hidden,
        ))
        .id();
    let overlays: Vec<Entity> = OVERLAYS
        .into_iter()
        .map(|(base, gate, nearer)| {
            commands
                .spawn((
                    Overlay {
                        packed: Packed::new(assets, base),
                        gate,
                    },
                    Sprite::default(),
                    palette.clone(),
                    // Over the hull and under the wings, as they were rendered.
                    Transform::from_xyz(0.0, 0.0, STACK / 2.0),
                    iso::Nearer(nearer),
                    Visibility::Hidden,
                ))
                .id()
        })
        .collect();
    let unit = meshes.add(unit());
    let mut shown_in_water = Vec::new();
    let underside_wings = assets.load(UNDERSIDE_WINGS);
    for (sheet, rank) in [
        (assets.load(UNDERSIDE), 0.0),
        (underside_wings.clone(), 1.0),
    ] {
        for _ in AROUND {
            shown_in_water.push(
                commands
                    .spawn((
                        Mesh3d(unit.clone()),
                        MeshMaterial3d(reflections.add(Reflection {
                            cell: Vec4::ZERO,
                            shape: Vec4::ZERO,
                            pond: Vec4::ZERO,
                            sway: Vec4::ZERO,
                            sheet: sheet.clone(),
                            mask: Handle::default(),
                            rank: Vec4::new(rank, 0.0, 0.0, 0.0),
                            core: Vec4::ZERO,
                        })),
                        Transform::default(),
                        Visibility::Hidden,
                        // Drawn far down the screen from its own place, which is the
                        // ship's foot.
                        NoFrustumCulling,
                    ))
                    .id(),
            );
        }
    }
    commands
        .entity(ship)
        .insert((
            Airship {
                facing: 0,
                lift: 0.0,
                shown_in_water: shown_in_water.clone(),
                underside: assets.load(UNDERSIDE_LAYOUT),
                underside_wings,
                hull: Packed::new(assets, HULL),
            },
            Sprite::default(),
            iso::Floored(0.0),
            iso::Aloft(0.0),
            palette,
            // Raised by its anchor, not its position: the cards stand a sprite on
            // the ground where its position is, so a higher position would fly it
            // north instead of up. `sail` sets both.
            Anchor::BOTTOM_CENTER,
            Transform::default(),
        ))
        .add_child(wings)
        .add_children(&overlays);
    shown_in_water
}

/// Every vehicle where its run has it by the world's clock.
fn steer(clock: Res<Clock>, mut vehicles: Query<(&Run, &mut Pose)>) {
    for (run, mut pose) in &mut vehicles {
        pose.set_if_neq(run.pose(clock.0));
    }
}

fn sail(
    mut overhead: ResMut<Overhead>,
    camera: Query<&crate::actor::camera::CameraAnchor>,
    assets: Res<AssetServer>,
    layouts: Res<Assets<Layout>>,
    mut ships: Query<(
        &mut Airship,
        &Pose,
        &mut Transform,
        &mut Sprite,
        &mut Anchor,
        &mut iso::Floored,
        &mut iso::Aloft,
    )>,
) {
    // The ground shades one craft at a time: the one nearest the camera.
    let looking = camera.iter().next().map_or(Vec2::ZERO, |anchor| anchor.0);
    let mut nearest: Option<(f32, Vec2, f32)> = None;
    for (mut ship, pose, mut at, mut sprite, mut anchor, mut floored, mut aloft) in &mut ships {
        at.translation = pose.at.extend(at.translation.z);
        floored.set_if_neq(iso::Floored(pose.floor));
        let high = self::aloft(pose.up);
        if aloft.0 != high {
            aloft.0 = high;
        }
        ship.lift = raised(pose.up);
        ship.facing = facing(Vec2::from_angle(rareicon_world::transport::airship::drawn(
            pose.heading,
        )));
        let (facing, lift) = (ship.facing, ship.lift);
        if let Some((sheet, rect, raised)) = ship.hull.cut(&assets, &layouts, facing, |_| 0, lift) {
            show(&mut sprite, &mut anchor, sheet, rect, raised, DENSITY);
        }
        let away = pose.at.distance_squared(looking);
        if nearest.is_none_or(|(was, ..)| away < was) {
            nearest = Some((away, pose.at, pose.heading));
        }
    }
    // Out of sight it shades nothing, and named anyway it rewrote the one
    // material every building is drawn with on every frame it flew.
    let wanted = nearest
        .filter(|(away, ..)| *away < crate::actor::camera::ONLINE_VIEW.powi(2))
        .map(|(_, at, heading)| (at, heading));
    if overhead.0 != wanted {
        overhead.0 = wanted;
    }
}

/// The pose of the beat, cut from its facing's window and raised by its anchor
/// to where that window sits in the hull's cell.
fn flap(
    time: Res<Time>,
    assets: Res<AssetServer>,
    layouts: Res<Assets<Layout>>,
    ships: Query<(&Airship, Option<&Beating>)>,
    mut wings: Query<(
        &mut Wings,
        &ChildOf,
        &mut Sprite,
        &mut Anchor,
        &mut Visibility,
    )>,
) {
    for (mut wings, parent, mut sprite, mut anchor, mut shown) in &mut wings {
        let Ok((ship, beating)) = ships.get(parent.parent()) else {
            continue;
        };
        let beat = beat(&time, beating);
        let posed = |layout: &Layout| pose(beat, layout);
        let Some((sheet, rect, raised)) =
            wings
                .0
                .cut(&assets, &layouts, ship.facing, posed, ship.lift)
        else {
            continue;
        };
        show(&mut sprite, &mut anchor, sheet, rect, raised, DENSITY);
        if *shown != Visibility::Inherited {
            *shown = Visibility::Inherited;
        }
    }
}

/// Each overlay cut from its facing's window, and a gate shut while the ship
/// flies and open while it is tied up at a tower.
fn overlay(
    assets: Res<AssetServer>,
    layouts: Res<Assets<Layout>>,
    ships: Query<(&Airship, &Pose)>,
    mut overlays: Query<(
        &mut Overlay,
        &ChildOf,
        &mut Sprite,
        &mut Anchor,
        &mut Visibility,
    )>,
) {
    for (mut overlay, parent, mut sprite, mut anchor, mut shown) in &mut overlays {
        let Ok((ship, pose)) = ships.get(parent.parent()) else {
            continue;
        };
        let Some((sheet, rect, raised)) =
            overlay
                .packed
                .cut(&assets, &layouts, ship.facing, |_| 0, ship.lift)
        else {
            continue;
        };
        show(&mut sprite, &mut anchor, sheet, rect, raised, DENSITY);
        let wanted = match overlay.gate && pose.tied.is_some() {
            true => Visibility::Hidden,
            false => Visibility::Inherited,
        };
        if *shown != wanted {
            *shown = wanted;
        }
    }
}

fn beat(time: &Time, beating: Option<&Beating>) -> usize {
    let secs = beating.map_or_else(|| time.elapsed_secs(), |beating| beating.0);
    (secs / BEAT) as usize % FLAP.len()
}

fn pose(beat: usize, layout: &Layout) -> usize {
    FLAP[beat].min(layout.poses.len().saturating_sub(1))
}

/// Each layer's reflection kept on the water under the ship, showing what the
/// ship is: its facing, and the wings' pose of the beat. Hidden where there is
/// no water to show it.
#[allow(clippy::type_complexity)]
fn mirror(
    time: Res<Time>,
    wet: Res<Wet>,
    images: Res<Assets<Image>>,
    layouts: Res<Assets<Layout>>,
    ships: Query<(&Airship, &iso::Floored, &GlobalTransform, Option<&Beating>)>,
    mut reflections: ResMut<Assets<Reflection>>,
    looking: Query<&crate::actor::camera::CameraAnchor>,
    mut quads: Query<(&MeshMaterial3d<Reflection>, &mut Transform, &mut Visibility)>,
) {
    let half = SEEN / 2.0;
    let looking = looking.iter().next().map(|anchor| anchor.0);
    for (ship, floored, at, beating) in &ships {
        let here = at.translation().truncate();
        // Nobody sees the water under a ship this far off, and every ship
        // flying anywhere rewrote its eighteen reflections' materials as it
        // climbed and each time its wings beat.
        if looking
            .is_some_and(|looking| looking.distance(here) > 2.0 * crate::actor::camera::ONLINE_VIEW)
        {
            for quad in &ship.shown_in_water {
                if let Ok((_, _, mut visibility)) = quads.get_mut(*quad) {
                    visibility.set_if_neq(Visibility::Hidden);
                }
            }
            continue;
        }
        // The water, which lies at level nought wherever it is: the ground
        // under a ship asks what is built and cut there, and a bridge or a
        // road's stair lays out the roads of the whole province it is in, on
        // the frame, for each ship over a new one.
        let ground = iso::scene(here / TILE_SIZE as f32, 0.0);
        // Over the water, not over the floor the ship is drawn standing on.
        let lift =
            ship.lift / DENSITY + (floored.0 - ground.y) * (iso::view() * Vec3::Y).y * iso::K;
        // Where the middle of the reflection lands: as far toward the camera
        // along the ground as the middle of the ship is above it.
        let toward = Vec2::new(1.0, -1.0).normalize();
        let middle = here + toward * (lift + half) / (iso::K * iso::squash()) * TILE_SIZE as f32;
        let centre = ChunkCoord::from_world(middle);
        let foot = iso::on_the_grid(ground);

        let column = ship.facing as u32 % COLUMNS;
        let row = ship.facing as u32 / COLUMNS;
        let sheet = Vec2::new(COLUMNS as f32, FACINGS.div_ceil(COLUMNS) as f32) * CELL as f32;
        let hull = (
            Vec4::new(
                (column * CELL) as f32 / sheet.x,
                (row * CELL) as f32 / sheet.y,
                CELL as f32 / sheet.x,
                CELL as f32 / sheet.y,
            ),
            Vec4::new(-half, lift, SEEN, SEEN),
        );
        let wing = layouts.get(&ship.underside).and_then(|layout| {
            let facing = layout.facings.get(ship.facing)?;
            let at = facing.at.get(pose(beat(&time, beating), layout))?;
            let (x, y) = (*at.first()?, *at.get(1)?);
            let size = images.get(&ship.underside_wings)?.size().as_vec2();
            let [left, top, width, height] = facing.window.map(|v| v as f32);
            // Its crops are cut from a smaller cell than the ship is drawn in.
            let up = SEEN / layout.cell as f32;
            Some((
                Vec4::new(
                    x as f32 / size.x,
                    y as f32 / size.y,
                    width / size.x,
                    height / size.y,
                ),
                // Turned over already, so the top of a crop is the edge
                // nearest the foot.
                Vec4::new(left * up - half, lift + top * up, width * up, height * up),
            ))
        });

        let layers = [Some(hull), wing];
        let pieces = layers
            .iter()
            .flat_map(|layer| AROUND.map(|step| (layer, step)));
        for (quad, (layer, step)) in ship.shown_in_water.iter().zip(pieces) {
            let Ok((handle, mut transform, mut visibility)) = quads.get_mut(*quad) else {
                continue;
            };
            let chunk = ChunkCoord(centre.0 + step).center();
            let water = wet.mask_at(chunk);
            let (Some((mask, corner, scale)), Some((cell, shape))) = (water, *layer) else {
                visibility.set_if_neq(Visibility::Hidden);
                continue;
            };
            visibility.set_if_neq(Visibility::Inherited);
            if transform.translation != foot {
                transform.translation = foot;
            }
            let Some(was) = reflections.get(&handle.0) else {
                continue;
            };
            let want = Reflection {
                cell,
                shape,
                pond: Vec4::new(corner.x, corner.y, scale, STRENGTH),
                sway: Vec4::new(
                    SWAY,
                    SWAY_SPEED,
                    raised(rareicon_world::transport::airship::CRUISE) / DENSITY + SEEN,
                    TINT,
                ),
                mask,
                core: (chunk - Vec2::splat(CHUNK_SPAN / 2.0))
                    .extend(chunk.x + CHUNK_SPAN / 2.0)
                    .extend(chunk.y + CHUNK_SPAN / 2.0),
                ..was.clone()
            };
            if *was != want
                && let Some(mut material) = reflections.get_mut(&handle.0)
            {
                *material = want;
            }
        }
    }
}

/// The render whose bow points along `heading`, a direction on the ground.
fn facing(heading: Vec2) -> usize {
    packed::facing(heading, FACINGS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The world's cruising height, drawn, is where the render was made to
    /// stand: 192 pixels of art up, which leaves room under the keel for a
    /// tree.
    #[test]
    fn a_ship_at_cruise_is_drawn_where_its_render_stands() {
        let cruise = raised(rareicon_world::transport::airship::CRUISE);
        assert!((cruise - 192.0).abs() < 0.5, "{cruise}");
    }

    /// The deck a body stands on turns when the picture does: every step of
    /// it is a facing of its own.
    #[test]
    fn every_step_the_deck_turns_is_drawn() {
        let step = std::f32::consts::TAU / FACINGS as f32;
        let mut seen = std::collections::HashSet::new();
        for k in 0..FACINGS {
            let heading = rareicon_world::transport::airship::drawn(k as f32 * step + 0.01);
            assert!(seen.insert(facing(Vec2::from_angle(heading))), "step {k}");
        }
    }

    #[test]
    fn a_ship_keeping_its_own_beat_is_not_beaten_by_the_world_s_clock() {
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_secs_f32(BEAT * 2.5));
        assert_eq!(beat(&time, None), 2);
        assert_eq!(beat(&time, Some(&Beating(0.0))), 0);
        assert_eq!(beat(&time, Some(&Beating(BEAT * 1.5))), 1);
    }
}
