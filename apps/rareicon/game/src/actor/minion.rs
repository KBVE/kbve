//! The minion a rune raises, its palette swapped for the [`Footing`] under the
//! caster. East is mirrored into the atlas rather than drawn with `flip_x`, so
//! the shadow quad sampling the same sheet mirrors too.

use std::time::Duration;

use rareicon_world::art::Motion;
use rareicon_world::live::Made;

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;

use crate::GameSet;
use crate::actor::fauna::art::{Rig, compass};
use crate::actor::fauna::{Cells, Clip, Playing, Quarry};
use crate::actor::memao::Facing;
use crate::actor::party::Party;
use crate::actor::shadow::{self, Caster, Lit, ShadowArt, ShadowMaterial, Silhouette};
use crate::actor::solid::{self, Blocking, Solids, Stands};
use crate::actor::spell::Spell;
use crate::actor::stats::Embody;
use crate::actor::summoning;
use crate::actor::vitals::{Dead, Hurt, Struck};
use crate::scenery::chop::{Bite, Falling};
use crate::scenery::flora::sort_z_at;
use crate::scenery::tree::Rooted;
use crate::world::chunk::TILE_SIZE;
use crate::world::terrain::{
    self, DIRT_CRUST, DIRT_DAMP, DIRT_DAMP_SHALLOW, DIRT_PALETTE, DIRT_PIT, DRY_GRASS,
    DRY_GRASS_TIP, Footing, PALETTE, WATER_SHALLOW,
};

pub(crate) static GOLEM: Made<Rig> = Made::new(|| Rig::of("minion"));

static FRAME: Made<UVec2> = Made::new(|| GOLEM.frame());

/// Short rows are padded with clear cells: a kind is a column offset, so every
/// kind's block must be the same width.
fn frames_wide() -> u32 {
    GOLEM.columns()
}

/// Every facing has its rows in the atlas, mirrored or not.
const FACINGS: u32 = 4;

/// Kinds across, motions down: stacked the other way it would pass 8192px.
fn columns() -> u32 {
    Footing::ALL.len() as u32 * frames_wide()
}

fn rows() -> u32 {
    GOLEM.motions().count() as u32 * FACINGS
}

/// The swim and sink draw below the feet on purpose: that is the golem going
/// under.
fn ground_row() -> f32 {
    GOLEM.ground_row()
}

/// Atlas order, which is its row's.
fn block(motion: Motion) -> u32 {
    GOLEM
        .motions()
        .position(|drawn| drawn == motion)
        .expect("the golem draws every motion a minion asks for") as u32
}

fn wading(motion: Motion, wet: bool) -> Motion {
    let (dry, wet_of) = match motion {
        Motion::Idle | Motion::WaterIdle => (Motion::Idle, Motion::WaterIdle),
        Motion::Walk | Motion::Swim => (Motion::Walk, Motion::Swim),
        Motion::Hurt | Motion::WaterHurt => (Motion::Hurt, Motion::WaterHurt),
        _ => (Motion::Death, Motion::WaterDeath),
    };
    if wet { wet_of } else { dry }
}

/// Atlas order, not the pack's: see [`pack_row`].
pub(crate) const FACING_ORDER: [Facing; 4] =
    [Facing::Front, Facing::Left, Facing::Right, Facing::Back];

fn row(facing: Facing) -> u32 {
    match facing {
        Facing::Front => 0,
        Facing::Left => 1,
        Facing::Right => 2,
        Facing::Back => 3,
    }
}

/// The row of the pack `motion` facing `facing` is drawn from, and whether
/// it is mirrored -- baked into the atlas rather than flipped when drawn.
fn pack_row(motion: Motion, facing: Facing) -> (u32, bool) {
    let cell = GOLEM
        .art()
        .cell(motion, compass(facing))
        .expect("the golem faces every way");
    (cell.row, cell.flip)
}

/// The pack's stone ramp, darkest first. The art is exactly these plus
/// [`PACK_WATER`] (see `the_pack_is_only_the_colours_we_swap`), which is what
/// lets the swap be exact. The last two appear only in the hurt flash.
const STONE: [[u8; 3]; 6] = [
    [61, 37, 59],
    [135, 118, 136],
    [155, 134, 156],
    [173, 153, 172],
    [192, 175, 191],
    [209, 194, 207],
];

/// The water the `water_*` sheets stand in; every kind swaps it to [`WATER_SHALLOW`].
const PACK_WATER: [u8; 3] = [58, 161, 169];

/// Two `world::terrain` colours per footing; the other steps are derived in
/// [`swatch`] so a minion cannot drift from its ground.
struct Ramp {
    body: [u8; 3],
    tip: [u8; 3],
}

fn ramp(kind: Footing) -> Ramp {
    let (body, tip) = match kind {
        Footing::Water => (WATER_SHALLOW, terrain::WATER_FOAM),
        Footing::Shore => (DIRT_DAMP_SHALLOW, DIRT_CRUST),
        Footing::Hollow => (DIRT_DAMP, DIRT_DAMP_SHALLOW),
        Footing::Sand => (DIRT_PALETTE[2], DIRT_CRUST),
        Footing::Trail => (DIRT_PIT, DIRT_PALETTE[0]),
        Footing::Earth => (DIRT_PALETTE[0], DIRT_PALETTE[2]),
        Footing::DryGrass => (DRY_GRASS, DRY_GRASS_TIP),
        Footing::Grass => (PALETTE[1], PALETTE[2]),
    };
    Ramp { body, tip }
}

/// Outline darkness as a fraction of the body. Well above the pack's own ~0.2,
/// so the outline is no darker than the world's shadows (see `fauna::slime`).
const DEEP: f32 = 0.55;

const SHADE: f32 = 0.82;

/// How far the two hurt-flash steps go from the tip toward white, so the flash
/// still shows on minions whose tip is already bright.
const FLASH: [f32; 2] = [0.35, 0.62];

/// Steps 0-5: outline, shade, body, lit edge, then the two flash steps.
fn swatch(kind: Footing, step: usize) -> [u8; 3] {
    let Ramp { body, tip } = ramp(kind);
    let scaled = |colour: [u8; 3], by: f32| colour.map(|c| (c as f32 * by).round() as u8);
    let toward_white = |colour: [u8; 3], by: f32| {
        colour.map(|c| (c as f32 + (255.0 - c as f32) * by).round() as u8)
    };
    match step {
        0 => scaled(body, DEEP),
        1 => scaled(body, SHADE),
        2 => body,
        3 => tip,
        4 => toward_white(tip, FLASH[0]),
        _ => toward_white(tip, FLASH[1]),
    }
}

/// `None` for any colour outside the pack's seven, which fails the whole stitch
/// rather than leaving stone grey on a minion.
fn filled(was: [u8; 4], kind: Footing) -> Option<[u8; 4]> {
    if was[3] == 0 {
        return Some(was);
    }
    let rgb = [was[0], was[1], was[2]];
    if rgb == PACK_WATER {
        let [r, g, b] = WATER_SHALLOW;
        return Some([r, g, b, was[3]]);
    }
    let step = STONE.iter().position(|stone| *stone == rgb)?;
    let [r, g, b] = swatch(kind, step);
    Some([r, g, b, was[3]])
}

/// World units per second at full golem size. Kept low so a stride matches the
/// walk cycle; faster and it skates.
const WALK_SPEED: f32 = 12.0;

use rareicon_world::spells::MINION_WALK as RISEN_WALK;

/// How far behind its owner a minion settles, in world units.
///
/// One number for both ends, in `mmorpg_net`: this end had drifted to 20 while
/// the server settled a minion at 26.
#[cfg(feature = "net")]
pub(crate) use mmorpg_net::dim2::HEEL;

/// See the networked one above; the same number, for a build with no wire.
#[cfg(not(feature = "net"))]
pub(crate) const HEEL: f32 = 26.0;

use rareicon_world::spells::{
    MINION_CREEP as CREEP, MINION_EAGERNESS as EAGERNESS, MINION_FORGET as FORGET,
    MINION_NOTICE as NOTICE, MINION_REACH as REACH, MINION_SHOVES_EVERY as BETWEEN_SHOVES,
};

/// Seconds staggered by a felt blow: just long enough for the two-frame flinch.
const STAGGER: f32 = 0.18;

use rareicon_world::spells::MINION_NEAR_ENOUGH as NEAR_ENOUGH;

use rareicon_world::spells::{MinionFate, minion_fate, minion_grown};

/// Seconds without progress before a minion gives up on a tree; long enough to
/// squeeze round a trunk.
const PATIENCE: f32 = 4.0;

/// World units it must gain to count as progress; slack because grazing an
/// obstacle creeps forward a pixel at a time.
const PROGRESS: f32 = 6.0;

/// Seconds a given-up tree is ignored before it may be tried again.
const SHUNNED: f32 = 20.0;

/// Transform scale at birth and full size; a scale rather than a second set of
/// sheets, so the shadow scales with it.
const NEWBORN: f32 = 0.55;
const FULL_GROWN: f32 = 1.0;

/// Exponent on growth: above one it stays small most of its growing and fills
/// out near the end, instead of visibly scaling linearly.
const SWELLING: f32 = 2.4;

/// The size curve only; whether it has earned rising is [`minion_fate`]'s.
fn swelling(grown: f32) -> f32 {
    grown.clamp(0.0, 1.0).powf(SWELLING)
}

use rareicon_world::spells::MINION_SEES_WOOD as SEES_WOOD;

use rareicon_world::spells::MINION_CHOPPING_RANGE as CHOPPING_RANGE;

use rareicon_world::spells::MINION_SWINGS_EVERY as BETWEEN_SWINGS;

use rareicon_world::spells::MINION_LEASH as LEASH;

/// Seconds a minion takes to rise out of the ground. `actor::summoning` fades
/// the hole over the same span.
pub const SURFACING: f32 = 4.5;

#[derive(Resource)]
pub struct Minions {
    image: Handle<Image>,
    layout: Handle<TextureAtlasLayout>,
    quad: Handle<Mesh>,
}

/// One dome per footing, drawn at startup in that footing's [`swatch`] colours.
#[derive(Resource)]
struct Mounds {
    image: Handle<Image>,
    layout: Handle<TextureAtlasLayout>,
}

/// 2:1 and wider than a minion, so the ground reads as broken either side.
const MOUND_FRAME: UVec2 = UVec2::new(48, 16);

#[derive(Component)]
struct Mound {
    left: Timer,
    /// Stored because it derives from the hole's size in `summoning`.
    size: Vec2,
}

/// Share of the hole the heap may fill, across and up, so it stays inside the
/// churn. Up is under half: the heap grows from the hole's middle.
const MOUND_SHARE: Vec2 = Vec2::new(0.62, 0.3);

/// How long the heap outlasts the climb, as a share of [`SURFACING`].
const MOUND_SETTLES: f32 = 0.35;

