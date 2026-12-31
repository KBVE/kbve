//! Fallen leaves, kept as rows in one `Vec` and drawn as one mesh rebuilt each
//! frame, rather than an entity and a draw call each.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::Image;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;

use crate::GameSet;
use crate::actor::camera::VIEW;
use crate::iso;
use crate::scenery::canopy::year;
use crate::scenery::leaf::{AUTUMN, SUMMER, Season};
use crate::scenery::tree::Rooted;
use crate::scenery::wind::Wind;
use crate::world::calendar::Calendar;
use crate::world::daylight::TimeOfDay;
use crate::world::ripple::Splash;
use crate::world::terrain::hash;
use crate::world::water::wet_at;

const SHADER: Handle<Shader> = uuid_handle!("2c7b9e40-6f13-4d85-a2c9-58e1b3d70f64");

/// Budget for leaves adrift world-wide; how fast they blow off the map is what
/// actually bounds the count on screen.
const MOST_ADRIFT: usize = 1_400;

/// Leaves shed per tree per second: full fall, turning, and the summer trickle
/// that keeps a wood from reading as scenery.
const FALL_HEAVY: f32 = 1.10;
const FALL_TURNING: f32 = 0.16;
const FALL_TRICKLE: f32 = 0.035;

/// Share of shedding that waits on the wind, so a still day keeps its leaf on.
const SHED_BY_WIND: f32 = 0.66;

/// Where a leaf lets go, as a share of tree height and half-width: clear of the
/// bare trunk and of the sky at the crown's edge. The width is across the
/// screen, as the crown is drawn.
const LETS_GO_LOW: f32 = 0.42;
const LETS_GO_WIDE: f32 = 0.82;

/// How far toward the viewer from its trunk a leaf lets go: one behind it would
/// fall hidden.
const LETS_GO_NEAR: f32 = 3.0;

/// Settled fall speed in px/s, and the share of it the rock takes away and gives back.
const SINK: f32 = 15.0;
const SINK_ROCKS: f32 = 0.55;

/// Acceleration towards that speed in px/s²: a thrown leaf is falling again
/// within a second, with a rounded top to its arc.
const SETTLES: f32 = 34.0;

/// Sideways slip in px/s and rock rate in rad/s. The rock is across the wind;
/// along it the leaf looks like it is on a rail.
const ROCKS: f32 = 13.0;
const ROCK_RATE: f32 = 2.3;

/// Wind carry for a leaf in the air, in px/s at full strength. Low, so a leaf
/// leaves the map by hopping gust after gust and still reads as off its tree.
const BLOWN: f32 = 16.0;

/// What a leaf settling on a pond counts for against a body falling in; see
/// [`Splash`].
const LEAF_FORCE: f32 = 0.22;

/// A leaf on the ground is caught in the grass rather than sliding along it. A gust that beats
/// its own hold shoves it loose for [`SCOOTS_FOR`] seconds and it catches again -- leaves towed
/// at one steady speed along one heading read as a column of insects, not as litter in the wind.
///
/// Peak speed of that shove in px/s, across-wind wobble at the same, and how long it lasts.
const SCOOT: f32 = 46.0;
const SCOOT_ACROSS: f32 = 20.0;
const SCOOTS_FOR: f32 = 0.42;

/// Per-second chance a gust past a leaf's hold shoves it rather than leaving it where it lies.
const SCOOTS: f32 = 1.4;

/// Wind strength that shifts a grounded leaf, and the per-second chance such a
/// gust lifts any one leaf.
const GUSTY: f32 = 0.62;
const LIFTED: f32 = 0.55;

/// How much further than [`GUSTY`] a leaf may need before it will move at all. A leaf deep in the
/// grass sits out a gust its neighbour goes with, which is what breaks the column up.
const HOLDS_UP_TO: f32 = 0.24;

/// Upward speed a gust throws a leaf at, in px/s. A speed rather than a height, or
/// the leaf teleports instead of arcing; too high and it lands back in the crown.
const GUST_RISE: f32 = 30.0;

/// How far past the view edge a leaf is dropped, as a share of the half-view.
/// Relative because the camera zooms.
const OFF_MAP: f32 = 1.35;

/// Fade time in seconds, used only when the drift is over budget. See [`sweep`].
const FADES_OVER: f32 = 3.0;

const SHAPES: usize = 3;
const CELL: u32 = 4;

/// `#` is leaf, `.` is air.
const DRAWN: [[&str; CELL as usize]; SHAPES] = [
    [".##.", "####", ".##.", "...."],
    ["..#.", ".##.", "##..", "...."],
    [".#..", "##..", ".#..", "...."],
];

/// Ramp steps a fallen leaf uses: never the brightest, a spark against the
/// ground, nor the two darkest, lost against the dirt.
const TONES: [usize; 3] = [1, 2, 2];

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct DriftMaterial {
    #[texture(0)]
    #[sampler(1)]
    shapes: Handle<Image>,
}

impl Material for DriftMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        // Cut out and depth-tested, so each leaf is in front of or behind each
        // trunk pixel by pixel; one blended mesh sorts as one thing.
        AlphaMode::Mask(0.5)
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

#[derive(Clone, Copy)]
struct Leaf {
    /// Drawn above and sorted by this point.
    ground: Vec2,
    /// In pixels.
    lift: f32,
    /// Upward speed in px/s. A gust shoves this rather than `lift`, so the leaf arcs.
    rise: f32,
    /// Rock phase, so no two leaves rock together.
    beat: f32,
    /// Converted once from the sRGB ramp; a leaf never changes colour.
    tone: LinearRgba,
    shape: usize,
    down: bool,
    /// Only read to choose which leaf fades when over budget.
    lain: f32,
    fade: f32,
    /// Gust this one needs before it will shift at all, once it is lying down.
    hold: f32,
    /// Seconds of shove left; zero is a leaf caught in the grass.
    scoot: f32,
    /// Where it stands, asked once it lies still at `.0`; `None` inside when
    /// what is under it moves on the clock.
    stood: Option<(Vec2, Option<Vec3>)>,
}

#[derive(Resource, Default)]
pub struct Drift {
    leaves: Vec<Leaf>,
}

#[derive(Resource)]
struct Sheet(Handle<Mesh>);

pub struct DriftPlugin;

impl Plugin for DriftPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<DriftMaterial>::default())
            .init_resource::<Drift>()
            .add_message::<Shaken>()
            .add_systems(Startup, build)
            .add_systems(
                Update,
                (shed, shaken, carry, sweep, restitch)
                    .chain()
                    .in_set(GameSet::Present),
            );
    }
}

fn build(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<DriftMaterial>>,
    mut shaders: ResMut<Assets<Shader>>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(include_str!("drift.wesl"), "rareicon/scenery/drift.wesl"),
    );
    let width = CELL as usize * SHAPES;
    let mut pixels = vec![[0u8; 4]; width * CELL as usize];
    for (shape, rows) in DRAWN.iter().enumerate() {
        for (y, row) in rows.iter().enumerate() {
            for (x, mark) in row.chars().enumerate() {
                if mark == '#' {
                    // White, so the vertex colour is the only colour.
                    pixels[y * width + shape * CELL as usize + x] = [255, 255, 255, 255];
                }
            }
        }
    }

    let mut image = Image::new(
        Extent3d {
            width: width as u32,
            height: CELL,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels.into_iter().flatten().collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = bevy::image::ImageSampler::nearest();

    let material = materials.add(DriftMaterial {
        shapes: images.add(image),
    });

    let one = Leaf {
        ground: Vec2::ZERO,
        lift: 0.0,
        rise: 0.0,
        beat: 0.0,
        tone: LinearRgba::NONE,
        shape: 0,
        down: true,
        lain: 0.0,
        fade: 0.0,
        hold: 0.0,
        scoot: 0.0,
        stood: Some((Vec2::ZERO, Some(Vec3::ZERO))),
    };
    crate::rehearse::stage(
        &mut commands,
        rehearsing.as_deref(),
        meshes.add(sheet(&[one])),
        material.clone(),
    );
    let sheet = meshes.add(sheet(&[]));
    commands.spawn((
        Mesh3d(sheet.clone()),
        MeshMaterial3d(material),
        // Rewritten every frame; culled against last frame's bounds, it blinks out.
        NoFrustumCulling,
    ));
    commands.insert_resource(Sheet(sheet));
}

fn sheet(leaves: &[Leaf]) -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    );
    let (positions, uvs, tones, indices) = quads(leaves);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, tones);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

#[allow(clippy::type_complexity)]
fn quads(leaves: &[Leaf]) -> (Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<[f32; 4]>, Vec<u32>) {
    let mut stitched = Stitched::default();
    stitch(leaves, &mut stitched);
    let Stitched {
        positions,
        uvs,
        tones,
        indices,
    } = stitched;
    (positions, uvs, tones, indices)
}