fn mounds() -> Image {
    let (wide, tall) = (MOUND_FRAME.x as usize, MOUND_FRAME.y as usize);
    let width = wide * Footing::ALL.len();
    let mut data = vec![0u8; width * tall * 4];

    for (at, kind) in Footing::ALL.iter().enumerate() {
        for y in 0..tall {
            let up = 1.0 - (y as f32 + 0.5) / tall as f32;
            // A cubed profile flattens the crown: ground pushed up, not an egg.
            let half = (1.0 - up.powf(3.0)).sqrt() * (wide as f32 / 2.0);
            for x in 0..wide {
                let off = (x as f32 + 0.5) - wide as f32 / 2.0;
                if off.abs() > half {
                    continue;
                }
                let shoulder = (off.abs() / half.max(1.0)).powi(2);
                // Never the lightest step: dirt brighter than the minion reads as snow.
                let step = match up - shoulder * 0.45 {
                    lit if lit > 0.66 => 4,
                    lit if lit > 0.42 => 3,
                    lit if lit > 0.18 => 2,
                    _ => 1,
                };
                let [r, g, b] = swatch(*kind, step);
                let out = ((y * width) + at * wide + x) * 4;
                data[out..out + 4].copy_from_slice(&[r, g, b, u8::MAX]);
            }
        }
    }

    Image::new(
        Extent3d {
            width: width as u32,
            height: tall as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn heap(commands: &mut Commands, art: &Mounds, at: Vec2, kind: Footing) {
    let room = summoning::pit_span() * MOUND_SHARE;
    let size = room / MOUND_FRAME.as_vec2();
    commands.spawn((
        Mound {
            left: Timer::from_seconds(SURFACING * (1.0 + MOUND_SETTLES), TimerMode::Once),
            size,
        },
        Sprite {
            image: art.image.clone(),
            texture_atlas: Some(TextureAtlas {
                layout: art.layout.clone(),
                index: kind_index(kind) as usize,
            }),
            ..default()
        },
        // Anchored at the bottom so growing pushes it up out of the ground.
        Anchor::BOTTOM_CENTER,
        Transform::from_translation(at.extend(sort_z_at(at.y) - MOUND_DEPTH)),
    ));
}

fn settle_mounds(
    mut commands: Commands,
    time: Res<Time>,
    mut mounds: Query<(Entity, &mut Mound, &mut Transform)>,
) {
    for (entity, mut mound, mut at) in &mut mounds {
        if mound.left.tick(time.delta()).is_finished() {
            commands.entity(entity).despawn();
            continue;
        }
        let through = mound.left.fraction();
        let climbing = 1.0 / (1.0 + MOUND_SETTLES);
        let up = if through < climbing {
            let out = through / climbing;
            out * out
        } else {
            1.0 - (through - climbing) / (1.0 - climbing)
        };
        at.scale = Vec3::new(mound.size.x, mound.size.y * up.max(0.0), 1.0);
    }
}

/// Drawn just under the minion it is pushing up.
const MOUND_DEPTH: f32 = 0.5;

#[derive(Resource)]
struct RawGolem(Vec<Handle<Image>>);

/// Which row to show, independent of the form. [`Pose::Chopping`] only exists
/// in the risen form.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pose {
    Idle,
    Walk,
    Hurt,
    Dying,
    Chopping,
}

#[derive(Component)]
pub struct Minion {
    pub kind: Footing,
    facing: Facing,
    pub(crate) owner: Entity,
    left: Timer,
    /// A `Duration`, not a summed `f32` share, which drifted short of one over a
    /// whole growing.
    near: Duration,
    wet: bool,
    walking: bool,
    /// The spell's `power` at casting, kept for as long as it stays.
    hits_for: u32,
    /// Held so it does not flip between two equidistant trees.
    felling: Option<Entity>,
    swinging: Timer,
    /// Held until out of [`FORGET`] range.
    quarry: Option<Entity>,
    cooling: Timer,
    flinch: Timer,
    /// [`consider`] gives no orders while this runs.
    surfacing: Timer,
    /// Time without progress toward its goal, and the nearest it has got; see
    /// [`give_up`].
    stuck: Timer,
    closest: f32,
    /// A tree it gave up on, ignored until the timer runs out; otherwise it would
    /// re-pick the same nearest tree at once.
    shunned: Option<(Entity, Timer)>,
    /// A tree waits on this, as online.
    alert: rareicon_world::stance::Alert,
    /// A flag because a paused timer still reads as finished.
    risen: bool,
    dying: bool,
}

/// A minion belonging to `owner` and nothing else, for tests elsewhere that
/// need one standing somewhere -- `scenery::portal`'s, which checks it is
/// carried through a gate rather than left to walk.
#[cfg(test)]
pub(crate) fn heeling(owner: Entity) -> Minion {
    Minion {
        kind: Footing::Grass,
        facing: Facing::Front,
        owner,
        left: Timer::default(),
        near: Duration::ZERO,
        surfacing: Timer::default(),
        risen: true,
        wet: false,
        walking: false,
        dying: false,
        felling: None,
        swinging: Timer::default(),
        quarry: None,
        hits_for: 0,
        cooling: Timer::default(),
        flinch: Timer::default(),
        stuck: Timer::default(),
        closest: f32::INFINITY,
        shunned: None,
        alert: rareicon_world::stance::Alert::default(),
    }
}

impl Minion {
    /// A golem's pace scales with its size; a risen one walks at its own.
    fn pace(&self, size: f32) -> f32 {
        if self.risen {
            RISEN_WALK
        } else {
            WALK_SPEED * size
        }
    }

    fn grown(&self) -> f32 {
        minion_grown(self.near.as_secs_f32())
    }

    fn pose_of(&self, pose: Pose) -> Clip {
        if self.risen {
            risen_clip(
                match pose {
                    Pose::Idle => Motion::Idle,
                    Pose::Walk => Motion::Walk,
                    Pose::Hurt => Motion::Hurt,
                    Pose::Dying => Motion::Death,
                    Pose::Chopping => Motion::Chop,
                },
                self.facing,
            )
        } else {
            clip(
                wading(
                    match pose {
                        Pose::Idle | Pose::Chopping => Motion::Idle,
                        Pose::Walk => Motion::Walk,
                        Pose::Hurt => Motion::Hurt,
                        Pose::Dying => Motion::Death,
                    },
                    self.wet,
                ),
                self.facing,
            )
        }
    }

    fn cells(&self) -> Cells {
        if self.risen {
            risen_cells()
        } else {
            cells(self.kind)
        }
    }

    /// `&'static str` because `harvest::Quarry` names are, and this is read every
    /// frame the cursor hovers.
    pub fn called(&self) -> &'static str {
        titled(self.kind)
    }

    /// Scaled by the drawn size, so a newborn is proportionally harder to click.
    pub fn body(&self, scale: Vec2) -> Quarry {
        let up = match self.risen {
            true => RISEN.ground_row(),
            false => ground_row(),
        };
        Quarry {
            top: up * scale.y.abs(),
            wide: MINION_GROUND.x * scale.x.abs(),
            name: self.called(),
        }
    }
}

/// A footprint solid only to other minions: a [`Blocking`] minion could pen the
/// player against a rock.
#[derive(Component, Clone, Copy)]
struct Crowd {
    half: Vec2,
}

/// Half-extents of a minion's footprint at full size, in world units.
const MINION_GROUND: Vec2 = Vec2::new(5.0, 3.0);

/// Radius of a minion's own feet at full size; see [`solid::settle`].
const MINION_FEET: f32 = 4.0;

/// One: the risen pack's 64px cell already stands a person tall.
const RISEN_SIZE: f32 = 1.0;

/// Marks a minion whose art has been swapped; [`Minion::risen`] is set a frame
/// earlier, and this stops [`rise`] re-swapping every frame.
#[derive(Component)]
struct Grown;

/// The child carrying the pool of dark a minion keeps off the ground.
#[derive(Component)]
struct Shade;

/// Where one kind's clips sit in the atlas: a column offset, not a row one.
pub(crate) fn cells(kind: Footing) -> Cells {
    Cells {
        columns: columns(),
        first: kind_index(kind) * frames_wide(),
    }
}

/// What a minion of each footing is called.
///
/// Written out rather than built from [`Footing::name`], which is prose in
/// the middle of a sentence ("wet sand") and wants capitalising to be a
/// name. Held to that prose by [`every_footing_names_its_minion`], so a
/// footing renamed in `world::terrain` cannot leave a minion called after
/// ground that no longer exists.
pub fn titled(kind: Footing) -> &'static str {
    match kind {
        Footing::Water => "Minion of Water",
        Footing::Shore => "Minion of Wet Sand",
        Footing::Hollow => "Minion of Hollow",
        Footing::Sand => "Minion of Sand",
        Footing::Trail => "Minion of Trail",
        Footing::Earth => "Minion of Bare Earth",
        Footing::DryGrass => "Minion of Dry Grass",
        Footing::Grass => "Minion of Grass",
    }
}

fn kind_index(kind: Footing) -> u32 {
    Footing::ALL
        .iter()
        .position(|footing| *footing == kind)
        .expect("every footing is in Footing::ALL") as u32
}

pub(crate) fn clip(motion: Motion, facing: Facing) -> Clip {
    Clip {
        row: block(motion) * FACINGS + row(facing),
        ..GOLEM.timed(motion)
    }
}

pub struct MinionPlugin;

impl Plugin for MinionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Minded>()
            .add_systems(Startup, load_sheets)
            .add_systems(Update, stitch_sheets.run_if(resource_exists::<RawGolem>))
            // Against a server the summoning is asked for rather than done --
            // see `net::minions`, which sends it and dresses what comes back.
            .add_systems(
                Update,
                raise
                    .in_set(GameSet::Simulate)
                    .run_if(resource_exists::<Minions>)
                    .run_if(not(resource_exists::<crate::net::Online>)),
            )
            // `rise` first so the risen sheet is on before any clip is picked;
            // `stagger` before `consider` so a blow interrupts this frame.
            // Both are what a minion looks like and run wherever it came from.
            .add_systems(Update, (rise, stagger).chain().in_set(GameSet::Movement))
            // What it is doing and which way it faces, where the server is the
            // one walking it. `carry_out` answers this alone and is off
            // online, so a minion slid about in the idle it rose with, facing
            // the way it was born.
            .add_systems(
                Update,
                crate::actor::afoot::follow_server::<Minion>
                    .in_set(GameSet::Movement)
                    .after(stagger)
                    .run_if(resource_exists::<crate::net::Online>),
            )
            // And the clip that state plays, whoever settled it. Registered
            // for both, which is what stops the answer existing on one side
            // only.
            .add_systems(
                Update,
                crate::actor::afoot::draw_state::<Minion>.in_set(GameSet::Present),
            )
            // Where it goes, which online is the server's and is overwritten a
            // moment later by `net::bodies::follow_server` -- so it is not run
            // at all rather than run and thrown away.
            .add_systems(
                Update,
                // `keep_out` last, so it settles where the frame left the minion.
                (consider, carry_out, keep_out)
                    .chain()
                    .in_set(GameSet::Movement)
                    .after(stagger)
                    .run_if(not(resource_exists::<crate::net::Online>)),
            )
            .add_systems(
                Update,
                (
                    // Online the hour is the server's: it says when a minion
                    // rises, and takes away one that crumbles.
                    expire
                        .in_set(GameSet::Simulate)
                        .run_if(not(resource_exists::<crate::net::Online>)),
                    (draw, settle_mounds, lay_shadows)
                        .chain()
                        .in_set(GameSet::Present),
                )
                    .chain()
                    // After `animate`, so a finished death clip despawns the same frame.
                    .after(crate::actor::fauna::animate),
            );
    }
}

fn load_sheets(mut commands: Commands, assets: Res<AssetServer>) {
    let sheets = GOLEM
        .sheets()
        .into_iter()
        .map(|path| assets.load(path))
        .collect();
    commands.insert_resource(RawGolem(sheets));

    // Loaded now, but stitched per footing on first rise.
    let risen = RISEN
        .sheets()
        .into_iter()
        .map(|path| assets.load(path))
        .collect();
    commands.insert_resource(RawEris(risen));
}