/// Held across passes by [`restitch`], so a warm frame allocates nothing.
#[derive(Default)]
struct Stitched {
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    tones: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

fn stitch(leaves: &[Leaf], into: &mut Stitched) {
    let Stitched {
        positions,
        uvs,
        tones,
        indices,
    } = into;
    positions.clear();
    uvs.clear();
    tones.clear();
    indices.clear();

    let across = 1.0 / SHAPES as f32;
    let (right, up) = (iso::view() * Vec3::X, iso::view() * Vec3::Y);
    for leaf in leaves {
        // Stood over its spot on the ground, a pixel at a time up the screen:
        // between pixels a leaf smears.
        let foot = match leaf.stood {
            Some((at, Some(foot))) if at == leaf.ground => foot,
            _ => iso::standing(leaf.ground),
        };
        let foot = iso::on_the_grid(foot);
        let half = CELL as f32 / 2.0;
        let left = leaf.shape as f32 * across;
        let first = positions.len() as u32;

        for (dx, dy) in [(0.0, 1.0), (1.0, 1.0), (0.0, 0.0), (1.0, 0.0)] {
            let at = foot
                + right * ((dx * CELL as f32 - half) / iso::K)
                + up * ((leaf.lift.round() + dy * CELL as f32 - half) / iso::K);
            positions.push(at.to_array());
            // The picture runs down and the world runs up.
            uvs.push([left + dx * across, 1.0 - dy]);
            tones.push([
                leaf.tone.red,
                leaf.tone.green,
                leaf.tone.blue,
                leaf.tone.alpha * leaf.fade,
            ]);
        }
        indices.extend_from_slice(&[first, first + 2, first + 3, first, first + 3, first + 1]);
    }

    // A mesh with no vertices is never allocated a slab, and the render world
    // then logs a use-after-free twice for every write of one. A layer with no
    // leaves in it carries a collapsed quad instead: no area, so nothing is
    // rasterised, and the allocator has something to copy.
    if positions.is_empty() {
        positions.extend_from_slice(&[[0.0; 3]; 4]);
        uvs.extend_from_slice(&[[0.0; 2]; 4]);
        tones.extend_from_slice(&[[0.0; 4]; 4]);
        indices.extend_from_slice(&[0, 2, 3, 0, 3, 1]);
    }
}

fn shedding(through: f32) -> f32 {
    let season = year(through);
    if season.growth <= 0.0 {
        return 0.0;
    }
    if season.turn >= 1.0 && !season.waxing {
        FALL_HEAVY
    } else if season.turn > 0.0 {
        FALL_TURNING
    } else {
        FALL_TRICKLE
    }
}

/// Rolled per tree per frame rather than counted down: trees respawn with their
/// chunk, which would reset a countdown.
fn shed(
    time: Res<Time>,
    wind: Res<Wind>,
    clock: Res<TimeOfDay>,
    calendar: Res<Calendar>,
    mut drift: ResMut<Drift>,
    trees: Query<(&Rooted, &Transform)>,
) {
    if drift.leaves.len() >= MOST_ADRIFT {
        return;
    }

    let through = calendar.through(clock.clock);
    let season = year(through);
    let rate =
        shedding(through) * time.delta_secs() * (1.0 - SHED_BY_WIND + SHED_BY_WIND * wind.strength);
    if rate <= 0.0 {
        return;
    }

    // One clock for the whole frame's rolls, so two trees never share one.
    let tick = (time.elapsed_secs() * 1000.0) as i32;

    for (tree, at) in &trees {
        if drift.leaves.len() >= MOST_ADRIFT {
            return;
        }
        let roll = |step: i32| {
            hash(IVec2::new(
                tree.cell.x.wrapping_mul(31) + tree.cell.y + step,
                tick,
            )) as f32
                / u32::MAX as f32
        };
        if roll(0) > rate {
            continue;
        }

        let foot = at.translation.truncate();
        drift.leaves.push(let_go(tree, foot, 1.0, season, &roll));
    }
}

/// A crown something has just gone into or come out of.
///
/// The foot rather than the tree, because what asks is a bird and a bird holds a perch rather than
/// an entity -- see `fauna::bird`'s `Perch`, which remembers the ground under the branch.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Shaken {
    pub foot: Vec2,
    pub seed: i32,
}

/// How near the foot a tree has to stand to be the one that was shaken.
const SHAKEN_WITHIN: f32 = 1.0;

/// Leaves a bird takes with it landing in a crown or leaving one. Few: a bird is eight pixels and
/// a handful reads as the branch giving, where a shower reads as the tree being felled.
const SHAKEN_LOOSE: usize = 3;

fn shaken(
    mut shakes: MessageReader<Shaken>,
    clock: Res<TimeOfDay>,
    calendar: Res<Calendar>,
    mut drift: ResMut<Drift>,
    cells: Res<crate::scenery::cells::Cells>,
    trees: Query<(&Rooted, &Transform)>,
) {
    let season = year(calendar.through(clock.clock));

    for shake in shakes.read() {
        let found = cells
            .near(shake.foot, SHAKEN_WITHIN)
            .filter_map(|tree| trees.get(tree).ok())
            .find(|(_, at)| at.translation.truncate().distance(shake.foot) <= SHAKEN_WITHIN);
        let Some((tree, at)) = found else {
            continue;
        };
        drift.knocked(
            tree,
            at.translation.truncate(),
            1.0,
            season,
            SHAKEN_LOOSE,
            shake.seed,
        );
    }
}

/// One leaf leaving the crown. `roll` hands out rolls in `0..1`; the caller
/// keeps them apart.
fn let_go(
    tree: &Rooted,
    foot: Vec2,
    high: f32,
    season: Season,
    roll: &impl Fn(i32) -> f32,
) -> Leaf {
    // Measured off the drawing rather than the canvas -- see `tree::Cell::wide`.
    let across = (roll(1) - 0.5) * 2.0 * tree.wide * LETS_GO_WIDE;
    let up = tree.top * high * (LETS_GO_LOW + roll(2) * (1.0 - LETS_GO_LOW));

    let step = TONES[(roll(3) * TONES.len() as f32) as usize % TONES.len()];
    let tone = if season.turn > roll(4) {
        AUTUMN[step]
    } else {
        SUMMER[step]
    };

    Leaf {
        ground: foot
            + VIEW.ground(Vec2::X) * (across / VIEW.stretch())
            + VIEW.ground(Vec2::NEG_Y) * (roll(5) * LETS_GO_NEAR),
        lift: up,
        rise: 0.0,
        beat: roll(6) * std::f32::consts::TAU,
        tone: Color::srgb_u8(tone[0], tone[1], tone[2]).to_linear(),
        shape: (roll(7) * SHAPES as f32) as usize % SHAPES,
        down: false,
        lain: 0.0,
        fade: 1.0,
        hold: GUSTY + roll(8) * HOLDS_UP_TO,
        scoot: 0.0,
        stood: None,
    }
}