/// Runs until the sheets load. On a malformed pack it inserts nothing, and the
/// spell raises nothing rather than a garbled minion.
fn stitch_sheets(
    mut commands: Commands,
    raw: Res<RawGolem>,
    mut images: ResMut<Assets<Image>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut quads: ResMut<shadow::ShadowQuads>,
) {
    let mut sheets = Vec::with_capacity(raw.0.len());
    for handle in &raw.0 {
        let Some(sheet) = images.get(handle) else {
            return;
        };
        sheets.push(sheet);
    }

    let Some(atlas) = stitch(&sheets) else {
        warn!("the golem sheets are not what was expected; there will be no minions");
        commands.remove_resource::<RawGolem>();
        return;
    };

    let image = images.add(atlas);
    crate::dev::reload::remade(&mut commands, &raw.0, &image, stitch);

    commands.insert_resource(Minions {
        image,
        layout: layouts.add(TextureAtlasLayout::from_grid(
            *FRAME,
            columns(),
            rows(),
            None,
            None,
        )),
        quad: quads.of(&mut meshes, FRAME.y, ground_row() as u32),
    });
    commands.insert_resource(Mounds {
        image: images.add(mounds()),
        layout: layouts.add(TextureAtlasLayout::from_grid(
            MOUND_FRAME,
            Footing::ALL.len() as u32,
            1,
            None,
            None,
        )),
    });
    commands.insert_resource(RisenArt {
        layout: layouts.add(RISEN.grid()),
        sheets: [const { None }; Footing::ALL.len()],
        quad: quads.of(&mut meshes, RISEN.frame().y, RISEN.ground_row() as u32),
    });
    commands.remove_resource::<RawGolem>();
}

/// `None` if any sheet is not rgba8, is the wrong shape, or holds a colour
/// outside the pack's seven.
fn stitch(sheets: &[&Image]) -> Option<Image> {
    if sheets.len() != GOLEM.motions().count() {
        return None;
    }

    let width = columns() * FRAME.x;
    let height = rows() * FRAME.y;
    let mut data = vec![0u8; (width * height * 4) as usize];

    for (motion, sheet) in GOLEM.motions().zip(sheets) {
        let source = sheet.data.as_ref()?;
        let (from_width, from_height) = (sheet.width(), sheet.height());
        if source.len() != (from_width * from_height * 4) as usize {
            return None;
        }
        if from_height != GOLEM.stacked(motion).0 * FRAME.y
            || !from_width.is_multiple_of(FRAME.x)
            || from_width / FRAME.x < GOLEM.frames(motion)
        {
            return None;
        }

        for facing in FACING_ORDER {
            let (pack, mirrored) = pack_row(motion, facing);
            let row = block(motion) * FACINGS + row(facing);
            for kind in Footing::ALL {
                let left = (kind_index(kind) * frames_wide() * FRAME.x) as usize;
                for frame in 0..GOLEM.frames(motion) {
                    for line in 0..FRAME.y as usize {
                        let from = ((pack * FRAME.y) as usize + line) * from_width as usize
                            + (frame * FRAME.x) as usize;
                        let to = ((row * FRAME.y) as usize + line) * width as usize
                            + left
                            + (frame * FRAME.x) as usize;
                        for pixel in 0..FRAME.x as usize {
                            let read = if mirrored {
                                FRAME.x as usize - 1 - pixel
                            } else {
                                pixel
                            };
                            let at = (from + read) * 4;
                            let was: [u8; 4] = source[at..at + 4].try_into().ok()?;
                            let now = filled(was, kind)?;
                            let out = (to + pixel) * 4;
                            data[out..out + 4].copy_from_slice(&now);
                        }
                    }
                }
            }
        }
    }

    Some(Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ))
}

/// Off `summoning::Opened`, so a refused cast raises nothing. The footing is
/// read where the hole was dug, not under the caster, who may have moved.
fn raise(
    mut commands: Commands,
    mut opened: MessageReader<summoning::Opened>,
    minions: Res<Minions>,
    heaps: Option<Res<Mounds>>,
    art: Option<Res<ShadowArt>>,
    mut inks: ResMut<Assets<ShadowMaterial>>,
    mut party: ResMut<Party>,
) {
    for cast in opened.read() {
        if !cast.spell.summons() {
            continue;
        }
        let from = cast.at;
        let kind = terrain::footing_at(tile_under(from));

        if let Some(heaps) = heaps.as_deref() {
            heap(&mut commands, heaps, from, kind);
        }
        let raised = spawn(
            &mut commands,
            &minions,
            art.as_deref(),
            &mut inks,
            cast.who,
            kind,
            from,
            cast.spell,
        );
        // Enlisted so `fauna`'s aggro queries see it as on the player's side.
        party.enlist(&mut commands, raised, titled(kind));
    }
}

fn tile_under(at: Vec2) -> IVec2 {
    (at / TILE_SIZE as f32).floor().as_ivec2()
}

fn spawn(
    commands: &mut Commands,
    minions: &Minions,
    art: Option<&ShadowArt>,
    inks: &mut Assets<ShadowMaterial>,
    owner: Entity,
    kind: Footing,
    at: Vec2,
    spell: Spell,
) -> Entity {
    let minion = commands.spawn_empty().id();
    outfit(
        commands,
        minion,
        minions,
        art,
        inks,
        owner,
        kind,
        at,
        spell.seconds(),
        spell.power().max(0) as u32 * crate::actor::stats::SCALE,
    );
    minion
}

/// Everything a minion is, put onto a body that already exists.
///
/// Split out of [`spawn`] for `net::minions`, which is handed an entity by
/// replication rather than making one. One definition rather than two, or the
/// minion somebody else sees is not the minion its owner does.
#[allow(clippy::too_many_arguments)]
pub fn outfit(
    commands: &mut Commands,
    minion: Entity,
    minions: &Minions,
    art: Option<&ShadowArt>,
    inks: &mut Assets<ShadowMaterial>,
    owner: Entity,
    kind: Footing,
    at: Vec2,
    seconds: f32,
    hits_for: u32,
) {
    let wet = terrain::is_water(tile_under(at));
    let facing = Facing::Front;
    let clip = clip(wading(Motion::Idle, wet), facing);
    let cells = cells(kind);
    let index = cells.first + clip.row * cells.columns;

    commands.entity(minion).insert((
        Minion {
            kind,
            facing,
            owner,
            left: Timer::from_seconds(seconds, TimerMode::Once),
            near: Duration::ZERO,
            surfacing: Timer::from_seconds(SURFACING, TimerMode::Once),
            risen: false,
            wet,
            walking: false,
            dying: false,
            felling: None,
            swinging: ready(BETWEEN_SWINGS),
            quarry: None,
            hits_for,
            cooling: Timer::from_seconds(BETWEEN_SHOVES, TimerMode::Once),
            flinch: Timer::from_seconds(STAGGER, TimerMode::Once),
            stuck: Timer::from_seconds(PATIENCE, TimerMode::Once),
            closest: f32::INFINITY,
            shunned: None,
            alert: rareicon_world::stance::Alert::default(),
        },
        rareicon_world::sheet::NpcId::of("minion").bundle(),
        // Ours but not a party member: no roster slot, still off-limits to
        // companions.
        crate::actor::party::Ours,
        Orders::default(),
        golem(minions, kind, clip, at),
        Crowd {
            half: MINION_GROUND * NEWBORN,
        },
    ));

    if let Some(art) = art {
        commands.spawn((
            ChildOf(minion),
            Shade,
            // No `Transform` here: `pool_bundle` carries one, and a duplicate
            // component in a bundle panics at spawn.
            shadow::pool_bundle(art, Vec2::ZERO),
        ));
    }

    commands.spawn((
        ChildOf(minion),
        Silhouette,
        shadow::Shape(minions.quad.clone()),
        shadow::Ink(inks.add(ShadowMaterial {
            ink: shadow::ink(),
            cell: cell_uv(index as usize),
            throw: Lit::default().throw.extend(0.0).extend(0.0),
            sheet: minions.image.clone(),
        })),
        Transform::from_xyz(0.0, 0.0, shadow::SILHOUETTE_Z),
        // `iso::shadow` draws only a silhouette that can be seen.
        Visibility::Inherited,
    ));
}

/// What is seen of a golem of `kind` playing `clip`, without what it does:
/// the museum stands this on a plinth.
pub(crate) fn golem(minions: &Minions, kind: Footing, clip: Clip, at: Vec2) -> impl Bundle {
    let cells = cells(kind);
    (
        Playing::new(clip, cells),
        Sprite {
            image: minions.image.clone(),
            texture_atlas: Some(TextureAtlas {
                layout: minions.layout.clone(),
                index: (cells.first + clip.row * cells.columns) as usize,
            }),
            ..default()
        },
        GOLEM.foot(),
        Transform::from_translation(at.extend(sort_z_at(at.y))),
        (Caster, Lit::default()),
    )
}

/// A timer that has already run out, so a new minion can act at once.
fn ready(seconds: f32) -> Timer {
    let mut timer = Timer::from_seconds(seconds, TimerMode::Once);
    timer.tick(Duration::from_secs_f32(seconds));
    timer
}

/// Recomputed from the layout because the shadow shader samples the raw texture.
fn cell_uv(index: usize) -> Vec4 {
    let (columns, rows) = (columns(), rows());
    Vec4::new(
        (index % columns as usize) as f32 / columns as f32,
        (index / columns as usize) as f32 / rows as f32,
        1.0 / columns as f32,
        1.0 / rows as f32,
    )
}

// ---------------------------------------------------------------------------
// Behaviour
// ---------------------------------------------------------------------------
//
// [`consider`] asks the tree for [`Order`]s; [`carry_out`] is the only system
// that moves a minion, so deciding and moving cannot pull against each other.

use bevy_behavior::{BehaviorContext, BehaviorNode, NodeStatus, Selector, TickCooldown};

/// A per-frame snapshot, so nodes are pure functions testable without a `World`.
struct Sight {
    here: Vec2,
    owner: Option<Vec2>,
    quarry: Option<(Entity, Vec2)>,
    /// Tree, position and trunk radius: reach is measured from the bark, or it
    /// would walk into the trunk. `None` until risen.
    wood: Option<(Entity, Vec2, f32)>,
    able: bool,
    may_shove: bool,
    may_swing: bool,
}

impl Sight {
    fn owner_distance(&self) -> Option<f32> {
        self.owner.map(|owner| self.here.distance(owner))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Order {
    WalkTo { goal: Vec2, stop: f32 },
    Face(Vec2),
    Shove(Entity),
    Swing(Entity),
}

/// First in the selector: a threat outranks any job.
struct Fight;

impl BehaviorNode<Sight, Order> for Fight {
    fn evaluate(&self, sight: &Sight, _ctx: &mut BehaviorContext<'_>) -> (NodeStatus, Vec<Order>) {
        let Some((quarry, there)) = sight.quarry else {
            return (NodeStatus::Failure, vec![]);
        };
        if sight.here.distance(there) <= REACH {
            let mut orders = vec![Order::Face(there)];
            if sight.may_shove {
                orders.push(Order::Shove(quarry));
            }
            return (NodeStatus::Running, orders);
        }
        (
            NodeStatus::Running,
            vec![Order::WalkTo {
                goal: there,
                stop: REACH,
            }],
        )
    }
}

/// Fails past [`LEASH`] from its owner, leaving the next node to bring it back.
struct Fell;

impl BehaviorNode<Sight, Order> for Fell {
    fn evaluate(&self, sight: &Sight, _ctx: &mut BehaviorContext<'_>) -> (NodeStatus, Vec<Order>) {
        let Some((wood, there, bark)) = sight.wood else {
            return (NodeStatus::Failure, vec![]);
        };
        if sight.owner_distance().is_some_and(|far| far > LEASH) {
            return (NodeStatus::Failure, vec![]);
        }
        let reach = CHOPPING_RANGE + bark;
        if sight.here.distance(there) <= reach {
            let mut orders = vec![Order::Face(there)];
            if sight.may_swing {
                orders.push(Order::Swing(wood));
            }
            return (NodeStatus::Running, orders);
        }
        (
            NodeStatus::Running,
            vec![Order::WalkTo {
                goal: there,
                stop: reach,
            }],
        )
    }
}

/// Last; fails only when the owner is gone, leaving the minion standing.
struct Heel;

impl BehaviorNode<Sight, Order> for Heel {
    fn evaluate(&self, sight: &Sight, _ctx: &mut BehaviorContext<'_>) -> (NodeStatus, Vec<Order>) {
        let Some(owner) = sight.owner else {
            return (NodeStatus::Failure, vec![]);
        };
        (
            NodeStatus::Running,
            vec![Order::WalkTo {
                goal: owner,
                stop: HEEL,
            }],
        )
    }
}

/// Stateless, so one tree serves every minion.
#[derive(Resource)]
struct Minded(Selector<Sight, Order>);

impl Default for Minded {
    fn default() -> Self {
        Self(Selector {
            children: vec![Box::new(Fight), Box::new(Fell), Box::new(Heel)],
        })
    }
}

/// A component so it goes with the minion and tests can preset it.
#[derive(Component, Default)]
struct Orders(Vec<Order>);

/// Off [`Struck`] rather than [`Hurt`], so a guarded blow does not flinch it.
fn stagger(mut landed: MessageReader<Struck>, mut minions: Query<(&mut Minion, &mut Playing)>) {
    for blow in landed.read() {
        let Ok((mut minion, mut playing)) = minions.get_mut(blow.who) else {
            continue;
        };
        if minion.dying {
            continue;
        }
        minion.flinch.reset();
        playing.play(minion.pose_of(Pose::Hurt));
    }
}

/// Writes only [`Orders`] and the minion's memory (targets, time near its
/// owner); it never moves anything.
fn consider(
    time: Res<Time>,
    mind: Res<Minded>,
    mut minions: Query<(&mut Minion, &mut Orders, &Transform), Without<Dead>>,
    owners: Query<&Transform, Without<Minion>>,
    quarry: Query<
        (Entity, &Transform),
        (
            With<crate::actor::vitals::Hostile>,
            Without<Dead>,
            // `Ours`, not `PartyMember`, so fellow minions are excluded too.
            Without<crate::actor::party::Ours>,
        ),
    >,
    wood: Query<(Entity, &GlobalTransform, Option<&Blocking>, &Rooted), Without<Falling>>,
    mut ticks: Local<u64>,
) {
    *ticks = ticks.wrapping_add(1);
    // The nodes keep their clocks on the minion; these exist only because a
    // context requires them.
    let (mut spare, mut shared) = (TickCooldown::new(0), TickCooldown::new(0));

    for (mut minion, mut orders, at) in &mut minions {
        orders.0.clear();
        if minion.dying || !minion.surfacing.is_finished() {
            continue;
        }
        let here = at.translation.truncate();
        let owner = owners
            .get(minion.owner)
            .ok()
            .map(|at| at.translation.truncate());

        if owner.is_some_and(|owner| here.distance(owner) <= NEAR_ENOUGH) {
            minion.near += time.delta();
        }

        let held = minion.quarry.and_then(|held| {
            let (entity, at) = quarry.get(held).ok()?;
            let there = at.translation.truncate();
            (here.distance(there) <= FORGET).then_some((entity, there, ()))
        });
        let seen = held.or_else(|| {
            nearest(
                here,
                NOTICE,
                quarry
                    .iter()
                    .map(|(e, at)| (e, at.translation.truncate(), ())),
            )
        });
        let seen = seen.map(|(entity, there, ())| (entity, there));
        minion.quarry = seen.map(|(entity, _)| entity);
        minion.alert.calm(time.delta_secs());
        if seen.is_some() {
            minion.alert.fought();
        }

        let shunned = match minion.shunned.as_mut() {
            Some((tree, patience)) => {
                let tree = *tree;
                match patience.tick(time.delta()).is_finished() {
                    true => {
                        minion.shunned = None;
                        None
                    }
                    false => Some(tree),
                }
            }
            None => None,
        };

        let wood = if minion.risen && minion.alert.at_peace() {
            let held = minion.felling.and_then(|held| {
                let (entity, at, trunk, _) = wood.get(held).ok()?;
                Some((entity, at.translation().truncate(), bark(trunk)))
            });
            held.or_else(|| {
                nearest(
                    here,
                    SEES_WOOD,
                    wood.iter()
                        .filter(|(e, _, _, _)| Some(*e) != shunned)
                        .filter(|(_, at, _, _)| {
                            here.distance_squared(at.translation().truncate())
                                <= SEES_WOOD * SEES_WOOD
                        })
                        // A minion picks its own work, so it is the one that
                        // has to leave standing what the party would: the young,
                        // the planted, and a town's own.
                        .filter(|(_, at, _, rooted)| {
                            rareicon_world::props::helpers_fell(rareicon_world::props::Felling {
                                stage: crate::scenery::tree::stage_of(rooted.drawing),
                                planted: rooted.planted,
                            }) && rareicon_world::props::helpers_gather(
                                crate::world::chunk::world_to_tile(at.translation().truncate()),
                            )
                        })
                        .map(|(e, at, trunk, _)| (e, at.translation().truncate(), bark(trunk))),
                )
            })
        } else {
            None
        };
        let wood = wood.filter(|(entity, _, _)| Some(*entity) != shunned);
        minion.felling = wood.map(|(entity, _, _)| entity);

        // Progress is measured toward the tree if any, else the owner.
        let toward = wood
            .map(|(_, there, _)| here.distance(there))
            .or_else(|| owner.map(|owner| here.distance(owner)));
        match toward {
            Some(far) if far + PROGRESS < minion.closest => {
                minion.closest = far;
                minion.stuck.reset();
            }
            Some(_) => {
                if minion.stuck.tick(time.delta()).is_finished() {
                    give_up(&mut minion);
                }
            }
            None => {
                minion.closest = f32::INFINITY;
                minion.stuck.reset();
            }
        }

        let sight = Sight {
            here,
            owner,
            quarry: seen,
            wood,
            able: minion.flinch.is_finished(),
            may_shove: minion.cooling.is_finished(),
            may_swing: minion.swinging.is_finished(),
        };

        // Mid-flinch it decides nothing, leaving the hurt clip to play.
        if !sight.able {
            continue;
        }

        let mut ctx = BehaviorContext {
            current_tick: *ticks,
            per_npc: &mut spare,
            global: &mut shared,
        };
        let (_, decided) = mind.0.evaluate(&sight, &mut ctx);
        orders.0 = decided;
    }
}

/// Only a tree is given up on; the owner is always followed, so for it the
/// clock just restarts.
fn give_up(minion: &mut Minion) {
    minion.closest = f32::INFINITY;
    minion.stuck.reset();
    if let Some(tree) = minion.felling.take() {
        minion.shunned = Some((tree, Timer::from_seconds(SHUNNED, TimerMode::Once)));
    }
}

fn nearest<T: Copy>(
    here: Vec2,
    reach: f32,
    things: impl Iterator<Item = (Entity, Vec2, T)>,
) -> Option<(Entity, Vec2, T)> {
    let mut found: Option<((Entity, Vec2, T), f32)> = None;
    for (entity, there, extra) in things {
        let far = here.distance(there);
        if far > reach || found.is_some_and(|(_, nearest)| far >= nearest) {
            continue;
        }
        found = Some(((entity, there, extra), far));
    }
    found.map(|(what, _)| what)
}

/// Zero for trees with no footprint, such as saplings.
fn bark(trunk: Option<&Blocking>) -> f32 {
    trunk.map_or(0.0, |trunk| trunk.half.x.max(trunk.half.y))
}

/// Turns tried, in radians, nearest first and alternating sides. The last pair
/// exceed a right angle so a cornered minion can back out.
const DEFLECTIONS: [f32; 9] = [0.0, 0.4, -0.4, 0.8, -0.8, 1.2, -1.2, 1.9, -1.9];

/// Zero when every deflection is blocked, so [`give_up`] can notice.
fn steer(here: Vec2, want: Vec2, feet: f32, solids: &Solids) -> Vec2 {
    for turn in DEFLECTIONS {
        let tried = Vec2::from_angle(turn).rotate(want);
        let ahead = here + tried;
        if !solids.taken(ahead, feet) && crate::actor::solid::off_rock(ahead).is_none() {
            return tried;
        }
    }
    Vec2::ZERO
}

impl Minion {
    #[cfg_attr(not(feature = "net"), allow(dead_code, reason = "only a server says"))]
    pub fn rise_now(&mut self) {
        self.risen = true;
    }

    #[cfg_attr(not(feature = "net"), allow(dead_code, reason = "only a server says"))]
    pub fn risen(&self) -> bool {
        self.risen
    }
}

/// Dying, flinching and surfacing are left alone: those are played out by
/// whatever set them, and an idle written over the top would restart the clip
/// every frame.
impl crate::actor::afoot::Afoot for Minion {
    /// Never reached: the server takes away a minion beaten down to nothing,
    /// and alone `carry_out` plays its own ending.
    fn slain(&mut self, _playing: &mut Playing, _delta: f32) {}

    fn facing(&self) -> Facing {
        self.facing
    }

    /// The server counts a risen minion's swings at a tree.
    fn strike(&mut self, facing: Facing, playing: &mut Playing) {
        if !self.risen {
            return;
        }
        self.facing = facing;
        self.swinging.reset();
        playing.restart(risen_clip(Motion::Chop, self.facing));
    }

    fn afoot(&mut self, going: Vec2, _delta: f32) {
        if self.dying || !self.flinch.is_finished() || !self.surfacing.is_finished() {
            return;
        }
        self.walking = going.length_squared() > CREEP * CREEP;
        if let Some(facing) = Facing::of(going, self.facing) {
            self.facing = facing;
        }
    }

    fn clip(&self) -> Option<Clip> {
        // Mid-chop as `carry_out` measures it: a risen minion's swing runs the
        // length of the clip, and standing it back up in the middle of one
        // would cut the axe off half way down.
        let mid_swing = self.risen
            && self.swinging.elapsed_secs()
                < RISEN.frames(Motion::Chop) as f32 * RISEN.hold(Motion::Chop);
        if self.dying || !self.flinch.is_finished() || !self.surfacing.is_finished() || mid_swing {
            return None;
        }
        Some(self.pose_of(match self.walking {
            true => Pose::Walk,
            false => Pose::Idle,
        }))
    }
}

/// The only system that moves a minion.
fn carry_out(
    time: Res<Time>,
    mut blows: MessageWriter<Hurt>,
    mut bites: MessageWriter<Bite>,
    mut minions: Query<(Entity, &mut Minion, &mut Playing, &mut Transform, &Orders), Without<Dead>>,
    solids: Res<Solids>,
) {
    let delta = time.delta_secs();
    // Other minions are left out: crowding is settled by [`keep_out`], and
    // steering around them would block spots a neighbour is about to leave.
    for (entity, mut minion, mut playing, mut at, orders) in &mut minions {
        minion.cooling.tick(time.delta());
        minion.swinging.tick(time.delta());
        minion.flinch.tick(time.delta());

        let size = if minion.risen {
            RISEN_SIZE
        } else {
            NEWBORN + (FULL_GROWN - NEWBORN) * swelling(minion.grown())
        };

        // Gripped at the feet, so scaling height from zero raises it out of the ground.
        let out = minion.surfacing.tick(time.delta()).fraction();
        let up = if minion.surfacing.is_finished() {
            1.0
        } else {
            out * out
        };
        let scale = Vec3::new(size, size * up, 1.0);
        if at.scale != scale {
            at.scale = scale;
        }
        if !minion.surfacing.is_finished() {
            playing.play(minion.pose_of(Pose::Idle));
            continue;
        }

        if minion.dying || !minion.flinch.is_finished() {
            continue;
        }

        let mut pose = Pose::Idle;
        minion.walking = false;
        for order in &orders.0 {
            match *order {
                Order::Face(there) => {
                    minion.facing =
                        Facing::toward(there - at.translation.truncate(), minion.facing);
                }
                Order::WalkTo { goal, stop } => {
                    let here = at.translation.truncate();
                    let toward = goal - here;
                    let far = toward.length();
                    let gap = (far - stop).max(0.0);
                    let speed = (gap * EAGERNESS).min(minion.pace(at.scale.x));
                    if let Some(facing) = Facing::of(toward, minion.facing) {
                        minion.facing = facing;
                    }
                    if speed <= CREEP || far <= 0.0 {
                        continue;
                    }
                    let want = (toward / far * speed * delta).clamp_length_max(gap);
                    let step = steer(here, want, MINION_FEET * at.scale.x, &solids);
                    if step == Vec2::ZERO {
                        continue;
                    }
                    let next = here + step;
                    at.translation = next.extend(sort_z_at(next.y));
                    minion.wet = terrain::is_water(tile_under(next));
                    minion.walking = true;
                    pose = Pose::Walk;
                }
                Order::Shove(target) => {
                    minion.cooling.reset();
                    blows.write(Hurt {
                        target,
                        // Credited to the minion, so the target turns on it, not the owner.
                        from: Some(entity),
                        amount: minion.hits_for,
                        guarded: true,
                        soaked: true,
                    });
                }
                Order::Swing(tree) => {
                    minion.swinging.reset();
                    bites.write(Bite {
                        at: tree,
                        from: Some(at.translation.truncate()),
                    });
                    // `restart`: `play` is a no-op on the clip already running, and the
                    // axe would never come down again.
                    playing.restart(risen_clip(Motion::Chop, minion.facing));
                    pose = Pose::Chopping;
                }
            }
        }

        // Swing orders arrive once per [`BETWEEN_SWINGS`]; leave the chop clip
        // alone until it finishes, or the idle paints over it after one frame.
        let mid_swing = minion.risen
            && minion.swinging.elapsed_secs()
                < RISEN.frames(Motion::Chop) as f32 * RISEN.hold(Motion::Chop);

        if pose != Pose::Chopping && !mid_swing {
            playing.play(minion.pose_of(pose));
        }
    }
}

/// A minion kept company enough rises, by [`minion_fate`]; one whose hours are up
/// first plays its death (or sink, in water) and is despawned.
fn expire(
    mut commands: Commands,
    time: Res<Time>,
    mut minions: Query<(Entity, &mut Minion, &mut Playing)>,
) {
    for (entity, mut minion, mut playing) in &mut minions {
        if minion.dying {
            if playing.done() {
                commands.entity(entity).despawn();
            }
            continue;
        }
        if minion.risen {
            continue;
        }
        let up = minion.left.tick(time.delta()).is_finished();
        match minion_fate(minion.near.as_secs_f32(), up) {
            MinionFate::Stays => {}
            MinionFate::Rises => minion.risen = true,
            MinionFate::Crumbles => {
                minion.dying = true;
                playing.play(minion.pose_of(Pose::Dying));
            }
        }
    }
}

fn draw(mut minions: Query<(&mut Transform, &mut Crowd), With<Minion>>) {
    for (mut at, mut crowd) in &mut minions {
        let here = at.translation.truncate();
        let translation = here.extend(sort_z_at(here.y));
        if at.translation != translation {
            at.translation = translation;
        }
        let ground = MINION_GROUND * at.scale.x;
        if crowd.half != ground {
            crowd.half = ground;
        }
    }
}

/// Pushes minions out of solids and each other; two minions on one spot would
/// share a depth and flicker.
fn keep_out(
    time: Res<Time>,
    solids: Res<Solids>,
    mut crowd: Local<Vec<Stands>>,
    mut standing: Local<Vec<Stands>>,
    mut minions: Query<(&Minion, &Crowd, &mut Transform)>,
) {
    // Built from the same query that moves them: a second query over minion
    // transforms would conflict. It also settles everyone against start-of-frame
    // positions.
    crowd.clear();
    crowd.extend(
        minions
            .iter()
            .map(|(_, crowd, at)| (at.translation.truncate(), Blocking { half: crowd.half })),
    );
    let widest = crowd.iter().fold(solids.widest(), |widest, (_, blocking)| {
        widest.max(blocking.half.max_element())
    });

    let delta = time.delta_secs();
    for (minion, _, mut at) in &mut minions {
        let was = at.translation.truncate();
        let feet = MINION_FEET * at.scale.x;
        solids.near(was, 2.0 * widest + 3.0 * feet, &mut standing);
        standing.extend_from_slice(&crowd);
        // Its own footprint is in the list; `solid::depth` treats its exact
        // middle as clear.
        let out = solid::settle(was, feet, &standing);
        if out == was {
            continue;
        }
        // Clamped to walking pace: `settle` answers where a body ends up this
        // instant, which could be a tile away in one frame.
        let push = (out - was).clamp_length_max(minion.pace(at.scale.x) * delta);
        let next = was + push;
        at.translation.x = next.x;
        at.translation.y = next.y;
    }
}

/// Swaps sheet, grid, anchor, clip and shadow together, so no frame mixes a
/// 64px figure with the 32px grid. Runs before anything picks a clip. A
/// footing's sheet is built on its first rise; until the pack loads it retries.
fn rise(
    mut commands: Commands,
    raw: Option<Res<RawEris>>,
    art: Option<ResMut<RisenArt>>,
    mut images: ResMut<Assets<Image>>,
    mut inks: ResMut<Assets<ShadowMaterial>>,
    mut minions: Query<(Entity, &Minion, &mut Sprite, &mut Playing, &Children), Without<Grown>>,
    mut silhouettes: Query<(&mut shadow::Shape, &shadow::Ink), With<Silhouette>>,
) {
    let (Some(raw), Some(mut art)) = (raw, art) else {
        return;
    };
    for (entity, minion, mut sprite, mut playing, children) in &mut minions {
        if !minion.risen {
            continue;
        }

        let sheet = match risen_sheet(&raw, &mut art, &mut images, minion.kind) {
            Risen::Loading => return,
            Risen::Refused => {
                warn!("the risen sheets are not what was expected; nothing will rise");
                commands.remove_resource::<RawEris>();
                return;
            }
            Risen::Sheet(sheet) => sheet,
        };

        let clip = minion.pose_of(Pose::Idle);
        let cells = minion.cells();
        let index = (cells.first + clip.row * cells.columns) as usize;

        sprite.image = sheet.clone();
        sprite.texture_atlas = Some(TextureAtlas {
            layout: art.layout.clone(),
            index,
        });
        // A fresh `Playing`, not `play`: both packs can share a row number, so
        // `play` would think nothing changed.
        *playing = Playing::new(clip, cells);
        commands.entity(entity).insert((RISEN.foot(), Grown));

        for child in children.iter() {
            let Ok((mut mesh, handle)) = silhouettes.get_mut(child) else {
                continue;
            };
            mesh.0 = art.quad.clone();
            if let Some(mut ink) = inks.get_mut(&handle.0) {
                ink.sheet = sheet.clone();
                ink.cell = risen_cell_uv(index);
            }
        }
    }
}

pub(crate) enum Risen {
    Loading,
    Refused,
    Sheet(Handle<Image>),
}

/// `kind`'s risen sheet, stitched the first time anything asks for it.
pub(crate) fn risen_sheet(
    raw: &RawEris,
    art: &mut RisenArt,
    images: &mut Assets<Image>,
    kind: Footing,
) -> Risen {
    let slot = kind_index(kind) as usize;
    if let Some(sheet) = &art.sheets[slot] {
        return Risen::Sheet(sheet.clone());
    }
    let mut sheets = Vec::with_capacity(raw.0.len());
    for handle in &raw.0 {
        let Some(sheet) = images.get(handle) else {
            return Risen::Loading;
        };
        sheets.push(sheet);
    }
    let Some(built) = stitch_risen(&sheets, kind) else {
        return Risen::Refused;
    };
    let built = images.add(built);
    art.sheets[slot] = Some(built.clone());
    Risen::Sheet(built)
}

/// What is seen of a risen minion playing `clip` off `sheet`, without what it
/// does: the museum stands this on a plinth.
pub(crate) fn risen(art: &RisenArt, sheet: Handle<Image>, clip: Clip, at: Vec2) -> impl Bundle {
    let cells = risen_cells();
    (
        Playing::new(clip, cells),
        Sprite {
            image: sheet,
            texture_atlas: Some(TextureAtlas {
                layout: art.layout.clone(),
                index: (cells.first + clip.row * cells.columns) as usize,
            }),
            ..default()
        },
        RISEN.foot(),
        Transform::from_translation(at.extend(sort_z_at(at.y))),
        (Caster, Lit::default()),
    )
}

/// [`cell_uv`] over the risen grid.
fn risen_cell_uv(index: usize) -> Vec4 {
    let (columns, rows) = (RISEN.columns(), RISEN.rows());
    Vec4::new(
        (index % columns as usize) as f32 / columns as f32,
        (index / columns as usize) as f32 / rows as f32,
        1.0 / columns as f32,
        1.0 / rows as f32,
    )
}

fn lay_shadows(
    bodies: Query<(&Minion, &Lit, &Playing, &Children)>,
    mut pools: Query<&mut Sprite, With<Shade>>,
    mut casts: Query<(&shadow::Ink, &mut Visibility), With<Silhouette>>,
    mut inks: ResMut<Assets<ShadowMaterial>>,
) {
    for (minion, lit, playing, children) in &bodies {
        for child in children.iter() {
            if let Ok(mut sprite) = pools.get_mut(child) {
                let color = shadow::occlusion(lit.strength);
                if sprite.color != color {
                    sprite.color = color;
                }
                continue;
            }
            let Ok((handle, mut showing)) = casts.get_mut(child) else {
                continue;
            };
            if lit.strength <= 0.0 {
                showing.set_if_neq(Visibility::Hidden);
                continue;
            }
            showing.set_if_neq(Visibility::Inherited);
            // The grid depends on the form; the wrong one casts another frame's shadow.
            let cell = if minion.risen {
                risen_cell_uv(playing.index())
            } else {
                cell_uv(playing.index())
            };
            shadow::restyle(&mut inks, &handle.0, None, cell, lit);
        }
    }
}

// ---------------------------------------------------------------------------
// The risen form
// ---------------------------------------------------------------------------
//
// A second pack (64px, four facings, an axe) for the same creature. Only its
// skin ramp is swapped through [`swatch`]; tools and eyes pass through
// untouched, unlike [`filled`], which refuses unknown colours.

/// This pack draws all four facings, so nothing is mirrored.
pub(crate) static RISEN: Made<Rig> = Made::new(|| Rig::form("minion", "risen"));

/// The risen pack's body ramp, darkest first, mapped onto [`swatch`]'s first
/// five steps. Every other colour is left as drawn.
const SKIN: [[u8; 3]; 5] = [
    [74, 52, 49],
    [231, 155, 153],
    [235, 168, 167],
    [247, 217, 216],
    [250, 232, 231],
];

/// Unknown colours pass through: they are tools, not body.
fn robed(was: [u8; 4], kind: Footing) -> [u8; 4] {
    if was[3] == 0 {
        return was;
    }
    let rgb = [was[0], was[1], was[2]];
    let Some(step) = SKIN.iter().position(|skin| *skin == rgb) else {
        return was;
    };
    let [r, g, b] = swatch(kind, step);
    [r, g, b, was[3]]
}

#[derive(Resource)]
pub(crate) struct RawEris(Vec<Handle<Image>>);

/// Built lazily per footing: eight recoloured 64px packs would be ~30MB of
/// texture for kinds most worlds never see.
#[derive(Resource)]
pub(crate) struct RisenArt {
    layout: Handle<TextureAtlasLayout>,
    /// In [`Footing::ALL`]'s order.
    sheets: [Option<Handle<Image>>; Footing::ALL.len()],
    quad: Handle<Mesh>,
}

/// Each risen sheet is one footing's, so clips start at column zero.
fn risen_cells() -> Cells {
    RISEN.cells()
}

pub(crate) fn risen_clip(motion: Motion, facing: Facing) -> Clip {
    RISEN.clip(motion, facing)
}

/// Like [`stitch`], but unknown colours pass through rather than fail.
fn stitch_risen(sheets: &[&Image], kind: Footing) -> Option<Image> {
    if sheets.len() != RISEN.motions().count() {
        return None;
    }

    let frame = RISEN.frame();
    let width = RISEN.columns() * frame.x;
    let height = RISEN.rows() * frame.y;
    let mut data = vec![0u8; (width * height * 4) as usize];

    for (motion, sheet) in RISEN.motions().zip(sheets) {
        let source = sheet.data.as_ref()?;
        let (from_width, from_height) = (sheet.width(), sheet.height());
        if source.len() != (from_width * from_height * 4) as usize {
            return None;
        }
        let (depth, above) = RISEN.stacked(motion);
        if from_height != depth * frame.y
            || !from_width.is_multiple_of(frame.x)
            || from_width / frame.x < RISEN.frames(motion)
        {
            return None;
        }

        for facing in FACING_ORDER {
            let cell = RISEN
                .art()
                .cell(motion, compass(facing))
                .expect("the risen pack faces every way");
            let from_row = cell.row;
            let row = above + from_row;
            for frame_at in 0..RISEN.frames(motion) {
                for line in 0..frame.y as usize {
                    let from = ((from_row * frame.y) as usize + line) * from_width as usize
                        + (frame_at * frame.x) as usize;
                    let to = ((row * frame.y) as usize + line) * width as usize
                        + (frame_at * frame.x) as usize;
                    for pixel in 0..frame.x as usize {
                        let read = match cell.flip {
                            true => frame.x as usize - 1 - pixel,
                            false => pixel,
                        };
                        let at = (from + read) * 4;
                        let was: [u8; 4] = source[at..at + 4].try_into().ok()?;
                        let out = (to + pixel) * 4;
                        data[out..out + 4].copy_from_slice(&robed(was, kind));
                    }
                }
            }
        }
    }

    Some(Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ))
}

#[cfg(test)]
mod tests {
    /// The sheet its row cuts `motion` from, under the pack's folder.
    fn file(rig: &Rig, motion: Motion) -> String {
        rig.art()
            .clip(motion)
            .and_then(|clip| clip.file.clone())
            .expect("every clip has a sheet of its own")
    }