impl Drift {
    /// Leaves an axe knocks out of a crown. The year sheds by rolling per tree
    /// per frame; this is asked for, so it is a count rather than a rate.
    /// `high` scales how far up the crown they come from: a crown on the
    /// ground has none left up there.
    pub fn knocked(
        &mut self,
        tree: &Rooted,
        foot: Vec2,
        high: f32,
        season: Season,
        many: usize,
        seed: i32,
    ) {
        if season.growth <= 0.0 {
            return;
        }
        for leaf in 0..many.min(MOST_ADRIFT.saturating_sub(self.leaves.len())) {
            let roll = |step: i32| {
                hash(IVec2::new(
                    tree.cell.x.wrapping_mul(31) + tree.cell.y + step,
                    seed.wrapping_add(leaf as i32 * 41),
                )) as f32
                    / u32::MAX as f32
            };
            self.leaves.push(let_go(tree, foot, high, season, &roll));
        }
    }
}

/// Split out of [`carry`] so tests can drive it. `luck` is a roll in `0..1`.
/// True on the call a leaf touches down, which is the one a pond answers.
fn borne(leaf: &mut Leaf, wind: &Wind, clock: f32, step: f32, luck: f32) -> bool {
    let across = Vec2::new(-wind.heading.y, wind.heading.x);
    let rock = (clock * ROCK_RATE + leaf.beat).sin();

    if leaf.down {
        leaf.lain += step;

        // Mid-shove: fast as it breaks loose and stalling as it catches again, with the rock
        // across the wind so it skitters rather than running on a rail.
        if leaf.scoot > 0.0 {
            leaf.scoot = (leaf.scoot - step).max(0.0);
            let left = leaf.scoot / SCOOTS_FOR;
            leaf.ground += (wind.heading * SCOOT + across * SCOOT_ACROSS * rock) * left * step;
            return false;
        }

        // Its own hold, not one shared threshold: see [`HOLDS_UP_TO`].
        if wind.strength <= leaf.hold {
            return false;
        }

        // Scaled by the step so the odds are frame-rate independent. Unbounded:
        // hopping gust after gust is how a leaf leaves the map.
        if luck < LIFTED * step {
            leaf.down = false;
            leaf.rise = GUST_RISE * wind.strength;
            return false;
        }
        if luck < (LIFTED + SCOOTS) * step {
            leaf.scoot = SCOOTS_FOR;
        }
        return false;
    }

    // Eased towards the sink speed so a thrown leaf arcs. The rock is on the
    // target speed, so it does not change how hard a gust throws.
    let sinking = -SINK * (1.0 - SINK_ROCKS * rock);
    leaf.rise += (sinking - leaf.rise).clamp(-SETTLES * step, SETTLES * step);
    leaf.lift += leaf.rise * step;

    leaf.ground += wind.heading * BLOWN * wind.strength * step;
    leaf.ground += across * ROCKS * rock * step;

    // Only on the way down and only at zero: on height alone a rising leaf lands
    // again as it leaves, and a threshold above zero snaps it down visibly.
    if leaf.lift <= 0.0 && leaf.rise <= 0.0 {
        leaf.lift = 0.0;
        leaf.rise = 0.0;
        leaf.down = true;
        leaf.scoot = 0.0;
        return true;
    }
    false
}

fn carry(
    time: Res<Time>,
    wind: Res<Wind>,
    mut drift: ResMut<Drift>,
    mut splashes: MessageWriter<Splash>,
) {
    let step = time.delta_secs();
    let clock = time.elapsed_secs();
    for (which, leaf) in drift.leaves.iter_mut().enumerate() {
        let luck = hash(IVec2::new(which as i32, (clock * 60.0) as i32)) as f32 / u32::MAX as f32;
        if borne(leaf, &wind, clock, step, luck) && wet_at(leaf.ground) {
            splashes.write(Splash {
                at: leaf.ground,
                force: LEAF_FORCE,
            });
        }
    }
}

/// Drops leaves off the map. Only if still over budget does anything fade: the
/// leaves that have lain longest, furthest from the camera.
fn sweep(time: Res<Time>, mut drift: ResMut<Drift>, windows: Query<&Window>) {
    let Some(view) = watched(&windows) else {
        return;
    };

    let step = time.delta_secs();
    let gone = view.half * OFF_MAP;
    drift.leaves.retain(|leaf| {
        let off = (leaf.ground - view.at).abs();
        (off.x <= gone.x && off.y <= gone.y) && leaf.fade > 0.0
    });

    // Once chosen a leaf keeps fading wherever it is, or it would pop back to full.
    for leaf in &mut drift.leaves {
        if leaf.fade < 1.0 {
            leaf.fade -= step / FADES_OVER;
        }
    }

    let over = drift.leaves.len().saturating_sub(MOST_ADRIFT);
    if over == 0 {
        return;
    }

    // Sorted rather than scanned: this only runs when the budget is full, which
    // leaves blowing off the map normally prevents.
    let at = view.at;
    let mut order: Vec<usize> = (0..drift.leaves.len())
        .filter(|which| drift.leaves[*which].fade >= 1.0)
        .collect();
    order.sort_by(|one, two| {
        let worth = |which: usize| {
            let leaf = &drift.leaves[which];
            leaf.lain + leaf.ground.distance(at) * 0.1
        };
        worth(*two).total_cmp(&worth(*one))
    });
    for which in order.into_iter().take(over) {
        drift.leaves[which].fade = 0.999;
    }
}