    #[test]
    fn a_tree_it_cannot_reach_is_left_alone_for_a_while() {
        let mut minion = grown_for(Duration::ZERO, 50.0);
        let tree = Entity::from_raw_u32(7).unwrap();
        minion.felling = Some(tree);
        minion.closest = 40.0;

        give_up(&mut minion);
        assert_eq!(minion.felling, None, "it is still going for the tree");
        assert_eq!(
            minion.shunned.as_ref().map(|(shunned, _)| *shunned),
            Some(tree),
            "it gave up on the tree without remembering that it had"
        );
        assert_eq!(
            minion.closest,
            f32::INFINITY,
            "the next thing it tries starts out already having failed"
        );
        assert!(!minion.stuck.is_finished(), "it gives up again next frame");
    }

    #[test]
    fn giving_up_on_nothing_shuns_nothing() {
        let mut minion = grown_for(Duration::ZERO, 50.0);
        minion.closest = 12.0;
        give_up(&mut minion);
        assert!(minion.shunned.is_none(), "it shunned its own owner");
    }

    #[test]
    fn patience_outlasts_a_squeeze_and_not_much_more() {
        assert!(PATIENCE > BETWEEN_SWINGS, "it gives up inside one swing");
        assert!(
            SHUNNED > PATIENCE,
            "a tree is forgotten again before it has been given up on"
        );
        assert!(
            PROGRESS < CHOPPING_RANGE,
            "a minion has to close {PROGRESS} to count as moving and only \
             {CHOPPING_RANGE} to be there at all"
        );
    }