struct Watched {
    at: Vec2,
    half: Vec2,
}

/// The ground the window shows, as the box round its corners: the screen is a
/// rectangle, and what it sees of the ground a diamond.
fn watched(windows: &Query<&Window>) -> Option<Watched> {
    let window = windows.iter().next()?;
    let size = Vec2::new(window.width(), window.height());
    let corners = [Vec2::ZERO, Vec2::X * size.x, Vec2::Y * size.y, size]
        .map(iso::from_window)
        .into_iter()
        .collect::<Option<Vec<Vec2>>>()?;
    let low = corners.iter().fold(Vec2::MAX, |low, at| low.min(*at));
    let high = corners.iter().fold(Vec2::MIN, |high, at| high.max(*at));
    Some(Watched {
        at: (low + high) / 2.0,
        half: (high - low) / 2.0,
    })
}

/// Rebuilt whole each frame: a falling leaf moves every frame, and a thousand
/// quads is cheap.
fn restitch(
    mut drift: ResMut<Drift>,
    sheet: Option<Res<Sheet>>,
    mut meshes: ResMut<Assets<Mesh>>,
    // Whether the sheet was stocked last pass, so an empty one can be left alone.
    mut stocked: Local<bool>,
    mut stitched: Local<Stitched>,
) {
    let Some(sheet) = sheet else { return };
    stand(&mut drift.leaves);
    refill(
        &sheet.0,
        &drift.leaves,
        &mut stocked,
        &mut stitched,
        &mut meshes,
    );
}

/// A leaf lying still is stood once rather than every frame. Not over a lift
/// shaft, whose car rises and falls under it on the clock.
fn stand(leaves: &mut [Leaf]) {
    use rareicon_world::structures::{Storey, shaft_floor, storey_at};

    for leaf in leaves {
        if !leaf.down || leaf.scoot > 0.0 {
            leaf.stood = None;
            continue;
        }
        if leaf.stood.is_some_and(|(at, _)| at == leaf.ground) {
            continue;
        }
        let storey = storey_at(leaf.ground);
        let fixed = storey == Storey::GROUND && shaft_floor(leaf.ground, iso::now()).is_none();
        leaf.stood = Some((
            leaf.ground,
            fixed.then(|| iso::standing_on(leaf.ground, storey)),
        ));
    }
}

/// Skips a layer that is empty and was empty last pass: `get_mut` marks the mesh
/// modified and the whole sheet is re-uploaded for nothing. A layer that was
/// stocked is still written, to clear it.
fn refill(
    sheet: &Handle<Mesh>,
    leaves: &[Leaf],
    stocked: &mut bool,
    stitched: &mut Stitched,
    meshes: &mut Assets<Mesh>,
) {
    use bevy::mesh::VertexAttributeValues::{Float32x2, Float32x3, Float32x4};

    if leaves.is_empty() && !*stocked {
        return;
    }
    let Some(mut mesh) = meshes.get_mut(sheet) else {
        return;
    };
    *stocked = !leaves.is_empty();
    stitch(leaves, stitched);
    // Read through `Deref`, which leaves the mesh unmarked: a written mesh is
    // re-uploaded whole, and a still ground layer is most of the leaves.
    if drawn_as(&mesh, &stitched.positions, &stitched.uvs, &stitched.tones) {
        return;
    }
    // Copied into the mesh's own buffers rather than handing ours over, so
    // neither side has to allocate again next frame.
    let mesh = &mut *mesh;
    match mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        Some(Float32x3(was)) => refit(was, &stitched.positions),
        _ => mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, stitched.positions.clone()),
    }
    match mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0) {
        Some(Float32x2(was)) => refit(was, &stitched.uvs),
        _ => mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, stitched.uvs.clone()),
    }
    match mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR) {
        Some(Float32x4(was)) => refit(was, &stitched.tones),
        _ => mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, stitched.tones.clone()),
    }
    match mesh.indices_mut() {
        Some(Indices::U32(was)) => refit(was, &stitched.indices),
        _ => mesh.insert_indices(Indices::U32(stitched.indices.clone())),
    }
}

fn refit<T: Copy>(was: &mut Vec<T>, now: &[T]) {
    was.clear();
    was.extend_from_slice(now);
}

/// Indices follow from the corner count, so the corners alone decide.
fn drawn_as(mesh: &Mesh, positions: &[[f32; 3]], uvs: &[[f32; 2]], tones: &[[f32; 4]]) -> bool {
    use bevy::mesh::VertexAttributeValues::{Float32x2, Float32x3, Float32x4};
    matches!(mesh.attribute(Mesh::ATTRIBUTE_POSITION), Some(Float32x3(was)) if was == positions)
        && matches!(mesh.attribute(Mesh::ATTRIBUTE_UV_0), Some(Float32x2(was)) if was == uvs)
        && matches!(mesh.attribute(Mesh::ATTRIBUTE_COLOR), Some(Float32x4(was)) if was == tones)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layer_with_no_leaves_still_has_something_to_upload() {
        let (positions, uvs, tones, indices) = quads(&[]);
        assert_eq!(positions.len(), 4, "an empty layer wrote no vertices");
        assert_eq!(uvs.len(), 4);
        assert_eq!(tones.len(), 4);
        assert_eq!(indices.len(), 6);
        assert!(
            positions.iter().all(|corner| *corner == positions[0]),
            "the empty layer's quad has area and would be drawn"
        );
    }

    fn let_go(lift: f32) -> Leaf {
        Leaf {
            ground: Vec2::ZERO,
            lift,
            rise: 0.0,
            beat: 0.7,
            tone: LinearRgba::WHITE,
            shape: 0,
            down: false,
            lain: 0.0,
            fade: 1.0,
            hold: GUSTY,
            scoot: 0.0,
            stood: None,
        }
    }

    #[test]
    fn the_year_sheds_hardest_when_the_crown_is_going() {
        let summer = shedding(0.30);
        let turning = shedding(0.60);
        let falling = shedding(0.80);
        let winter = shedding(0.90);
        assert!(summer > 0.0, "nothing ever falls off a tree in summer");
        assert!(
            turning > summer,
            "a turning crown sheds no more than a green one"
        );
        assert!(falling > turning, "the fall is no heavier than the turn");
        assert_eq!(winter, 0.0, "a bare tree is still dropping leaf");
    }

    #[test]
    fn a_leaf_comes_down_and_stays_down() {
        // A rock that ever cancelled more than the sink would hold a leaf up forever.
        let wind = Wind {
            strength: 0.5,
            ..default()
        };
        let mut leaf = let_go(60.0);
        let mut clock = 0.0;
        for _ in 0..1_200 {
            // Never lucky, so nothing picks it back up.
            borne(&mut leaf, &wind, clock, 1.0 / 60.0, 1.0);
            clock += 1.0 / 60.0;
            assert!(leaf.lift >= 0.0, "a leaf fell through the ground");
        }
        assert!(leaf.down, "a leaf fell for twenty seconds and never landed");
    }

    #[test]
    fn a_falling_leaf_goes_downwind_and_rocks_across_it() {
        let wind = Wind {
            strength: 1.0,
            ..default()
        };
        let mut leaf = let_go(80.0);
        let across = Vec2::new(-wind.heading.y, wind.heading.x);
        let (mut most, mut least) = (f32::MIN, f32::MAX);
        let mut clock = 0.0;
        for _ in 0..600 {
            borne(&mut leaf, &wind, clock, 1.0 / 60.0, 1.0);
            clock += 1.0 / 60.0;
            let sideways = leaf.ground.dot(across);
            most = most.max(sideways);
            least = least.min(sideways);
        }
        assert!(
            leaf.ground.dot(wind.heading) > 10.0,
            "the wind carried the leaf {} downwind",
            leaf.ground.dot(wind.heading)
        );
        assert!(
            most - least > 4.0,
            "the leaf came down on a rail: {least} to {most} across the wind"
        );
    }

    #[test]
    fn an_ordinary_day_leaves_the_leaf_where_it_landed() {
        let wind = Wind {
            strength: GUSTY - 0.01,
            ..default()
        };
        let mut leaf = let_go(0.0);
        borne(&mut leaf, &wind, 0.0, 1.0 / 60.0, 0.0);
        assert!(leaf.down, "the leaf never landed");
        let landed = leaf.ground;
        for _ in 0..600 {
            borne(&mut leaf, &wind, 0.0, 1.0 / 60.0, 0.0);
        }
        assert_eq!(leaf.ground, landed, "the leaf wandered off without a gust");
    }

    /// The failure this replaced: every grounded leaf towed along one heading at one speed for as
    /// long as the gust held, which is not litter in the wind, it is a column of insects.
    #[test]
    fn a_shaken_crown_drops_leaves_from_the_tree_that_was_shaken() {
        let mut app = App::new();
        app.add_plugins((
            bevy::transform::TransformPlugin,
            crate::scenery::cells::CellsPlugin,
        ))
        .init_resource::<Drift>()
        .init_resource::<TimeOfDay>()
        .init_resource::<Calendar>()
        .add_message::<Shaken>()
        .add_systems(Update, shaken);
        // High summer, or a bare crown has nothing to give.
        app.world_mut().resource_mut::<Calendar>().day = 4;

        let mut tree = |cell: IVec2, foot: Vec2| {
            app.world_mut().spawn((
                Rooted {
                    cell,
                    drawing: 0,
                    planted: false,
                    top: 40.0,
                    wide: 16.0,
                },
                Transform::from_translation(foot.extend(0.0)),
            ));
        };
        let shook = Vec2::new(300.0, -120.0);
        tree(IVec2::new(1, 1), shook);
        tree(IVec2::new(9, 9), Vec2::new(-400.0, 80.0));
        app.update();

        app.world_mut().write_message(Shaken {
            foot: shook,
            seed: 11,
        });
        app.update();

        let leaves = &app.world().resource::<Drift>().leaves;
        assert_eq!(leaves.len(), SHAKEN_LOOSE, "the crown gave nothing");
        for leaf in leaves {
            assert!(
                leaf.ground.distance(shook) < 40.0,
                "a leaf came off the other tree, at {}",
                leaf.ground
            );
        }

        // And a shake with no tree under it drops nothing rather than the nearest crown's worth.
        app.world_mut().write_message(Shaken {
            foot: Vec2::new(900.0, 900.0),
            seed: 12,
        });
        app.update();
        assert_eq!(
            app.world().resource::<Drift>().leaves.len(),
            SHAKEN_LOOSE,
            "a shake in open air shook a tree"
        );
    }

    #[test]
    fn a_shoved_leaf_skitters_and_catches_again() {
        let wind = Wind {
            strength: 1.0,
            ..default()
        };
        let step = 1.0 / 60.0;
        let mut leaf = let_go(0.0);
        // Lucky enough for a shove, not lucky enough to be picked up.
        let shoved = (LIFTED + SCOOTS * 0.5) * step;
        borne(&mut leaf, &wind, 0.0, step, 1.0);
        assert!(leaf.down, "the leaf never landed");

        borne(&mut leaf, &wind, 0.0, step, shoved);
        assert!(leaf.scoot > 0.0, "the gust never shoved it");

        // And from here nothing is lucky, so it must run down and stop of its own accord.
        let mut clock = 0.0;
        let mut moved = 0.0;
        for _ in 0..(60 * 2) {
            let was = leaf.ground;
            borne(&mut leaf, &wind, clock, step, 1.0);
            clock += step;
            moved += was.distance(leaf.ground);
        }
        assert!(leaf.down && leaf.scoot == 0.0, "it never caught again");
        assert!(
            (2.0..24.0).contains(&moved),
            "a shove carried the leaf {moved:.1} pixels"
        );

        let still = leaf.ground;
        for _ in 0..60 {
            borne(&mut leaf, &wind, clock, step, 1.0);
            clock += step;
        }
        assert_eq!(still, leaf.ground, "a caught leaf crept on anyway");
    }

    #[test]
    fn a_leaf_deep_in_the_grass_sits_out_a_gust_its_neighbour_goes_with() {
        // Between the two holds: enough wind for one of them and not for the other.
        let wind = Wind {
            strength: GUSTY + HOLDS_UP_TO * 0.5,
            ..default()
        };
        let step = 1.0 / 60.0;

        let mut loose = let_go(0.0);
        let mut caught = let_go(0.0);
        borne(&mut loose, &wind, 0.0, step, 1.0);
        borne(&mut caught, &wind, 0.0, step, 1.0);
        caught.hold = GUSTY + HOLDS_UP_TO;

        let lay = caught.ground;
        let mut clock = 0.0;
        for _ in 0..(60 * 10) {
            // Always lucky, so only the hold can keep either of them still.
            borne(&mut loose, &wind, clock, step, 0.0);
            borne(&mut caught, &wind, clock, step, 0.0);
            clock += step;
        }
        assert_eq!(
            caught.ground, lay,
            "the held leaf went with the gust anyway"
        );
        assert!(
            loose.ground.distance(lay) > 1.0,
            "no gust moved the loose leaf either, so the test proves nothing"
        );
    }

    #[test]
    fn a_leaf_hops_downwind_until_it_is_off_the_map() {
        let wind = Wind {
            strength: 1.0,
            ..default()
        };
        let mut leaf = let_go(0.0);
        borne(&mut leaf, &wind, 0.0, 1.0 / 60.0, 1.0);
        assert!(leaf.down);

        let mut clock = 0.0;
        let mut lifts = 0;
        for _ in 0..(60 * 400) {
            let was = leaf.down;
            // Always lucky, so this measures that it keeps happening.
            borne(&mut leaf, &wind, clock, 1.0 / 60.0, 0.0);
            clock += 1.0 / 60.0;
            if was && !leaf.down {
                lifts += 1;
            }
        }
        assert!(
            lifts > 10,
            "a leaf was picked up {lifts} times in four hundred seconds, so it is stuck"
        );
        assert!(
            leaf.ground.dot(wind.heading) > 200.0,
            "four hundred seconds of gale moved a leaf {} downwind",
            leaf.ground.dot(wind.heading)
        );
    }

    #[test]
    fn a_gust_lifts_a_leaf_rather_than_teleporting_it() {
        // No frame may move a leaf further than its fastest allowed speed.
        let wind = Wind {
            strength: 1.0,
            ..default()
        };
        let mut leaf = let_go(0.0);
        borne(&mut leaf, &wind, 0.0, 1.0 / 60.0, 1.0);
        assert!(leaf.down, "the leaf never landed");

        let step = 1.0 / 60.0;
        let most = (GUST_RISE.max(SINK * (1.0 + SINK_ROCKS)) + SETTLES * step) * step;
        let mut clock = 0.0;
        let mut rose = false;
        for _ in 0..600 {
            let before = leaf.lift;
            // Always lucky, so a gust takes it early.
            borne(&mut leaf, &wind, clock, step, 0.0);
            clock += step;
            let moved = (leaf.lift - before).abs();
            assert!(
                moved <= most + 1e-3,
                "a leaf moved {moved:.2} pixels of height in one frame, \
                 against the {most:.2} its speed allows"
            );
            rose |= leaf.lift > 1.0;
        }
        assert!(rose, "no gust ever got the leaf off the ground at all");
    }

    #[test]
    fn a_lifted_leaf_comes_back_down_the_way_it_went_up() {
        let wind = Wind {
            strength: 1.0,
            ..default()
        };
        let mut leaf = let_go(0.0);
        borne(&mut leaf, &wind, 0.0, 1.0 / 60.0, 1.0);
        borne(&mut leaf, &wind, 0.0, 1.0 / 60.0, 0.0);
        assert!(!leaf.down, "the gust never took it");
        assert!(leaf.rise > 0.0, "the gust took it downwards");

        let mut clock = 0.0;
        let mut last = leaf.rise;
        let mut turned = false;
        for _ in 0..240 {
            borne(&mut leaf, &wind, clock, 1.0 / 60.0, 1.0);
            clock += 1.0 / 60.0;
            if leaf.down {
                break;
            }
            assert!(
                leaf.rise <= last + 1e-3,
                "a leaf on its way up sped up, from {last:.2} to {}",
                leaf.rise
            );
            turned |= leaf.rise < 0.0;
            last = leaf.rise;
        }
        assert!(turned, "the leaf went up and never came down");
        assert!(leaf.down, "the leaf never landed again");
    }

    #[test]
    fn a_leaf_is_four_corners_and_six_corners_of_a_triangle() {
        // A wrong winding or stale index draws nothing, which is hard to notice.
        let leaves = [let_go(10.0), let_go(3.0)];
        let (positions, uvs, tones, indices) = quads(&leaves);
        assert_eq!(positions.len(), leaves.len() * 4);
        assert_eq!(uvs.len(), positions.len());
        assert_eq!(tones.len(), positions.len());
        assert_eq!(indices.len(), leaves.len() * 6);
        assert!(
            indices.iter().all(|at| (*at as usize) < positions.len()),
            "a leaf indexes a corner that is not there"
        );

        let high = positions[..4]
            .iter()
            .map(|at| at[1])
            .fold(f32::MIN, f32::max);
        let low = positions[4..8]
            .iter()
            .map(|at| at[1])
            .fold(f32::MIN, f32::max);
        assert!(
            high > low,
            "a leaf ten pixels up is drawn below one at three"
        );
    }

    #[test]
    fn every_leaf_is_drawn_in_a_colour_the_crown_could_have_made() {
        for step in TONES {
            assert!(
                step > 0 && step < SUMMER.len() - 2,
                "a fallen leaf is drawn in ramp step {step}, which is a highlight or a cavity"
            );
        }
    }
    #[test]
    fn a_layer_is_redrawn_only_when_what_it_shows_moves() {
        let mut lying = [let_go(0.0), let_go(0.0)];
        lying[1].ground = Vec2::new(9.0, -4.0);
        let mesh = sheet(&lying);
        let same = |leaves: &[Leaf]| {
            let (positions, uvs, tones, _) = quads(leaves);
            drawn_as(&mesh, &positions, &uvs, &tones)
        };
        assert!(same(&lying), "an unmoved layer is redrawn");

        // Any move at all is redrawn: one too small to cross a pixel still
        // moves the leaf nearer or further, which is what puts it in front of
        // a trunk or behind it.
        let mut crept = lying;
        crept[0].ground.x += 1.2;
        assert!(!same(&crept), "a leaf that moved a pixel is not redrawn");

        let mut fading = lying;
        fading[1].fade = 0.5;
        assert!(!same(&fading), "a fading leaf is not redrawn");

        let mut turned = lying;
        turned[0].shape = 1;
        assert!(!same(&turned), "a leaf of another shape is not redrawn");

        assert!(!same(&lying[..1]), "a swept leaf is left on the ground");
        assert!(!same(&[]), "an emptied layer keeps its leaves");
    }

    #[test]
    fn a_refilled_layer_is_what_a_fresh_one_would_be() {
        use bevy::mesh::VertexAttributeValues::{Float32x2, Float32x3, Float32x4};

        let mut meshes = Assets::<Mesh>::default();
        let sheet_of = meshes.add(sheet(&[]));
        let mut stocked = false;
        let mut stitched = Stitched::default();

        let mut many = [let_go(0.0), let_go(4.0), let_go(9.0)];
        many[1].ground = Vec2::new(-12.0, 7.0);
        many[2].shape = 1;
        for leaves in [&many[..], &many[1..], &[], &many[..2]] {
            refill(&sheet_of, leaves, &mut stocked, &mut stitched, &mut meshes);
            let mesh = meshes.get(&sheet_of).unwrap();
            let (positions, uvs, tones, indices) = quads(leaves);
            assert!(matches!(
                mesh.attribute(Mesh::ATTRIBUTE_POSITION),
                Some(Float32x3(was)) if *was == positions
            ));
            assert!(matches!(
                mesh.attribute(Mesh::ATTRIBUTE_UV_0),
                Some(Float32x2(was)) if *was == uvs
            ));
            assert!(matches!(
                mesh.attribute(Mesh::ATTRIBUTE_COLOR),
                Some(Float32x4(was)) if *was == tones
            ));
            assert!(
                matches!(mesh.indices(), Some(Indices::U32(was)) if *was == indices),
                "{} leaves left stale indices",
                leaves.len()
            );
        }
    }
}