    #[test]
    fn a_clear_way_is_walked_straight() {
        let want = Vec2::new(4.0, 0.0);
        assert_eq!(steer(Vec2::ZERO, want, 3.0, &Solids::default()), want);
    }

    #[test]
    fn something_in_the_way_is_walked_around_rather_than_into() {
        let trunk = Blocking {
            half: Vec2::splat(8.0),
        };
        // Clear of the trunk to start: an overlapping body is `keep_out`'s job.
        let solids = [(Vec2::new(14.0, 0.0), trunk)];
        let step = steer(Vec2::ZERO, Vec2::new(4.0, 0.0), 3.0, &Solids::of(solids));
        assert_ne!(step, Vec2::ZERO, "it walked into the trunk instead");
        assert!(
            !solid::taken(step, 3.0, &solids),
            "it stepped to {step}, which is inside the trunk"
        );
        assert!((step.length() - 4.0).abs() < 1e-3);
    }

    #[test]
    fn a_way_that_is_shut_is_not_walked_at_all() {
        let wall = Blocking {
            half: Vec2::splat(40.0),
        };
        let boxed = [
            (Vec2::new(44.0, 0.0), wall),
            (Vec2::new(-44.0, 0.0), wall),
            (Vec2::new(0.0, 44.0), wall),
            (Vec2::new(0.0, -44.0), wall),
        ];
        assert_eq!(
            steer(Vec2::ZERO, Vec2::new(4.0, 0.0), 3.0, &Solids::of(boxed)),
            Vec2::ZERO
        );
    }

    #[test]
    fn the_nearest_way_round_is_tried_first() {
        let mut was = 0.0;
        for turn in DEFLECTIONS {
            assert!(
                turn.abs() >= was,
                "{turn} is tried after a wider turn than itself"
            );
            was = turn.abs();
        }
        assert_eq!(DEFLECTIONS[0], 0.0, "it does not try going straight first");
        assert!(
            DEFLECTIONS
                .iter()
                .any(|turn| turn.abs() > std::f32::consts::FRAC_PI_2),
            "nothing here turns far enough to walk back out of a corner"
        );
    }

    #[test]
    fn the_heap_of_ground_stays_inside_the_hole_it_came_out_of() {
        // Up is against half the hole: the heap grows from its middle.
        let hole = summoning::pit_span();
        let heap = hole * MOUND_SHARE;
        assert!(
            heap.x < hole.x,
            "the heap is {} across and the hole is {}",
            heap.x,
            hole.x
        );
        assert!(
            heap.y < hole.y / 2.0,
            "the heap stands {} up and the hole is {} from its middle",
            heap.y,
            hole.y / 2.0
        );
    }

    #[test]
    fn every_footing_names_its_minion() {
        for kind in Footing::ALL {
            let called = titled(kind);
            let ground = called
                .strip_prefix("Minion of ")
                .unwrap_or_else(|| panic!("{called} is not named after its ground"));
            assert_eq!(
                ground.to_lowercase(),
                kind.name(),
                "a minion of {} is called {called}",
                kind.name()
            );
        }
    }

    use super::*;

    /// `None` when the gitignored art is not checked out.
    fn pack() -> Option<std::path::PathBuf> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/golem");
        root.is_dir().then_some(root)
    }

    #[test]
    fn the_pack_is_only_the_colours_we_swap() {
        let Some(root) = pack() else {
            return;
        };
        for motion in GOLEM.motions() {
            let Ok(art) = image::open(root.join(file(&GOLEM, motion))) else {
                continue;
            };
            for pixel in art.to_rgba8().pixels() {
                if pixel.0[3] == 0 {
                    continue;
                }
                let rgb = [pixel.0[0], pixel.0[1], pixel.0[2]];
                assert!(
                    rgb == PACK_WATER || STONE.contains(&rgb),
                    "{} is drawn in {rgb:?}, which no footing has a colour for",
                    file(&GOLEM, motion)
                );
            }
        }
    }

    #[test]
    fn every_row_is_drawn_as_long_as_it_says() {
        let Some(root) = pack() else {
            return;
        };
        for motion in GOLEM.motions() {
            let Ok(art) = image::open(root.join(file(&GOLEM, motion))) else {
                continue;
            };
            let art = art.to_rgba8();
            assert_eq!(
                art.height(),
                GOLEM.stacked(motion).0 * FRAME.y,
                "{} is not the three facings this expects",
                file(&GOLEM, motion)
            );
            assert_eq!(
                art.width() / FRAME.x,
                GOLEM.frames(motion),
                "{} is drawn {} frames wide and claims {}",
                file(&GOLEM, motion),
                art.width() / FRAME.x,
                GOLEM.frames(motion)
            );
        }
    }

    #[test]
    fn the_longest_row_is_the_width_a_kind_is_given() {
        for motion in GOLEM.motions() {
            assert!(
                GOLEM.frames(motion) <= frames_wide(),
                "{:?} is {} frames and a kind is only {} wide",
                motion,
                GOLEM.frames(motion),
                frames_wide()
            );
        }
    }

    #[test]
    fn every_cell_a_minion_can_show_is_inside_the_atlas() {
        let in_atlas = columns() * rows();
        for kind in Footing::ALL {
            let block = cells(kind);
            for motion in GOLEM.motions() {
                for facing in FACING_ORDER {
                    let clip = clip(motion, facing);
                    let last = block.first + clip.row * columns() + clip.frames - 1;
                    assert!(
                        last < in_atlas,
                        "{kind:?} {motion:?} {facing:?} ends at cell {last} of {in_atlas}"
                    );
                }
            }
        }
    }

    #[test]
    fn no_two_kinds_share_a_block_of_columns() {
        let mut firsts: Vec<u32> = Footing::ALL.iter().map(|k| cells(*k).first).collect();
        firsts.sort_unstable();
        firsts.dedup();
        assert_eq!(firsts.len(), Footing::ALL.len());
    }

    #[test]
    fn a_minion_is_made_of_the_ground_and_nothing_of_the_pack() {
        for kind in Footing::ALL {
            for step in 0..STONE.len() {
                let made = swatch(kind, step);
                assert!(
                    !STONE.contains(&made),
                    "a minion of {} is still {made:?} at step {step}",
                    kind.name()
                );
            }
        }
    }

    #[test]
    fn a_minion_is_darkest_at_its_outline_and_lightest_at_its_flash() {
        let luma = |c: [u8; 3]| 0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32;
        for kind in Footing::ALL {
            let steps: Vec<f32> = (0..STONE.len()).map(|s| luma(swatch(kind, s))).collect();
            for pair in steps.windows(2) {
                assert!(
                    pair[0] < pair[1],
                    "a minion of {} goes {pair:?} the wrong way",
                    kind.name()
                );
            }
        }
    }

    #[test]
    fn the_water_round_a_minions_knees_is_this_worlds_water() {
        for kind in Footing::ALL {
            let wet = filled([PACK_WATER[0], PACK_WATER[1], PACK_WATER[2], 255], kind)
                .expect("the pack's water is a colour this knows");
            assert_eq!([wet[0], wet[1], wet[2]], WATER_SHALLOW);
        }
    }

    #[test]
    fn a_colour_the_pack_does_not_have_is_refused_rather_than_guessed() {
        assert!(filled([1, 2, 3, 255], Footing::Sand).is_none());
    }

    #[test]
    fn a_clear_pixel_stays_clear() {
        assert_eq!(filled([0, 0, 0, 0], Footing::Grass), Some([0, 0, 0, 0]));
    }

    /// A minion that has spent `near` of its `hour` seconds by its owner.
    fn grown_for(near: Duration, hour: f32) -> Minion {
        Minion {
            kind: Footing::Grass,
            facing: Facing::Front,
            owner: Entity::PLACEHOLDER,
            left: Timer::from_seconds(hour, TimerMode::Once),
            near,
            surfacing: Timer::default(),
            risen: false,
            wet: false,
            walking: false,
            dying: false,
            felling: None,
            swinging: Timer::default(),
            quarry: None,
            hits_for: 0,
            cooling: Timer::default(),
            flinch: Timer::default(),
            stuck: Timer::from_seconds(PATIENCE, TimerMode::Once),
            closest: f32::INFINITY,
            shunned: None,
            alert: rareicon_world::stance::Alert::default(),
        }
    }

    #[test]
    fn every_footing_makes_a_minion() {
        for kind in Footing::ALL {
            let Ramp { body, tip } = ramp(kind);
            assert_ne!(body, tip, "a minion of {} has no shading", kind.name());
        }
    }

    #[test]
    fn the_wading_switch_is_its_own_inverse() {
        for motion in GOLEM.motions() {
            assert_eq!(wading(wading(motion, true), false), wading(motion, false));
            assert_eq!(wading(wading(motion, false), true), wading(motion, true));
        }
    }

    #[test]
    fn the_summoning_is_the_only_spell_that_raises_anything() {
        use crate::actor::spell::SPELLS;

        let summoning: Vec<Spell> = SPELLS.into_iter().filter(|s| s.summons()).collect();
        assert_eq!(summoning, vec![Spell::SummonMinion]);
    }

    #[test]
    fn a_minion_lasts_as_long_as_its_row_says() {
        assert!(Spell::SummonMinion.minutes() > 0.0);
        assert_eq!(Spell::SummonMinion.seconds(), {
            use rareicon_world::spells::real_seconds;
            real_seconds(Spell::SummonMinion.minutes())
        });
    }

    /// Mirrors the speed expression in `carry_out`.
    fn closing(gap: f32) -> f32 {
        (gap.max(0.0) * EAGERNESS).min(WALK_SPEED)
    }

    fn easing_from() -> f32 {
        WALK_SPEED / EAGERNESS
    }

    #[test]
    fn nothing_moves_a_minion_faster_than_it_walks() {
        use crate::actor::player::WALK_SPEED as PLAYER_WALK;

        let golem = grown_for(Duration::ZERO, 50.0);
        let mut risen = grown_for(Duration::ZERO, 50.0);
        risen.risen = true;

        for (who, size) in [
            (&golem, NEWBORN),
            (&golem, FULL_GROWN),
            (&risen, RISEN_SIZE),
        ] {
            let pace = who.pace(size);
            assert!(
                pace < PLAYER_WALK,
                "a minion at {pace} outpaces a player walking at {PLAYER_WALK}"
            );

            let frame = 1.0 / 60.0;
            let deep = Vec2::new(100.0, 0.0);
            let push = deep.clamp_length_max(pace * frame);
            assert!(
                push.length() <= pace * frame + f32::EPSILON,
                "being shouldered carried it {} in one frame",
                push.length()
            );
            assert!(push.length() < PLAYER_WALK * frame);
        }
    }

    #[test]
    fn a_minion_does_not_outrun_its_own_legs() {
        let cycle = GOLEM.hold(Motion::Walk) * GOLEM.frames(Motion::Walk) as f32;
        let stride = cycle / 2.0 * WALK_SPEED;
        assert!(
            stride < FRAME.x as f32 / 4.0,
            "a full-grown golem strides {stride} units on a {} pixel cell",
            FRAME.x
        );

        let cycle = RISEN.hold(Motion::Walk) * RISEN.frames(Motion::Walk) as f32;
        let stride = cycle / 2.0 * RISEN_WALK;
        assert!(
            stride < RISEN.frame().x as f32 / 4.0,
            "a risen minion strides {stride} units on a {} pixel cell",
            RISEN.frame().x
        );
    }

    #[test]
    fn a_smaller_minion_walks_slower_than_a_bigger_one() {
        let newborn = grown_for(Duration::ZERO, 50.0);
        assert!(
            newborn.pace(NEWBORN) < newborn.pace(FULL_GROWN),
            "a newborn walks as fast as a full-grown one"
        );
        assert_eq!(newborn.pace(FULL_GROWN), WALK_SPEED);
    }

    #[test]
    fn a_risen_minion_walks_at_its_own_pace_rather_than_its_old_one() {
        let mut risen = grown_for(Duration::ZERO, 50.0);
        risen.risen = true;
        assert_eq!(risen.pace(RISEN_SIZE), RISEN_WALK);
        assert!(
            risen.pace(RISEN_SIZE) > grown_for(Duration::ZERO, 50.0).pace(FULL_GROWN),
            "rising did not lengthen its stride"
        );
    }

    #[test]
    fn a_minion_eases_to_a_halt_rather_than_stopping_dead() {
        // Never faster as it nears, and strictly slower inside the ease.
        let mut last = f32::MAX;
        for gap in [40.0_f32, 30.0, 20.0, 10.0, 5.0, 2.0, 1.0, 0.5] {
            let now = closing(gap);
            assert!(
                now <= last,
                "closing {gap} is faster than the gap before it"
            );
            if gap < easing_from() {
                assert!(
                    now < last,
                    "closing {gap} is no slower than the gap before it"
                );
            }
            last = now;
        }
    }

    #[test]
    fn a_minion_spends_its_last_stretch_easing_rather_than_at_full_pelt() {
        assert!(
            easing_from() > CREEP * 2.0,
            "the ease only starts {} from the goal",
            easing_from()
        );
    }

    #[test]
    fn a_minion_at_its_owners_heel_is_standing_still() {
        assert!(
            closing(0.0) <= CREEP,
            "it is still walking with no gap at all"
        );
        assert!(
            closing(CREEP / EAGERNESS * 0.5) < CREEP,
            "it is still walking a hair from its heel"
        );
    }

    #[test]
    fn a_minion_far_behind_walks_flat_out_but_no_faster() {
        use crate::actor::player::WALK_SPEED as PLAYER_WALK;

        assert_eq!(closing(1000.0), WALK_SPEED);
        assert!(
            WALK_SPEED < PLAYER_WALK,
            "a golem at {WALK_SPEED} keeps up with a player walking at {PLAYER_WALK}"
        );
        assert!(
            RISEN_WALK < PLAYER_WALK,
            "a risen minion at {RISEN_WALK} keeps up with a player walking at {PLAYER_WALK}"
        );
    }

    #[test]
    fn a_minion_never_steps_past_what_it_is_walking_to() {
        let long = 0.5_f32;
        for gap in [1.0_f32, 5.0, 40.0] {
            let step = (closing(gap) * long).min(gap);
            assert!(
                step <= gap,
                "a {long}s frame carried it {step} over a {gap} gap"
            );
        }
    }

    #[test]
    fn a_minion_follows_what_it_picked_further_than_it_looks_for_one() {
        assert!(
            FORGET > NOTICE,
            "a minion forgets at {FORGET} and notices at {NOTICE}"
        );
    }

    #[test]
    fn a_minion_drops_its_tree_before_it_drops_out_of_growing_range() {
        assert!(
            LEASH < NEAR_ENOUGH,
            "a minion fells out to {LEASH} and only grows within {NEAR_ENOUGH}"
        );
    }

    #[test]
    fn a_minion_can_reach_a_tree_without_leaving_its_leash() {
        assert!(
            SEES_WOOD < LEASH,
            "it will walk {SEES_WOOD} for wood and be recalled at {LEASH}"
        );
    }

    #[test]
    fn a_swing_has_time_to_come_down_before_the_next_is_asked_for() {
        let swing = RISEN.frames(Motion::Chop) as f32 * RISEN.hold(Motion::Chop);
        assert!(
            swing < BETWEEN_SWINGS,
            "the axe takes {swing}s to come down and is asked for every {BETWEEN_SWINGS}s"
        );
        assert!(swing > 0.2, "the whole chop is over in {swing}s");
    }

    #[test]
    fn a_risen_minion_has_a_chop_to_play_and_a_golem_does_not() {
        let mut risen = grown_for(Duration::ZERO, 50.0);
        risen.risen = true;
        assert_eq!(
            risen.pose_of(Pose::Chopping),
            risen_clip(Motion::Chop, risen.facing),
            "a risen minion has lost its axe"
        );

        let golem = grown_for(Duration::ZERO, 50.0);
        assert_eq!(
            golem.pose_of(Pose::Chopping),
            golem.pose_of(Pose::Idle),
            "a golem is swinging an axe it does not have"
        );
    }

    #[test]
    fn a_minion_walks_to_a_tree_before_it_swings_at_one() {
        assert!(
            CHOPPING_RANGE < SEES_WOOD,
            "it sees wood at {SEES_WOOD} and can only reach {CHOPPING_RANGE}"
        );
    }

    #[test]
    fn a_minion_looks_for_a_fight_further_than_it_looks_for_wood() {
        assert!(
            SEES_WOOD <= NOTICE + FORGET,
            "a minion ranges further for wood than it ever does for a fight"
        );
    }

    #[test]
    fn a_minion_swings_slower_than_it_shoves() {
        assert!(
            BETWEEN_SWINGS > BETWEEN_SHOVES,
            "it swings every {BETWEEN_SWINGS}s and shoves every {BETWEEN_SHOVES}s"
        );
    }

    #[test]
    fn a_timer_made_ready_has_already_run_out() {
        assert!(ready(BETWEEN_SWINGS).is_finished());
        assert!(!Timer::from_seconds(BETWEEN_SWINGS, TimerMode::Once).is_finished());
    }

    #[test]
    fn each_form_reads_its_shadow_cell_off_its_own_grid() {
        // The grids differ in shape, so the same index must map differently.
        assert_ne!(
            cell_uv(1),
            risen_cell_uv(1),
            "the two grids are being read the same way"
        );
        assert_eq!(cell_uv(0).z, 1.0 / columns() as f32);
        assert_eq!(risen_cell_uv(0).z, 1.0 / RISEN.columns() as f32);
    }

    #[test]
    fn every_cell_of_either_grid_lands_inside_its_sheet() {
        for index in [0usize, 1, 17, (columns() * rows() - 1) as usize] {
            let cell = cell_uv(index);
            assert!(
                cell.x + cell.z <= 1.0 + f32::EPSILON,
                "cell {index} runs off the side"
            );
            assert!(
                cell.y + cell.w <= 1.0 + f32::EPSILON,
                "cell {index} runs off the bottom"
            );
        }
        for index in [0usize, 1, 9, (RISEN.columns() * RISEN.rows() - 1) as usize] {
            let cell = risen_cell_uv(index);
            assert!(
                cell.x + cell.z <= 1.0 + f32::EPSILON,
                "risen cell {index} runs off the side"
            );
            assert!(
                cell.y + cell.w <= 1.0 + f32::EPSILON,
                "risen cell {index} runs off the bottom"
            );
        }
    }

    #[test]
    fn a_minions_footprint_grows_with_it() {
        let ground = |size: f32| MINION_GROUND * size;
        assert!(ground(NEWBORN).x < ground(FULL_GROWN).x);
        assert!(ground(FULL_GROWN).x <= ground(RISEN_SIZE).x);
    }

    #[test]
    fn a_minion_stands_on_less_ground_than_it_is_drawn_over() {
        let drawn = FRAME.x as f32 / 2.0;
        assert!(
            MINION_GROUND.x < drawn,
            "a minion blocks {} of a {drawn} half-cell",
            MINION_GROUND.x
        );
        assert!(MINION_GROUND.y < MINION_GROUND.x);
    }

    #[test]
    fn a_minion_is_not_inside_itself() {
        let blocking = Blocking {
            half: MINION_GROUND,
        };
        assert_eq!(solid::depth(blocking, Vec2::ZERO, MINION_FEET), None);
    }

    #[test]
    fn two_minions_on_one_spot_are_pushed_apart() {
        let blocking = Blocking {
            half: MINION_GROUND,
        };
        let other = [(Vec2::ZERO, blocking)];
        // A second minion raised on the same spot lands a hair off the middle.
        let nudged = Vec2::new(0.5, 0.0);
        let out = solid::settle(nudged, MINION_FEET, &other);
        assert!(
            out.distance(Vec2::ZERO) > nudged.distance(Vec2::ZERO),
            "a minion on top of another stayed at {out}"
        );
        assert!(
            solid::depth(blocking, out, MINION_FEET).is_none(),
            "it is still inside the other one at {out}"
        );
    }

    fn eris() -> Option<std::path::PathBuf> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/eris");
        root.is_dir().then_some(root)
    }

    #[test]
    fn every_risen_row_is_drawn_as_long_as_it_says() {
        let Some(root) = eris() else {
            return;
        };
        for motion in RISEN.motions() {
            let Ok(art) = image::open(root.join(file(&RISEN, motion))) else {
                continue;
            };
            let art = art.to_rgba8();
            assert_eq!(
                art.height(),
                RISEN.stacked(motion).0 * RISEN.frame().y,
                "{} is not the four facings this expects",
                file(&RISEN, motion)
            );
            assert_eq!(
                art.width() / RISEN.frame().x,
                RISEN.frames(motion),
                "{} is drawn {} frames wide and claims {}",
                file(&RISEN, motion),
                art.width() / RISEN.frame().x,
                RISEN.frames(motion)
            );
            assert!(
                RISEN.frames(motion) <= RISEN.columns(),
                "{} is longer than a risen sheet is wide",
                file(&RISEN, motion)
            );
        }
    }

    #[test]
    fn the_risen_pack_draws_a_body_in_the_colours_we_swap() {
        // Tools are left alone, so this only checks every [`SKIN`] step appears.
        // Across the whole pack: the deepest step is only drawn where an arm holds
        // something.
        let Some(root) = eris() else {
            return;
        };
        let mut seen = [false; SKIN.len()];
        let mut opened = 0;
        for motion in RISEN.motions() {
            let Ok(art) = image::open(root.join(file(&RISEN, motion))) else {
                continue;
            };
            opened += 1;
            for pixel in art.to_rgba8().pixels() {
                if pixel.0[3] == 0 {
                    continue;
                }
                let rgb = [pixel.0[0], pixel.0[1], pixel.0[2]];
                if let Some(step) = SKIN.iter().position(|skin| *skin == rgb) {
                    seen[step] = true;
                }
            }
        }
        if opened == 0 {
            return;
        }
        for (step, found) in seen.iter().enumerate() {
            assert!(
                *found,
                "{:?} is not drawn anywhere in the risen pack",
                SKIN[step]
            );
        }
    }

    #[test]
    fn a_risen_minion_keeps_its_tools_and_changes_its_skin() {
        const HAFT: [u8; 4] = [182, 137, 98, 255];
        for kind in Footing::ALL {
            assert_eq!(
                robed(HAFT, kind),
                HAFT,
                "a {} minion's axe changed",
                kind.name()
            );
            let skin = [SKIN[3][0], SKIN[3][1], SKIN[3][2], 255];
            assert_ne!(
                robed(skin, kind),
                skin,
                "a {} minion is still pink",
                kind.name()
            );
        }
    }

    #[test]
    fn a_risen_minion_is_made_of_the_same_ground_as_the_golem_it_was() {
        for kind in Footing::ALL {
            let risen = robed([SKIN[3][0], SKIN[3][1], SKIN[3][2], 255], kind);
            let golem = filled([STONE[3][0], STONE[3][1], STONE[3][2], 255], kind)
                .expect("the golem's body is a colour this knows");
            assert_eq!(
                risen,
                golem,
                "a {} minion changes colour on rising",
                kind.name()
            );
        }
    }

    #[test]
    fn a_clear_pixel_of_the_risen_pack_stays_clear() {
        assert_eq!(robed([0, 0, 0, 0], Footing::Sand), [0, 0, 0, 0]);
    }

    #[test]
    fn every_cell_a_risen_minion_can_show_is_inside_its_sheet() {
        let in_sheet = RISEN.columns() * RISEN.rows();
        for motion in RISEN.motions() {
            for facing in FACING_ORDER {
                let clip = risen_clip(motion, facing);
                let last = risen_cells().first + clip.row * RISEN.columns() + clip.frames - 1;
                assert!(
                    last < in_sheet,
                    "{motion:?} {facing:?} ends at cell {last} of {in_sheet}"
                );
            }
        }
    }

    #[test]
    fn the_two_packs_agree_about_which_way_is_which() {
        let mut rows: Vec<u32> = FACING_ORDER
            .iter()
            .map(|facing| risen_clip(Motion::Idle, *facing).row)
            .collect();
        rows.sort_unstable();
        rows.dedup();
        assert_eq!(
            rows.len(),
            FACING_ORDER.len(),
            "two facings share a risen row"
        );
        assert!(rows.iter().all(|row| *row < RISEN.stacked(Motion::Idle).0));
    }

    #[test]
    fn a_risen_minion_stands_taller_than_the_golem_it_was() {
        let golem = FRAME.y as f32 * FULL_GROWN;
        let risen = RISEN.frame().y as f32 * RISEN_SIZE;
        assert!(risen > golem, "rising made it {risen} against {golem}");
    }

    #[test]
    fn a_minion_grows_from_small_to_the_size_of_its_art() {
        let size = |grown: f32| NEWBORN + (FULL_GROWN - NEWBORN) * grown;
        assert_eq!(size(0.0), NEWBORN);
        assert_eq!(size(1.0), FULL_GROWN);
        assert!(
            NEWBORN < FULL_GROWN,
            "a minion has to get bigger, not smaller"
        );
    }

    #[test]
    fn forty_five_seconds_near_its_owner_make_a_minion_full_grown() {
        for frame in [1.0_f32 / 30.0, 1.0 / 60.0, 1.0 / 144.0] {
            let mut minion = grown_for(Duration::ZERO, Spell::SummonMinion.seconds());
            let step = Duration::from_secs_f32(frame);
            while minion.near < Duration::from_secs(45) {
                minion.near += step;
            }
            assert_eq!(minion.grown(), 1.0, "at {frame}s a frame");
        }
        assert!(grown_for(Duration::from_secs(44), 900.0).grown() < 1.0);
    }

    #[test]
    fn a_minion_that_was_never_near_its_owner_has_not_grown_at_all() {
        assert_eq!(grown_for(Duration::ZERO, 50.0).grown(), 0.0);
    }

    #[test]
    fn growing_is_capped_at_one_however_long_it_is_kept() {
        // A risen minion keeps accruing `near`.
        let minion = grown_for(Duration::from_secs(500), 50.0);
        assert_eq!(minion.grown(), 1.0);
    }

    #[test]
    fn a_minion_kept_45_seconds_rises_at_once_and_one_short_of_it_crumbles_at_the_end() {
        let mut app = App::new();
        app.init_resource::<Time>().add_systems(Update, expire);
        let hours = Spell::SummonMinion.seconds();
        let [kept, strayed] = [45, 44].map(|near| {
            let minion = grown_for(Duration::from_secs(near), hours);
            let playing = Playing::new(minion.pose_of(Pose::Idle), minion.cells());
            app.world_mut().spawn((minion, playing)).id()
        });
        let after = |app: &mut App, seconds: f32| {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f32(seconds));
            app.update();
            [kept, strayed].map(|who| {
                let minion = app.world().get::<Minion>(who).unwrap();
                (minion.risen, minion.dying)
            })
        };
        assert_eq!(after(&mut app, 0.1), [(true, false), (false, false)]);
        assert_eq!(
            after(&mut app, hours - 1.0),
            [(true, false), (false, false)]
        );
        assert_eq!(after(&mut app, 2.0), [(true, false), (false, true)]);
    }

    #[test]
    fn a_minion_growing_is_allowed_to_be_further_off_than_it_walks_to() {
        assert!(
            NEAR_ENOUGH > LEASH,
            "a minion felling at {LEASH} is outside the {NEAR_ENOUGH} it grows in"
        );
    }

    #[test]
    fn a_minion_rises_where_the_ground_was_opened() {
        let seam = summoning::seam();
        assert!(
            seam.length() < TILE_SIZE as f32,
            "a minion raised {seam} from its caster is not coming out of \
             the hole the demon lord left"
        );
    }

    #[test]
    fn rising_inside_its_owner_costs_nobody_anything() {
        fn takes_a_crowd(_: &Crowd) {}
        let crowd = Crowd {
            half: MINION_GROUND,
        };
        takes_a_crowd(&crowd);
        assert!(
            crowd.half.x > 0.0,
            "a minion takes up no ground even against its own kind"
        );
    }

    #[test]
    fn a_minion_comes_out_of_the_ground_rather_than_appearing_on_it() {
        let up = |through: f32| {
            let out = through.clamp(0.0, 1.0);
            out * out
        };
        assert_eq!(up(0.0), 0.0, "it is already out of the ground");
        assert_eq!(up(1.0), 1.0, "it never finishes coming out");
        assert!(
            up(0.5) < 0.5,
            "it comes up fastest at the end, not the start"
        );
        for through in [0.1_f32, 0.3, 0.6, 0.9] {
            assert!((0.0..=1.0).contains(&up(through)));
        }
    }

    #[test]
    fn surfacing_is_over_well_inside_the_hour_it_was_given() {
        use crate::actor::spell::Spell;

        let hour = Spell::SummonMinion.seconds();
        assert!(
            SURFACING < hour / 4.0,
            "it spends {SURFACING}s of a {hour}s life getting out of the ground"
        );
        assert!(SURFACING > 0.0, "it does not surface at all");
    }
}
