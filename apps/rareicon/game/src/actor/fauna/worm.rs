//! Worms: they live under bare earth, surface when someone comes near, bite,
//! and sink again, and travel underground, drawn as a [`RIDGE`]. The mound is
//! a sprite of its own, so the worm can flip without mirroring the hole.

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use rareicon_world::art::Motion;
use rareicon_world::live::Made;

use crate::GameSet;
use crate::actor::ailment::Envenom;
use crate::actor::attire::{HOE, Slot as GarbSlot, Wearing, Worn};
use crate::actor::fauna::art::Rig;
use crate::actor::fauna::{Afoot, Cells, Clip, Gone, Play, Playing, Quarry};
use crate::actor::memao::Facing;
use crate::actor::player::Player;
use crate::actor::stats::Embody;
use crate::actor::vitals::{Dead, Energy, Hurt};
use crate::input::{Action, Bindings};
use crate::scenery::flora::sort_z_at;
use crate::scenery::footprints::FOOTPRINT_Z;
use crate::scenery::harvest::{Focus, What};
use crate::scenery::stone::RING;
use crate::world::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
use crate::world::scatter::{Scatter, Spread, centred_on};
use crate::world::terrain::{
    DIRT_CRUST, DIRT_PALETTE, DIRT_PEBBLE, DIRT_PEBBLE_SHADOW, DIRT_PIT, ground_tone, hash,
};

pub(crate) static ART: Made<Rig> = Made::new(|| Rig::of("garden-worm"));

static FRAME: Made<UVec2> = Made::new(|| ART.frame());

fn columns() -> u32 {
    ART.columns()
}

fn rows() -> u32 {
    ART.rows()
}

/// Every clip faces whichever way the art was drawn, and is flipped to face
/// the other.
fn drawn(motion: Motion) -> Clip {
    ART.clip(motion, quarter(drawn_facing()))
}

static RISE: Made<Clip> = Made::new(|| drawn(Motion::Rise));
static BITE: Made<Clip> = Made::new(|| drawn(Motion::Attack));
static SINK: Made<Clip> = Made::new(|| drawn(Motion::Sink));

/// Up: the last three cells of the rise and the first three of the attack,
/// which the art draws as one sway across the row join. Bounced because its
/// two ends were never drawn to join up.
static IDLE: Made<Clip> = Made::new(|| drawn(Motion::Idle));

/// The idle frame matching the rise's last pose, so standing up does not lurch.
const IDLE_FROM: u32 = 2;

const VARIANTS: usize = DIRT_PALETTE.len();

/// Atlas blocks for the worm, plain and ringed. The mounds follow, one per
/// shade and grit, never ringed or flipped.
const WORM_BLOCKS: usize = 2;

/// Grit scatterings per shade of earth, so neighbouring holes differ (see [`gritty`]).
const MOUNDS: usize = 3;

/// The mounds, then the travelling ridges, one block per shade and grit each.
const COPIES: usize = WORM_BLOCKS + 2 * VARIANTS * MOUNDS;

/// The soil a burrowing worm pushes ahead of itself. Generated, to be the
/// shade of the dirt the tile drew; symmetrical, so it needs no flipping.
const RIDGE: Clip = Clip {
    row: 0,
    column: 0,
    frames: RIDGE_FRAMES,
    hold: 0.12,
    play: Play::Loop,
};

const RIDGE_FRAMES: u32 = 4;

/// How high the heap stands at its crest, in pixels, and how far it spreads
/// either side of the worm's middle at the ground line.
const RIDGE_HIGH: i32 = 5;
const RIDGE_HALF: i32 = 7;

/// Height of the worm at full stretch (head at row 6, ground at row 30), fixed
/// so the marker does not ride the animation.
static WORM_TOP: Made<f32> = Made::new(|| *MOUTH - 6.0);

/// How tall a worm stands once it is up.
#[cfg(feature = "net")]
pub(crate) fn top() -> f32 {
    *WORM_TOP
}

const WORM_HALF: f32 = 10.0;

/// Least green-minus-blue gap for earth: pink on this sheet reaches 3, brown
/// starts at 24.
const WARMTH: i32 = 15;

/// Anything this dark is the hole; the darkest worm pixel is a red at 179.
const UNLIT: u8 = 70;

fn is_earth(pixel: [u8; 4]) -> bool {
    let [red, green, blue, alpha] = pixel;
    if alpha == 0 {
        return false;
    }
    green as i32 - blue as i32 >= WARMTH || red.max(green).max(blue) <= UNLIT
}

/// Rec. 709 luminance, as `daylight.rs` uses.
fn brightness(colour: [u8; 3]) -> f32 {
    let [red, green, blue] = colour.map(|channel| channel as f32);
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

fn worm_cells(ringed: bool) -> Cells {
    block(ringed as usize)
}

fn earth_cells(shade: usize, grit: usize) -> Cells {
    block(WORM_BLOCKS + shade * MOUNDS + grit)
}

fn ridge_cells(shade: usize, grit: usize) -> Cells {
    block(WORM_BLOCKS + VARIANTS * MOUNDS + shade * MOUNDS + grit)
}

fn block(at: usize) -> Cells {
    Cells {
        columns: columns(),
        first: at as u32 * rows() * columns(),
    }
}

/// Uses [`ground_tone`] so the worm matches the dirt the tile actually drew.
fn shade_at(tile: IVec2) -> usize {
    let tone = ground_tone(tile);
    DIRT_PALETTE
        .iter()
        .position(|shade| *shade == tone)
        .unwrap_or(0)
}

/// The side its row draws unflipped.
fn drawn_facing() -> f32 {
    match ART.flip(Motion::Rise, Facing::Right) {
        true => -1.0,
        false => 1.0,
    }
}

/// Pixel row of the cell the sprite is anchored at: the hole sits a pixel or
/// two behind the mound's front lip on the last row.
static MOUTH: Made<f32> = Made::new(|| ART.ground_row());

/// How far from a tile's middle a worm may sit, in world units.
const JITTER: f32 = 4.0;

/// Chebyshev radius of the region worms are put in, in chunks.
const WORM_RADIUS: i32 = 1;

/// Hysteresis: a worm surfaces inside `SURFACE_RANGE` and only considers
/// sinking past `SINK_RANGE`, so standing on the edge does not make it bob.
static SURFACE_RANGE: rareicon_world::live::Made<f32> = rareicon_world::live::Made::new(|| {
    rareicon_world::sheet::NpcId::of("garden-worm")
        .fighter()
        .expect("a worm that cannot bite")
        .aggro
});
static SINK_RANGE: rareicon_world::live::Made<f32> = rareicon_world::live::Made::new(|| {
    rareicon_world::sheet::NpcId::of("garden-worm")
        .fighter()
        .expect("a worm that cannot bite")
        .leash
});

static FIGHTER: rareicon_world::live::Made<rareicon_world::fight::Fighter> =
    rareicon_world::live::Made::new(|| {
        rareicon_world::sheet::NpcId::of("garden-worm")
            .fighter()
            .expect("a worm that cannot bite")
    });

static BITE_RANGE: rareicon_world::live::Made<f32> = rareicon_world::live::Made::new(|| {
    rareicon_world::sheet::NpcId::of("garden-worm")
        .fighter()
        .expect("a worm that cannot bite")
        .reach
});

/// Per worm, so a patch does not rise in unison.
const ROUSE_SHORTEST: f32 = 0.15;
const ROUSE_LONGEST: f32 = 0.9;

/// Seconds a worm stays up with the player out of range; long enough that
/// pacing over `SINK_RANGE` does not make it bob.
const PATIENCE: f32 = 2.2;

/// What is left of a bite's cadence once the bite has been drawn.
static BITE_REST: rareicon_world::live::Made<f32> = rareicon_world::live::Made::new(|| {
    rareicon_world::sheet::NpcId::of("garden-worm")
        .fighter()
        .expect("a worm that cannot bite")
        .every
        - BITE.frames as f32 * BITE.hold
});

/// Attack-row frame the bite lands on, where the art draws the blood.
fn bite_lands() -> u32 {
    ART.lands(Motion::Attack)
}

/// Taken from [`WORM_STATS`] so the sheet and the bite agree.
pub static BITE_HURTS: rareicon_world::live::Made<u32> =
    rareicon_world::live::Made::new(|| WORM_STATS.hit());

/// Venom level, off the bite in the worm's row (see `actor::ailment`). Must
/// stay what a Holy Shield wards against; see `actor::blessing::WARDED_AGAINST`.
pub static WORM_VENOM: rareicon_world::live::Made<u8> = rareicon_world::live::Made::new(|| {
    rareicon_world::sheet::NpcId::of("garden-worm")
        .venom()
        .unwrap_or_default()
});

pub use rareicon_world::sheet::WORM as WORM_STATS;

/// Holes are ground, on their own layer above the footprints: at the worm's own
/// sort depth a hole covered a player standing behind it.
const MOUND_Z: f32 = FOOTPRINT_Z + 0.5;

const TILL_COST: u32 = 5 * crate::actor::stats::SCALE;

/// An event rather than a bag write so a server can later confirm it; see
/// `spoils::grave_of`.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Turned {
    pub at: Vec2,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Doing {
    /// Its hole if it has dug one, nothing if it has not.
    Buried,
    /// Going somewhere, underground. Only the heap it pushes is drawn; the
    /// worm itself is not up, so there is nothing of it to see.
    Travelling,
    Rising,
    Up,
    Biting,
    Sinking,
}

#[derive(Component)]
pub struct Worm {
    doing: Doing,
    /// Counts down to rising, or to giving up and sinking.
    wait: Timer,
    rouse: f32,
    rest: Timer,
    facing: f32,
    /// Whether it has ever been up, and so whether there is a hole.
    dug: bool,
    /// So a bite writes one `Hurt` rather than one per frame.
    struck: bool,
}

impl Worm {
    /// Nothing while buried or sinking.
    pub fn quarry(&self) -> Option<Quarry> {
        matches!(self.doing, Doing::Rising | Doing::Up | Doing::Biting).then_some(Quarry {
            top: *WORM_TOP,
            wide: WORM_HALF,
            name: "Worm",
        })
    }

    /// Only a dead worm's, once fully down, so the marker does not rename it
    /// mid-animation.
    pub fn grave(&self, dead: bool) -> Option<Quarry> {
        (dead && self.dug && self.doing == Doing::Buried).then_some(Quarry {
            top: 0.0,
            wide: WORM_HALF,
            name: "Worm Run",
        })
    }
}

/// Never flipped with its worm: the hole is not symmetrical.
///
/// Carries both blocks because it draws both: the hole while the worm is up or
/// has been, the heap while it is travelling.
#[derive(Component)]
struct Mound {
    earth: Cells,
    ridge: Cells,
}

#[derive(Component, Default)]
struct Wormed;

impl Scatter for Wormed {
    const RADIUS: i32 = WORM_RADIUS;
}

/// Held until [`earth_the_sheet`] has built the atlas; images load off-thread.
#[derive(Resource)]
struct RawWorms(Handle<Image>);

#[derive(Resource)]
pub struct Worms {
    image: Handle<Image>,
    layout: Handle<TextureAtlasLayout>,
    /// [`COPIES`] if the atlas was built, one if the raw sheet is used instead;
    /// cells go through [`Worms::worm`] and [`Worms::earth`].
    copies: usize,
}

impl Worms {
    /// False when falling back to the raw sheet, whose mound flips with the worm.
    fn split(&self) -> bool {
        self.copies == COPIES
    }

    fn worm(&self, ringed: bool) -> Cells {
        match self.split() {
            true => worm_cells(ringed),
            false => block(0),
        }
    }

    /// `None` when the loaded sheet has the mound drawn into the worm.
    fn earth(&self, shade: usize, grit: usize) -> Option<Cells> {
        self.split()
            .then(|| earth_cells(shade.min(VARIANTS - 1), grit.min(MOUNDS - 1)))
    }

    /// The heap it travels under. `None` for the same reason [`Worms::earth`]
    /// is: the raw sheet has no block for it.
    fn ridge(&self, shade: usize, grit: usize) -> Option<Cells> {
        self.split()
            .then(|| ridge_cells(shade.min(VARIANTS - 1), grit.min(MOUNDS - 1)))
    }
}

pub struct WormPlugin;

/// Mirrors [`Worm::quarry`] into `vitals::Hidden` for systems that do not know worms.
fn show_or_hide(
    mut commands: Commands,
    worms: Query<(Entity, &Worm, Option<&crate::actor::vitals::Hidden>)>,
) {
    for (who, worm, hidden) in &worms {
        match (worm.quarry().is_some(), hidden.is_some()) {
            (true, true) => {
                commands
                    .entity(who)
                    .try_remove::<crate::actor::vitals::Hidden>();
            }
            (false, false) => {
                commands
                    .entity(who)
                    .try_insert(crate::actor::vitals::Hidden);
            }
            _ => {}
        }
    }
}

impl Plugin for WormPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Spread<Wormed>>()
            .add_message::<Turned>()
            .add_systems(Startup, load_sheet)
            .add_systems(Update, earth_the_sheet.run_if(resource_exists::<RawWorms>))
            .add_systems(
                Update,
                stir.in_set(GameSet::Movement)
                    .run_if(not(resource_exists::<crate::net::Online>))
                    .run_if(not(crate::museum::open)),
            )
            // With the other key presses, so the focus it reads is this frame's.
            .add_systems(Update, till.in_set(GameSet::Input))
            // Before anything picks a target, after `stir` has decided whether it is up.
            .add_systems(Update, show_or_hide.in_set(GameSet::Input))
            .add_systems(
                Update,
                (
                    draw,
                    ring_focus.run_if(resource_exists::<Worms>),
                    draw_mound,
                )
                    .chain()
                    .in_set(GameSet::Present),
            )
            .add_systems(
                Update,
                stream_worms
                    .in_set(GameSet::Streaming)
                    .run_if(not(resource_exists::<crate::net::Online>))
                    .run_if(resource_exists::<Worms>)
                    .run_if(not(crate::museum::open)),
            )
            // The other half of the pair above: what `stir` decides alone, the
            // wire decides online.
            .add_systems(
                Update,
                super::follow_server::<Worm>
                    .in_set(GameSet::Movement)
                    .run_if(resource_exists::<crate::net::Online>)
                    .run_if(resource_exists::<Worms>),
            );

        // Its own registration rather than a link in the chain above, because
        // without the `net` feature there is no `Surfaced` to read.
        #[cfg(feature = "net")]
        app.add_systems(
            Update,
            (
                follow_surface.before(super::follow_server::<Worm>),
                // The bites the server throws, drawn; `stir` throws them alone.
                crate::actor::afoot::follow_strikes::<Worm>.after(follow_surface),
            )
                .in_set(GameSet::Movement)
                .run_if(resource_exists::<crate::net::Online>)
                .run_if(resource_exists::<Worms>),
        );
    }
}

/// The rise, the bite and the sink, online, off what the server says:
/// `stir`'s clips in `stir`'s order, deciding nothing.
#[cfg(feature = "net")]
fn follow_surface(
    up: Query<Has<mmorpg_net::dim2::Surfaced>>,
    mut worms: Query<
        (&mut Worm, &mut Playing, &ChildOf),
        // `follow_server` plays a death out through `slain`; left to this, a
        // worm that died up would be raised again by the next `Surfaced`.
        Without<Dead>,
    >,
) {
    for (mut worm, mut playing, hung_from) in &mut worms {
        let Ok(surfaced) = up.get(hung_from.parent()) else {
            continue;
        };

        if !surfaced {
            // Down it goes, wherever in the cycle it had got to. The hole it
            // leaves stays drawn, which is what `dug` is for.
            if matches!(worm.doing, Doing::Rising | Doing::Up | Doing::Biting) {
                worm.doing = Doing::Sinking;
                playing.restart(*SINK);
                continue;
            }
            // Nothing else online resolves the sink: `stir` is what does it
            // alone and it does not run here, so a worm left mid-sink would
            // never be under again -- and `afoot` steps over `Sinking`, so it
            // would never travel either.
            if worm.doing == Doing::Sinking && playing.done() {
                worm.doing = Doing::Buried;
            }
            continue;
        }

        match worm.doing {
            // Breaking ground: the hole is dug from here on, the same as alone.
            Doing::Buried | Doing::Travelling | Doing::Sinking => {
                worm.doing = Doing::Rising;
                worm.dug = true;
                playing.restart(*RISE);
            }
            Doing::Rising if playing.done() => worm.doing = Doing::Up,
            Doing::Biting if playing.done() => worm.doing = Doing::Up,
            _ => {}
        }
    }
}

fn load_sheet(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(RawWorms(assets.load(ART.sheet())));
}

/// Runs until the image loads. Falls back to the raw sheet rather than
/// panicking if it is not 8-bit rgba.
fn earth_the_sheet(
    mut commands: Commands,
    raw: Res<RawWorms>,
    mut images: ResMut<Assets<Image>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
) {
    let Some(sheet) = images.get(&raw.0) else {
        return;
    };

    let (image, copies) = match earthed(sheet) {
        Some(built) => {
            let image = images.add(built);
            crate::dev::reload::remade(
                &mut commands,
                std::slice::from_ref(&raw.0),
                &image,
                |sheets| earthed(sheets[0]),
            );
            (image, COPIES)
        }
        None => {
            warn!("the worm sheet is not 8-bit rgba; its earth is left as drawn");
            (raw.0.clone(), 1)
        }
    };

    commands.insert_resource(Worms {
        layout: layouts.add(layout_for(copies)),
        image,
        copies,
    });
    commands.remove_resource::<RawWorms>();
}

/// Cuts every row of every copy: an atlas index with no rectangle behind it
/// draws the entire image.
fn layout_for(copies: usize) -> TextureAtlasLayout {
    TextureAtlasLayout::from_grid(*FRAME, columns(), rows() * copies as u32, None, None)
}

/// `None` if the image is not 8-bit rgba.
fn earthed(sheet: &Image) -> Option<Image> {
    let width = sheet.width();
    let height = sheet.height();
    let source = sheet.data.as_ref()?;
    if source.len() != (width * height * 4) as usize {
        return None;
    }

    let pixels = (width * height) as usize;
    let cell = |at: usize| -> [u8; 4] {
        source[at * 4..at * 4 + 4]
            .try_into()
            .expect("four bytes to a pixel")
    };
    let clear = [0, 0, 0, 0];

    // Every pixel of the sheet goes to exactly one of the two.
    let animal: Vec<[u8; 4]> = (0..pixels)
        .map(cell)
        .map(|colour| match is_earth(colour) {
            true => clear,
            false => colour,
        })
        .collect();
    let ground: Vec<[u8; 4]> = (0..pixels)
        .map(cell)
        .map(|colour| match is_earth(colour) {
            true => colour,
            false => clear,
        })
        .collect();

    // The lit lip; every other earth pixel is shaded relative to it.
    let lit = ground
        .iter()
        .filter(|colour| colour[3] != 0)
        .map(|colour| brightness([colour[0], colour[1], colour[2]]))
        .fold(0.0f32, f32::max);

    let mut data: Vec<[u8; 4]> = Vec::with_capacity(pixels * COPIES);
    data.extend_from_slice(&animal);
    data.extend(ringed(&animal, width));
    for shade in DIRT_PALETTE {
        for grit in 0..MOUNDS {
            data.extend(earth_of(&ground, width, shade, lit, grit));
        }
    }
    for shade in DIRT_PALETTE {
        for grit in 0..MOUNDS {
            data.extend(ridge_of(width, height, shade, grit));
        }
    }

    Some(Image::new(
        Extent3d {
            width,
            height: height * COPIES as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data.into_iter().flatten().collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ))
}

fn earth_of(ground: &[[u8; 4]], width: u32, shade: [u8; 3], lit: f32, grit: usize) -> Vec<[u8; 4]> {
    ground
        .iter()
        .enumerate()
        .map(|(at, colour)| {
            if colour[3] == 0 {
                return *colour;
            }
            let against = match lit > 0.0 {
                true => brightness([colour[0], colour[1], colour[2]]) / lit,
                false => 1.0,
            };
            let at = IVec2::new((at as u32 % width) as i32, (at as u32 / width) as i32);
            let earth = gritty(shade, at, grit);
            let shaded = earth.map(|channel| (channel as f32 * against).round().min(255.0) as u8);
            [shaded[0], shaded[1], shaded[2], colour[3]]
        })
        .collect()
}

/// One block of the travelling heap: [`RIDGE_FRAMES`] cells along the top
/// row, the rest of the block clear. Which dirt is not known until a worm is
/// put on a tile.
fn ridge_of(width: u32, height: u32, shade: [u8; 3], grit: usize) -> Vec<[u8; 4]> {
    let clear = [0, 0, 0, 0];
    let mut block = vec![clear; (width * height) as usize];
    let middle = FRAME.x as i32 / 2;

    for frame in 0..RIDGE_FRAMES as i32 {
        // Breathes by a pixel so the heap reads as moving rather than as a stone.
        let swell = i32::from(frame == 1 || frame == 2);
        let high = RIDGE_HIGH + swell;
        let half = RIDGE_HALF + swell;
        let left = frame * FRAME.x as i32;

        let mut put = |x: i32, y: i32, colour: [u8; 4]| {
            let (x, y) = (left + x, y);
            if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
                return;
            }
            block[(y as u32 * width + x as u32) as usize] = colour;
        };

        for step in 0..high {
            // Elliptical: full width at the ground line, a point at the crest.
            let up = step as f32 / (high - 1).max(1) as f32;
            let span = (half as f32 * (1.0 - up * up).max(0.0).sqrt()).round() as i32;
            let y = *MOUTH as i32 - step;
            for across in -span..=span {
                let x = middle + across;
                let speck = heaped(shade, IVec2::new(x + frame, y), grit);
                // Lit along the crest and shaded at the foot, as the mound is.
                let lift = 0.72 + 0.46 * up;
                let shaded = speck.map(|channel| (channel as f32 * lift).round().min(255.0) as u8);
                put(x, y, [shaded[0], shaded[1], shaded[2], 255]);
                // A lip of shadow so the heap sits on the ground rather than over it.
                if step == 0 {
                    let lip = crate::world::terrain::DIRT_SHADOW;
                    put(x, y + 1, [lip[0], lip[1], lip[2], 255]);
                }
            }
        }
    }

    block
}

/// Grit for the heap. Thinner than [`gritty`]'s: a heap is loose earth seen for
/// a moment, and the hole's density on it reads as gravel.
fn heaped(shade: [u8; 3], at: IVec2, grit: usize) -> [u8; 3] {
    let roll = hash(at + IVec2::new(grit as i32 * 3301 + 617, grit as i32 * 9151));
    match roll % 16 {
        0 => DIRT_PEBBLE,
        1 => DIRT_PIT,
        _ => shade,
    }
}

/// A worm throws up the ground's own grit (see [`crate::world::terrain`]).
/// Mostly plain earth, since more grit reads as gravel.
fn gritty(shade: [u8; 3], at: IVec2, grit: usize) -> [u8; 3] {
    let roll = hash(at + IVec2::new(grit as i32 * 3301 + 617, grit as i32 * 9151));
    match roll % 9 {
        0 => DIRT_PEBBLE,
        1 => DIRT_PEBBLE_SHADOW,
        2 => DIRT_PIT,
        3 => DIRT_CRUST,
        _ => shade,
    }
}

/// Round the worm only, never the mound; per cell, so no ring leaks into a
/// neighbouring frame.
fn ringed(sheet: &[[u8; 4]], width: u32) -> Vec<[u8; 4]> {
    let mut out = sheet.to_vec();
    let height = sheet.len() as u32 / width;

    let worm = |x: i32, y: i32| -> bool {
        if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
            return false;
        }
        sheet[(y as u32 * width + x as u32) as usize][3] == 255
    };

    for y in 0..height as i32 {
        for x in 0..width as i32 {
            let here = (y as u32 * width + x as u32) as usize;
            if worm(x, y) || sheet[here][3] != 0 {
                continue;
            }
            // Diagonals count, or the ring breaks at every corner.
            let touching = (-1..=1).any(|dy| {
                (-1..=1).any(|dx| {
                    if dx == 0 && dy == 0 {
                        return false;
                    }
                    let (across, up) = (x + dx, y + dy);
                    across / FRAME.x as i32 == x / FRAME.x as i32
                        && up / FRAME.y as i32 == y / FRAME.y as i32
                        && worm(across, up)
                })
            });
            if touching {
                out[here] = RING;
            }
        }
    }

    out
}

/// Bare earth only: the art draws a hole in dirt.
pub use rareicon_world::fauna::worm_at;

fn sits_at(tile: IVec2) -> Vec2 {
    let middle = tile.as_vec2() * TILE_SIZE as f32 + Vec2::splat(TILE_SIZE as f32 / 2.0);
    let roll = hash(tile + IVec2::new(9377, 2503));
    let off = Vec2::new(
        (roll % 1000) as f32 / 1000.0 - 0.5,
        ((roll / 1000) % 1000) as f32 / 1000.0 - 0.5,
    );
    middle + off * 2.0 * JITTER
}

fn rouse_for(tile: IVec2) -> f32 {
    let roll = hash(tile + IVec2::new(5051, 7043)) % 1000;
    ROUSE_SHORTEST + roll as f32 / 1000.0 * (ROUSE_LONGEST - ROUSE_SHORTEST)
}

fn worms_in(coord: ChunkCoord, gone: &Gone) -> Vec<(IVec2, Vec2)> {
    let origin = coord.origin_tile();
    (0..CHUNK_TILES as i32)
        .flat_map(|row| (0..CHUNK_TILES as i32).map(move |column| IVec2::new(column, row)))
        .map(|offset| origin + offset)
        .filter(|tile| !gone.0.contains(tile))
        .filter(|tile| worm_at(*tile))
        .map(|tile| (tile, sits_at(tile)))
        .collect()
}

fn stream_worms(
    mut commands: Commands,
    gone: Res<Gone>,
    worms: Res<Worms>,
    mut spread: ResMut<Spread<Wormed>>,
    player: Query<&Transform, With<Player>>,
) {
    let Some(centre) = centred_on(&player) else {
        return;
    };

    spread.around(&mut commands, centre, |commands, coord, parent| {
        // Spawned one at a time: not every worm has a mound, so bundles differ in shape.
        for (tile, at) in worms_in(coord, &gone) {
            spawn(commands, &worms, parent, tile, at);
        }
    });
}

/// Below this a worm is not going anywhere sideways, and the drawn facing is
/// kept rather than flipped on float noise.
const STIRRING: f32 = 1.0;

/// Being walked by the server surfaces a worm, and stopping puts it back
/// under. `dug` stays true once it has broken ground.
impl Afoot for Worm {
    /// Back down into its hole and left there, which is what `grave` offers a
    /// hoe. `dug` is set whatever it was doing: it died where it stands.
    fn slain(&mut self, playing: &mut Playing, _delta: f32) {
        self.dug = true;
        match self.doing {
            Doing::Buried => {}
            Doing::Sinking if playing.done() => self.doing = Doing::Buried,
            Doing::Sinking => {}
            _ => {
                self.doing = Doing::Sinking;
                playing.restart(*SINK);
            }
        }
    }

    fn afoot(&mut self, going: Vec2, _delta: f32) {
        if going.length_squared() > STIRRING * STIRRING
            && let Some(facing) = Facing::of(going, quarter(self.facing))
        {
            self.facing = side(facing, self.facing);
        }

        // Out of the hole, or on the way in or out of it: `follow_surface`
        // owns those. Letting a standing worm read as `Buried` had it rise
        // again on the next frame, for as long as it was up.
        if matches!(
            self.doing,
            Doing::Rising | Doing::Up | Doing::Sinking | Doing::Biting
        ) {
            return;
        }

        // Being walked is not a reason to be out of the hole.
        self.doing = match going.length_squared() > STIRRING * STIRRING {
            true => Doing::Travelling,
            false => Doing::Buried,
        };
    }

    fn facing(&self) -> Facing {
        quarter(self.facing)
    }

    /// A bite only from up out of the hole; one counted while it is still on
    /// the way up was never seen begin.
    fn strike(&mut self, facing: Facing, playing: &mut Playing) {
        self.facing = side(facing, self.facing);
        if self.doing == Doing::Up {
            self.doing = Doing::Biting;
            playing.restart(*BITE);
        }
    }

    /// `draw` owns this one. `Up` is entered at the pose the rise ends on and
    /// `Buried` holds the sink's last frame, and neither survives being played
    /// from the top every frame.
    fn clip(&self) -> Option<Clip> {
        None
    }
}

pub fn spawn(commands: &mut Commands, worms: &Worms, parent: Entity, tile: IVec2, at: Vec2) {
    {
        {
            let rouse = rouse_for(tile);
            let shade = shade_at(tile);
            let grit = (hash(tile + IVec2::new(4513, 1607)) % MOUNDS as u32) as usize;

            let worm = commands
                .spawn((
                    ChildOf(parent),
                    Worm {
                        doing: Doing::Buried,
                        wait: Timer::from_seconds(rouse, TimerMode::Once),
                        rouse,
                        rest: Timer::from_seconds(*BITE_REST, TimerMode::Once),
                        facing: drawn_facing(),
                        dug: false,
                        struck: false,
                    },
                    // Declared up front so `duty::ward_themselves` can ward before the bite.
                    crate::actor::ailment::Venomous(*WORM_VENOM),
                    rareicon_world::sheet::NpcId::of("garden-worm").bundle(),
                    body(worms, at),
                    // Spawned hidden rather than on approach, which would need commands in a
                    // system that otherwise only reads.
                    Visibility::Hidden,
                ))
                .id();

            // The mound is a child, so the worm's sort depth is taken back off to land it
            // on [`MOUND_Z`].
            if let Some((earth, ridge)) = worms.earth(shade, grit).zip(worms.ridge(shade, grit)) {
                commands.spawn((
                    ChildOf(worm),
                    Mound { earth, ridge },
                    Sprite {
                        image: worms.image.clone(),
                        texture_atlas: Some(TextureAtlas {
                            layout: worms.layout.clone(),
                            index: (earth.first + RISE.row * columns()) as usize,
                        }),
                        ..default()
                    },
                    anchor_at_mouth(),
                    crate::iso::Overhangs,
                    // Replaced every frame by `draw_mound`; this is only what
                    // it is drawn at before the first one runs.
                    Transform::from_xyz(0.0, 0.0, MOUND_Z - sort_z_at(at.y)),
                ));
            }
        }
    }
}

/// What is seen of a worm, without what it does or the hole it digs: the
/// museum stands this on a plinth.
pub(crate) fn body(worms: &Worms, at: Vec2) -> impl Bundle {
    let cells = worms.worm(false);
    (
        Playing::new(*RISE, cells),
        Sprite {
            image: worms.image.clone(),
            texture_atlas: Some(TextureAtlas {
                layout: worms.layout.clone(),
                index: (cells.first + RISE.row * columns()) as usize,
            }),
            ..default()
        },
        anchor_at_mouth(),
        // Drawn down into its hole past the mouth it stands at: a card at the
        // mouth buried that, and the ground cut the worm off flat.
        crate::iso::Overhangs,
        Transform::from_translation(at.extend(sort_z_at(at.y))),
    )
}

fn anchor_at_mouth() -> Anchor {
    ART.foot()
}

fn stir(
    time: Res<Time>,
    // Nearest of the party, not just the player, or a golem could stand on a worm.
    ours: crate::actor::party::Standing,
    mut bites: MessageWriter<Hurt>,
    mut venom: MessageWriter<Envenom>,
    mut worms: Query<(&mut Worm, &Transform, &mut Playing, Option<&Dead>)>,
) {
    for (mut worm, at, mut playing, dead) in &mut worms {
        let at = at.translation.truncate();
        let Some((bitten, player)) = crate::actor::party::nearest(at, &ours) else {
            continue;
        };
        // With height: a worm under a tower does not bite the deck.
        let near = rareicon_world::structures::apart(at, player, crate::iso::now());
        worm.rest.tick(time.delta());

        // Not despawned: its mound is a child, and the hole outlives the worm.
        if dead.is_some() {
            worm.slain(&mut playing, time.delta_secs());
            continue;
        }

        match worm.doing {
            // Only the server walks a worm, and `stir` does not run online, so
            // nothing here has anything to say about one.
            Doing::Travelling => continue,
            Doing::Buried => {
                // The clock only runs while someone is near, so walking past leaves it be.
                if near > *SURFACE_RANGE {
                    worm.wait.reset();
                    continue;
                }
                if worm.wait.tick(time.delta()).is_finished() {
                    worm.doing = Doing::Rising;
                    worm.facing = facing(at, player, worm.facing);
                    worm.dug = true;
                    playing.restart(*RISE);
                }
            }

            Doing::Rising => {
                if playing.done() {
                    worm.doing = Doing::Up;
                    worm.wait = Timer::from_seconds(PATIENCE, TimerMode::Once);
                }
            }

            Doing::Up => {
                worm.facing = facing(at, player, worm.facing);

                if near <= *BITE_RANGE && worm.rest.is_finished() {
                    worm.doing = Doing::Biting;
                    worm.struck = false;
                    playing.restart(*BITE);
                    continue;
                }
                // Anything nearer resets the clock, so it waits for the player to leave.
                if near <= *SINK_RANGE {
                    worm.wait.reset();
                    continue;
                }
                if worm.wait.tick(time.delta()).is_finished() {
                    worm.doing = Doing::Sinking;
                    playing.restart(*SINK);
                }
            }

            Doing::Biting => {
                // Only if still in reach when the bite lands; stepping back dodges it.
                if !worm.struck && playing.frame() >= bite_lands() {
                    worm.struck = true;
                    if FIGHTER.lands(near) {
                        bites.write(Hurt {
                            target: bitten,
                            amount: *BITE_HURTS,
                            from: None,
                            guarded: true,
                            soaked: true,
                        });
                        venom.write(Envenom {
                            target: bitten,
                            level: *WORM_VENOM,
                        });
                    }
                }
                if playing.done() {
                    worm.doing = Doing::Up;
                    worm.wait = Timer::from_seconds(PATIENCE, TimerMode::Once);
                    worm.rest = Timer::from_seconds(*BITE_REST, TimerMode::Once);
                }
            }

            Doing::Sinking => {
                if playing.done() {
                    worm.doing = Doing::Buried;
                    worm.wait = Timer::from_seconds(worm.rouse, TimerMode::Once);
                }
            }
        }
    }
}

/// Which side a worm turned `was` shows toward `player`.
fn facing(at: Vec2, player: Vec2, was: f32) -> f32 {
    side(Facing::toward(player - at, quarter(was)), was)
}

/// Only the side: a worm is drawn by flipping one sprite, so turned square on
/// it keeps whichever side it was showing.
fn side(facing: Facing, was: f32) -> f32 {
    match facing {
        Facing::Left => -1.0,
        Facing::Right => 1.0,
        Facing::Front | Facing::Back => was,
    }
}

fn quarter(side: f32) -> Facing {
    match side < 0.0 {
        true => Facing::Left,
        false => Facing::Right,
    }
}

/// Position and draw depth are set once at spawn; worms never move.
fn draw(mut worms: Query<(&Worm, &mut Playing, &mut Sprite, &mut Visibility)>) {
    for (worm, mut playing, mut sprite, mut showing) in &mut worms {
        // Undug ground draws nothing; once dug, the hole stays.
        if worm.doing == Doing::Buried && !worm.dug {
            showing.set_if_neq(Visibility::Hidden);
            continue;
        }

        // Underground: the heap is all there is to see, and `draw_mound` shows
        // it in spite of this (see [`Visibility::Visible`]).
        if worm.doing == Doing::Travelling {
            showing.set_if_neq(Visibility::Hidden);
            playing.play(RIDGE);
            continue;
        }

        showing.set_if_neq(Visibility::Inherited);
        match worm.doing {
            // Taken up at the pose the rise ends on; `play(RISE)` would replay the rise
            // after a bite.
            Doing::Up => playing.enter(*IDLE, IDLE_FROM),
            // The sink's last frame is the empty hole.
            Doing::Buried => playing.hold(*SINK),
            doing => playing.play(clip_for(doing)),
        }
        let flip = ART.flip(motion_for(worm.doing), quarter(worm.facing));
        if sprite.flip_x != flip {
            sprite.flip_x = flip;
        }
    }
}

/// Turns over the run in focus; its mound is a child and goes with it.
fn till(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    bound: Res<Bindings>,
    wearing: Wearing,
    mut focus: ResMut<Focus>,
    mut turned: MessageWriter<Turned>,
    mut player: Query<&mut Energy, With<Player>>,
    // Global, because online the worm hangs at the origin of the body the
    // server moves, and its own translation is nothing.
    worms: Query<&GlobalTransform, With<Worm>>,
) {
    let Some(worn) = wearing.get() else {
        return;
    };
    if !bound.just_pressed(Action::Work, &keys) || !holding_the_hoe(worn) {
        return;
    }
    let Some(found) = focus.0 else {
        return;
    };
    if !found.in_reach || !matches!(found.what, What::Grave(_)) {
        return;
    }
    // The focus may be a frame old, so its entity may be gone with its chunk.
    let Ok(at) = worms.get(found.entity) else {
        return;
    };

    // Refused outright rather than half-paid.
    if let Ok(mut energy) = player.single_mut() {
        if energy.now() < TILL_COST {
            return;
        }
        energy.take(TILL_COST);
    }

    focus.0 = None;
    turned.write(Turned {
        at: at.translation().truncate(),
    });
    commands.entity(found.entity).despawn();
}

/// Also asked by the focus, so a run is only offered to someone who can work it.
pub fn holding_the_hoe(worn: &Worn) -> bool {
    worn.get(GarbSlot::Pick)
        .is_some_and(|tool| tool.pick == HOE)
}

/// Follows its worm's playhead rather than keeping a clock of its own, which
/// would drift a frame out the moment either was restarted.
fn draw_mound(
    worms: Query<(&Worm, &Playing, &GlobalTransform)>,
    mut mounds: Query<(
        &ChildOf,
        &Mound,
        &mut Sprite,
        &mut Visibility,
        &mut Transform,
    )>,
) {
    for (of, mound, mut sprite, mut showing, mut at) in &mut mounds {
        let Ok((worm, playing, worm_at)) = worms.get(of.parent()) else {
            continue;
        };

        // Every frame rather than once at spawn: a travelling heap's depth
        // cannot be baked in, and `net::beasts::flatten` does not reach this
        // far down.
        let under = MOUND_Z - worm_at.translation().z;
        if (at.translation.z - under).abs() > f32::EPSILON {
            at.translation.z = under;
        }
        let travelling = worm.doing == Doing::Travelling;
        // `Visible` rather than `Inherited`, which is the whole trick: the worm
        // above is hidden while it travels and the heap must not go with it.
        showing.set_if_neq(match travelling {
            true => Visibility::Visible,
            false => Visibility::Inherited,
        });

        let step = playing.index() as u32 - playing.cells().first;
        let from = match travelling {
            true => mound.ridge,
            false => mound.earth,
        };
        let index = (from.first + step) as usize;
        if sprite
            .texture_atlas
            .as_ref()
            .is_some_and(|atlas| atlas.index != index)
            && let Some(atlas) = sprite.texture_atlas.as_mut()
        {
            atlas.index = index;
        }
    }
}

/// Separate from `harvest::ring_focus` because it needs this module's atlas layout.
fn ring_focus(
    focus: Res<Focus>,
    sheet: Res<Worms>,
    mut worms: Query<(Entity, &mut Playing), With<Worm>>,
) {
    let wanted = focus.0.map(|found| found.entity);
    for (entity, mut playing) in &mut worms {
        playing.shift(sheet.worm(Some(entity) == wanted));
    }
}

fn clip_for(doing: Doing) -> Clip {
    match doing {
        Doing::Travelling => RIDGE,
        doing => drawn(motion_for(doing)),
    }
}

/// The ridge is generated rather than drawn, so travelling is drawn as the
/// sink it ends in.
fn motion_for(doing: Doing) -> Motion {
    match doing {
        Doing::Rising => Motion::Rise,
        Doing::Up => Motion::Idle,
        Doing::Biting => Motion::Attack,
        Doing::Sinking | Doing::Buried | Doing::Travelling => Motion::Sink,
    }
}

#[cfg(test)]
mod tests {
    /// The worm's `draw` owns its clip and visibility, so it has to run
    /// online too, and a bite lands on the windup the row gives.
    #[test]
    fn the_bite_lands_on_the_beat_the_server_keeps() {
        let drawn = bite_lands() as f32 * BITE.hold;
        assert!((drawn - FIGHTER.windup).abs() < 1e-5);
    }

    #[test]
    fn a_worm_the_server_brought_up_is_drawn_online() {
        let mut app = App::new();
        app.insert_resource(crate::net::Online)
            .add_systems(Update, draw);

        let worm = app
            .world_mut()
            .spawn((
                Worm {
                    doing: Doing::Biting,
                    wait: Timer::from_seconds(1.0, TimerMode::Once),
                    rouse: 1.0,
                    rest: Timer::from_seconds(1.0, TimerMode::Once),
                    facing: drawn_facing(),
                    dug: true,
                    struck: false,
                },
                Playing::new(
                    *SINK,
                    Cells {
                        columns: 8,
                        first: 0,
                    },
                ),
                Sprite::default(),
                Visibility::Hidden,
            ))
            .id();
        app.update();

        assert_eq!(
            app.world().get::<Visibility>(worm),
            Some(&Visibility::Inherited),
            "a biting worm was left hidden"
        );
        assert_eq!(
            app.world().get::<Playing>(worm).map(Playing::clip),
            Some(clip_for(Doing::Biting)),
            "it was drawn in whatever pose it was holding rather than the bite"
        );
    }

    use super::*;
    use crate::world::terrain::{is_dirt, is_water};

    /// Only `stir` ran the rouse-rise-sink cycle and it runs alone, so online
    /// a worm kept the `Buried`, undug state it was spawned with -- which
    /// `draw` draws as nothing. Every worm the server placed was invisible.
    #[test]
    fn a_worm_the_server_carries_about_comes_up() {
        let mut worm = Worm {
            doing: Doing::Buried,
            wait: Timer::from_seconds(1.0, TimerMode::Once),
            rouse: 1.0,
            rest: Timer::from_seconds(1.0, TimerMode::Once),
            facing: drawn_facing(),
            dug: false,
            struck: false,
        };

        worm.afoot(Vec2::new(-20.0, 0.0), 1.0 / 60.0);
        assert_eq!(
            worm.doing,
            Doing::Travelling,
            "a worm being carried stayed put"
        );
        assert!(
            !worm.dug,
            "it left a hole behind without ever coming up out of one"
        );
        assert_eq!(worm.facing, -1.0, "it did not turn the way it was going");

        worm.afoot(Vec2::ZERO, 1.0 / 60.0);
        assert_eq!(worm.doing, Doing::Buried);
    }

    /// The cycle the server drives, online, where `stir` is not running.
    #[cfg(feature = "net")]
    #[test]
    fn a_worm_the_server_rears_comes_up_bites_and_goes_back_down() {
        use mmorpg_net::dim2::{Gnashed, Surfaced};

        let mut app = App::new();
        app.add_message::<crate::actor::combat::Swung>()
            .add_message::<crate::actor::vitals::Struck>()
            .add_systems(
                Update,
                (
                    crate::actor::afoot::follow_swings,
                    follow_surface,
                    crate::actor::afoot::follow_strikes::<Worm>,
                )
                    .chain(),
            );

        let body = app.world_mut().spawn(Gnashed::default()).id();
        let art = app
            .world_mut()
            .spawn((
                ChildOf(body),
                Worm {
                    doing: Doing::Travelling,
                    wait: Timer::from_seconds(1.0, TimerMode::Once),
                    rouse: 1.0,
                    rest: Timer::from_seconds(1.0, TimerMode::Once),
                    facing: drawn_facing(),
                    dug: false,
                    struck: false,
                },
                Playing::new(RIDGE, worm_cells(false)),
            ))
            .id();

        let doing = |app: &App| app.world().get::<Worm>(art).unwrap().doing;
        let run_out = |app: &mut App, clip: Clip| {
            let mut playing = app.world_mut().get_mut::<Playing>(art).unwrap();
            for _ in 0..clip.frames {
                playing.advance(std::time::Duration::from_secs_f32(clip.hold));
            }
        };

        // Nothing said about it yet: it is travelling and stays that way.
        app.update();
        assert_eq!(doing(&app), Doing::Travelling, "it surfaced unasked");

        app.world_mut().entity_mut(body).insert(Surfaced);
        app.update();
        assert_eq!(doing(&app), Doing::Rising, "it stayed under a player");
        assert!(app.world().get::<Worm>(art).unwrap().dug, "it left no hole");

        run_out(&mut app, *RISE);
        app.update();
        assert_eq!(doing(&app), Doing::Up);

        // The count going up is the bite, turned at its aim; the same count
        // again is not.
        app.world_mut()
            .get_mut::<Gnashed>(body)
            .unwrap()
            .swing(crate::actor::camera::from_screen(Vec2::NEG_X));
        app.update();
        assert_eq!(doing(&app), Doing::Biting, "the bite never landed");
        assert_eq!(
            app.world().get::<Worm>(art).unwrap().facing,
            -1.0,
            "it bit away from its aim"
        );
        run_out(&mut app, *BITE);
        app.update();
        assert_eq!(doing(&app), Doing::Up);
        app.update();
        assert_eq!(doing(&app), Doing::Up, "one bite was drawn twice");

        app.world_mut().entity_mut(body).remove::<Surfaced>();
        app.update();
        assert_eq!(doing(&app), Doing::Sinking);
        run_out(&mut app, *SINK);
        app.update();
        assert_eq!(doing(&app), Doing::Buried, "it never finished going down");
    }

    /// `follow_server` runs after `follow_surface`, and a standing worm's
    /// zero velocity is not buried.
    #[cfg(feature = "net")]
    #[test]
    fn a_worm_that_is_up_stays_up_while_the_server_walks_it() {
        use crate::actor::player::Velocity;
        use mmorpg_net::dim2::{Gnashed, Surfaced};

        let mut app = App::new();
        app.init_resource::<Time>().add_systems(
            Update,
            (follow_surface, super::super::follow_server::<Worm>).chain(),
        );

        let body = app
            .world_mut()
            .spawn((Gnashed::default(), Surfaced, Velocity::default()))
            .id();
        let art = app
            .world_mut()
            .spawn((
                ChildOf(body),
                Worm {
                    doing: Doing::Buried,
                    wait: Timer::from_seconds(1.0, TimerMode::Once),
                    rouse: 1.0,
                    rest: Timer::from_seconds(1.0, TimerMode::Once),
                    facing: drawn_facing(),
                    dug: false,
                    struck: false,
                },
                Playing::new(*RISE, worm_cells(false)),
            ))
            .id();

        app.update();
        {
            let mut playing = app.world_mut().get_mut::<Playing>(art).unwrap();
            for _ in 0..RISE.frames {
                playing.advance(std::time::Duration::from_secs_f32(RISE.hold));
            }
        }
        for _ in 0..3 {
            app.update();
            assert_eq!(
                app.world().get::<Worm>(art).unwrap().doing,
                Doing::Up,
                "it went back to rising while the server still had it up"
            );
        }
    }

    /// Killed while up, online: it goes back down into its hole and stays
    /// there for the hoe, whatever the wire says about it being up.
    #[cfg(feature = "net")]
    #[test]
    fn a_worm_killed_online_sinks_into_its_hole_and_stays_there() {
        use crate::actor::player::Velocity;
        use mmorpg_net::dim2::{Gnashed, Surfaced};

        let mut app = App::new();
        app.init_resource::<Time>().add_systems(
            Update,
            (follow_surface, super::super::follow_server::<Worm>).chain(),
        );
        let body = app
            .world_mut()
            .spawn((Gnashed::default(), Surfaced, Velocity::default()))
            .id();
        let art = app
            .world_mut()
            .spawn((
                ChildOf(body),
                Worm {
                    doing: Doing::Up,
                    wait: Timer::from_seconds(1.0, TimerMode::Once),
                    rouse: 1.0,
                    rest: Timer::from_seconds(1.0, TimerMode::Once),
                    facing: drawn_facing(),
                    dug: true,
                    struck: false,
                },
                Playing::new(*RISE, worm_cells(false)),
                Dead,
            ))
            .id();
        let worm = |app: &App| {
            let worm = app.world().get::<Worm>(art).unwrap();
            (worm.doing, worm.grave(true).is_some())
        };

        app.update();
        assert_eq!(worm(&app).0, Doing::Sinking, "it stayed up dead");
        {
            let mut playing = app.world_mut().get_mut::<Playing>(art).unwrap();
            for _ in 0..SINK.frames {
                playing.advance(std::time::Duration::from_secs_f32(SINK.hold));
            }
        }
        for _ in 0..3 {
            app.update();
            assert_eq!(
                worm(&app),
                (Doing::Buried, true),
                "no hole left for the hoe"
            );
        }

        app.world_mut().get_mut::<Velocity>(body).unwrap().0 = Vec2::new(30.0, 0.0);
        app.update();
        assert_eq!(
            worm(&app).0,
            Doing::Buried,
            "a dead worm set off travelling"
        );
    }

    /// The whole point of the state: a worm on the move is under the ground,
    /// so there is no worm to swing at and no hole to work over.
    #[test]
    fn a_travelling_worm_is_not_something_to_swing_at() {
        let worm = Worm {
            doing: Doing::Travelling,
            wait: Timer::from_seconds(1.0, TimerMode::Once),
            rouse: 1.0,
            rest: Timer::from_seconds(1.0, TimerMode::Once),
            facing: drawn_facing(),
            dug: true,
            struck: false,
        };
        assert!(worm.quarry().is_none(), "a worm underground was offered");
        assert!(worm.grave(true).is_none(), "its run was offered mid-walk");
    }

    #[test]
    fn only_a_dead_worm_leaves_a_run_to_work_over() {
        let worm = |doing: Doing, dug: bool| Worm {
            doing,
            wait: Timer::from_seconds(1.0, TimerMode::Once),
            rouse: 1.0,
            rest: Timer::from_seconds(1.0, TimerMode::Once),
            facing: drawn_facing(),
            dug,
            struck: false,
        };

        let run = worm(Doing::Buried, true).grave(true).expect("no run");
        assert_eq!(run.name, "Worm Run");
        assert_eq!(run.top, 0.0, "turned earth stands up off the ground");

        assert!(worm(Doing::Buried, true).grave(false).is_none());
        assert!(worm(Doing::Buried, false).grave(true).is_none());
        for doing in [Doing::Rising, Doing::Up, Doing::Biting, Doing::Sinking] {
            assert!(worm(doing, true).grave(true).is_none(), "{doing:?}");
        }
    }

    #[test]
    fn a_worm_and_its_run_are_never_offered_at_once() {
        let worm = Worm {
            doing: Doing::Up,
            wait: Timer::from_seconds(1.0, TimerMode::Once),
            rouse: 1.0,
            rest: Timer::from_seconds(1.0, TimerMode::Once),
            facing: drawn_facing(),
            dug: true,
            struck: false,
        };
        assert!(worm.quarry().is_some());
        assert!(worm.grave(true).is_none());
    }

    #[test]
    fn a_hole_is_ground_rather_than_something_standing_on_it() {
        use crate::scenery::flora::FLORA_Z;

        assert!(MOUND_Z > FOOTPRINT_Z);
        assert!(MOUND_Z < FLORA_Z);

        for y in [-400.0, -37.0, 0.0, 12.5, 500.0] {
            let worm = sort_z_at(y);
            let hole = MOUND_Z - sort_z_at(y);
            assert!(
                (worm + hole - MOUND_Z).abs() < 1e-3,
                "a hole at y {y} is drawn at {}",
                worm + hole
            );
            assert!(worm + hole < FLORA_Z, "a hole at y {y} stands up");
        }
    }
    use std::path::Path;

    fn as_image(sheet: &image::RgbaImage) -> Image {
        Image::new(
            Extent3d {
                width: sheet.width(),
                height: sheet.height(),
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            sheet.as_raw().clone(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        )
    }

    /// `None` when this checkout lacks the sheet; it is not in the repository.
    fn sheet() -> Option<image::RgbaImage> {
        let path = Path::new("assets").join(ART.sheet());
        path.exists().then(|| {
            image::open(&path)
                .expect("the sheet is not a png")
                .to_rgba8()
        })
    }

    #[test]
    fn the_three_rows_of_the_sheet_are_three_moves_that_stop() {
        let clips = [*RISE, *BITE, *SINK];
        for clip in clips {
            assert!(clip.row < rows(), "row {} is off the sheet", clip.row);
            assert_eq!(
                clip.column, 0,
                "row {} does not start at its start",
                clip.row
            );
            assert!(
                clip.frames > 0 && clip.frames <= columns(),
                "{} frames in a row of {}",
                clip.frames,
                columns()
            );
            assert_eq!(clip.play, Play::Once, "row {} repeats", clip.row);
        }

        let mut rows: Vec<u32> = clips.iter().map(|clip| clip.row).collect();
        rows.sort_unstable();
        rows.dedup();
        assert_eq!(rows.len(), clips.len(), "two clips share a row");
    }

    #[test]
    fn the_idle_is_the_frames_that_were_already_drawn_for_it() {
        let first = IDLE.row * columns() + IDLE.column;
        assert_eq!(first, 5, "the sway does not start where the art does");
        assert_eq!(first + IDLE.frames - 1, 10, "the sway is not the six cells");
        assert!(
            IDLE.frames > columns() - IDLE.column,
            "this sway no longer crosses a row, so it is a plain clip"
        );
        assert_eq!(IDLE.play, Play::Bounce);
        assert!(IDLE.hold > RISE.hold && IDLE.hold > BITE.hold);
        assert!(first + IDLE.frames - 1 < columns() * rows());
    }

    #[test]
    fn the_pose_the_idle_is_entered_on_is_the_pose_the_rise_ends_on() {
        let Some(sheet) = sheet() else {
            return;
        };
        let cell = |index: u32| -> Vec<[u8; 4]> {
            let corner = UVec2::new(index % columns(), index / columns()) * *FRAME;
            (0..FRAME.y)
                .flat_map(|y| (0..FRAME.x).map(move |x| (x, y)))
                .map(|(x, y)| sheet.get_pixel(corner.x + x, corner.y + y).0)
                .collect()
        };

        let risen = RISE.row * columns() + RISE.frames - 1;
        let entered = IDLE.row * columns() + IDLE.column + IDLE_FROM;
        assert_eq!(
            cell(risen),
            cell(entered),
            "the worm changes pose the instant it finishes standing up"
        );

        assert_eq!(cell(7), cell(8), "cells seven and eight came apart");
    }

    #[test]
    fn a_worm_that_is_up_sways_rather_than_standing_still() {
        let mut playing = Playing::new(*IDLE, worm_cells(false));
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..24 {
            seen.insert(playing.index());
            playing.advance(std::time::Duration::from_secs_f32(IDLE.hold));
        }
        let first = (IDLE.row * columns() + IDLE.column) as usize;
        let last = first + IDLE.frames as usize - 1;
        assert_eq!(seen.iter().min(), Some(&first));
        assert_eq!(seen.iter().max(), Some(&last));
        assert_eq!(seen.len(), IDLE.frames as usize, "it missed a frame");
        assert!(!playing.done(), "the sway stopped");
    }

    #[test]
    fn every_frame_a_clip_asks_for_is_drawn_on_the_sheet() {
        let Some(sheet) = sheet() else {
            return;
        };
        for clip in [*RISE, *BITE, *SINK] {
            for frame in 0..clip.frames {
                let at = UVec2::new(frame, clip.row) * *FRAME;
                let drawn = (0..FRAME.y)
                    .flat_map(|y| (0..FRAME.x).map(move |x| (x, y)))
                    .filter(|(x, y)| sheet.get_pixel(at.x + x, at.y + y).0[3] > 0)
                    .count();
                assert!(drawn > 0, "row {} frame {frame} is an empty cell", clip.row);
            }
        }
    }

    #[test]
    fn the_attack_row_stops_where_the_art_does() {
        let Some(sheet) = sheet() else {
            return;
        };
        for frame in BITE.frames..columns() {
            let at = UVec2::new(frame, BITE.row) * *FRAME;
            let drawn = (0..FRAME.y)
                .flat_map(|y| (0..FRAME.x).map(move |x| (x, y)))
                .filter(|(x, y)| sheet.get_pixel(at.x + x, at.y + y).0[3] > 0)
                .count();
            assert_eq!(
                drawn, 0,
                "cell {frame} of the attack row is drawn after all"
            );
        }
    }

    #[test]
    fn the_worm_is_pink_and_the_ground_is_not() {
        let Some(sheet) = sheet() else {
            return;
        };
        // Everything it calls earth sits in the mound at the foot of the cell.
        let mut earth = 0;
        for (x, y, pixel) in sheet.enumerate_pixels() {
            if !is_earth(pixel.0) {
                continue;
            }
            earth += 1;
            assert!(
                y % FRAME.y >= 24,
                "it took a pixel of worm for ground at {x},{y}"
            );
        }
        assert!(
            earth > 100,
            "only {earth} pixels of ground on the whole sheet"
        );
    }

    #[test]
    fn the_mound_comes_out_the_colour_of_the_ground_it_is_in() {
        let Some(sheet) = sheet() else {
            return;
        };
        let built = earthed(&as_image(&sheet)).expect("the sheet is 8-bit rgba");
        let data = built.data.as_ref().expect("the atlas has pixels");

        let width = sheet.width() as usize;
        let rows = sheet.height() as usize;
        let at = |x: usize, y: usize, block: usize| -> [u8; 4] {
            let i = ((y + block * rows) * width + x) * 4;
            data[i..i + 4].try_into().unwrap()
        };

        assert_eq!(built.height(), sheet.height() * COPIES as u32);

        let mut worm_kept = 0;
        for y in 0..rows {
            for x in 0..width {
                let was = sheet.get_pixel(x as u32, y as u32).0;
                let now = at(x, y, 0);
                match is_earth(was) {
                    true => assert_eq!(now[3], 0, "ground left in the worm at {x},{y}"),
                    false => {
                        assert_eq!(was, now, "the worm was recoloured at {x},{y}");
                        worm_kept += 1;
                    }
                }
            }
        }
        assert!(worm_kept > 1000, "hardly any worm left in the animal block");

        // Grit 0 is the plain mound.
        for (shade, ground) in DIRT_PALETTE.iter().enumerate() {
            let block = WORM_BLOCKS + shade * MOUNDS;
            let mut lightest = [0u8; 3];
            let mut earth_kept = 0;
            let mut seen = std::collections::BTreeSet::new();
            for y in 0..rows {
                for x in 0..width {
                    let was = sheet.get_pixel(x as u32, y as u32).0;
                    let now = at(x, y, block);
                    if !is_earth(was) {
                        assert_eq!(now[3], 0, "worm left in the mound at {x},{y}");
                        continue;
                    }
                    earth_kept += 1;
                    let colour = [now[0], now[1], now[2]];
                    seen.insert(colour);
                    if brightness(colour) > brightness(lightest) {
                        lightest = colour;
                    }
                }
            }
            assert!(earth_kept > 20, "hardly any ground in variant {shade}");

            // The lit lip is the reference tone, so plain earth lands exactly on the palette.
            assert!(
                seen.contains(ground),
                "variant {shade} never draws its own earth"
            );

            // Shading only scales down from the lit lip (see `earth_of`).
            let brightest = [
                *ground,
                DIRT_PEBBLE,
                DIRT_PEBBLE_SHADOW,
                DIRT_PIT,
                DIRT_CRUST,
            ]
            .into_iter()
            .map(brightness)
            .fold(0.0f32, f32::max);
            assert!(
                brightness(lightest) <= brightest + 1.0,
                "variant {shade} threw up {lightest:?}, brighter than the ground it came from"
            );
        }
    }

    #[test]
    fn every_block_of_the_atlas_is_its_own() {
        let mut taken = std::collections::BTreeSet::new();
        taken.insert(worm_cells(false).first);
        assert!(
            taken.insert(worm_cells(true).first),
            "the ring shares a block"
        );
        for shade in 0..VARIANTS {
            for grit in 0..MOUNDS {
                assert!(
                    taken.insert(earth_cells(shade, grit).first),
                    "shade {shade} grit {grit} shares a block"
                );
                assert!(
                    taken.insert(ridge_cells(shade, grit).first),
                    "shade {shade} grit {grit} heaps into another block"
                );
            }
        }
        assert_eq!(taken.len(), COPIES, "the atlas has blocks nothing reads");
    }

    #[test]
    fn a_worm_only_lies_under_bare_earth() {
        let mut found = 0;
        for y in -120..120 {
            for x in -120..120 {
                let tile = IVec2::new(x, y);
                if !worm_at(tile) {
                    continue;
                }
                found += 1;
                for corner in [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE] {
                    assert!(is_dirt(tile + corner), "a worm under the grass at {tile}");
                    assert!(!is_water(tile + corner), "a worm under a pond at {tile}");
                }
            }
        }
        assert!(found > 0, "57,600 tiles and not one worm");
    }

    #[test]
    fn worms_are_scarce_enough_to_be_worth_finding() {
        let mut total = 0;
        let chunks = 64;
        for i in 0..chunks {
            total += worms_in(ChunkCoord(IVec2::new(i % 8, i / 8)), &Gone::default()).len();
        }
        let each = total as f32 / chunks as f32;
        assert!(each < 6.0, "{each} worms a chunk, which is an infestation");
    }

    #[test]
    fn it_comes_up_nearer_than_it_goes_down() {
        assert!(*SINK_RANGE > *SURFACE_RANGE, "a worm with one range bobs");
        assert!(*BITE_RANGE < *SURFACE_RANGE, "it bites what it cannot see");
    }

    #[test]
    fn no_two_worms_wake_at_the_same_moment() {
        let rouses: Vec<f32> = (0..64)
            .map(|i| rouse_for(IVec2::new(i % 8, i / 8)))
            .collect();
        for rouse in &rouses {
            assert!(
                (ROUSE_SHORTEST..=ROUSE_LONGEST).contains(rouse),
                "a worm waits {rouse}"
            );
        }
        let mut sorted = rouses.clone();
        sorted.sort_by(f32::total_cmp);
        sorted.dedup();
        assert!(
            sorted.len() > rouses.len() / 2,
            "{} different waits across {} worms",
            sorted.len(),
            rouses.len()
        );
    }

    #[test]
    fn a_worm_that_has_bitten_is_up_again_rather_than_rising_again() {
        let mut playing = Playing::new(*RISE, worm_cells(false));
        for _ in 0..40 {
            playing.advance(std::time::Duration::from_secs_f32(RISE.hold));
        }
        playing.restart(*BITE);
        for _ in 0..40 {
            playing.advance(std::time::Duration::from_secs_f32(BITE.hold));
        }
        assert!(playing.done(), "the bite has not finished");

        playing.enter(*IDLE, IDLE_FROM);
        assert_eq!(
            playing.index(),
            (IDLE.row * columns() + IDLE.column + IDLE_FROM) as usize
        );
        assert_eq!(
            playing.index(),
            (RISE.frames - 1) as usize,
            "not the risen pose"
        );
    }

    #[test]
    fn the_hole_is_the_same_earth_at_both_ends_of_the_worm() {
        let Some(sheet) = sheet() else {
            return;
        };
        let frame = |clip: Clip, at: u32| -> Vec<[u8; 4]> {
            let corner = UVec2::new(at, clip.row) * *FRAME;
            (0..FRAME.y)
                .flat_map(|y| (0..FRAME.x).map(move |x| (x, y)))
                .map(|(x, y)| sheet.get_pixel(corner.x + x, corner.y + y).0)
                .collect()
        };
        assert_eq!(
            frame(*RISE, 0),
            frame(*SINK, SINK.frames - 1),
            "the worm comes up out of one hole and goes down into another"
        );

        let hole = frame(*SINK, SINK.frames - 1);
        let drawn: Vec<[u8; 4]> = hole.into_iter().filter(|p| p[3] > 0).collect();
        assert!(!drawn.is_empty(), "the hole is not drawn at all");
        assert!(
            drawn.iter().all(|pixel| is_earth(*pixel)),
            "there is still worm in the empty hole"
        );
    }

    #[test]
    fn a_buried_worm_that_has_dug_is_parked_on_its_hole() {
        let mut playing = Playing::new(*RISE, worm_cells(false));
        playing.restart(*SINK);
        for _ in 0..40 {
            playing.advance(std::time::Duration::from_secs_f32(SINK.hold));
        }
        assert!(playing.done());

        playing.hold(*SINK);
        assert_eq!(
            playing.index(),
            (SINK.row * columns() + SINK.frames - 1) as usize
        );

        playing.restart(*RISE);
        assert_eq!(playing.index(), (RISE.row * columns()) as usize);
    }

    #[test]
    fn the_bite_lands_on_the_frame_the_art_draws_it() {
        assert!(bite_lands() > 0, "the bite lands before the mouth opens");
        assert!(
            bite_lands() < BITE.frames,
            "the bite lands after the swing is over"
        );

        let mut playing = Playing::new(*BITE, worm_cells(false));
        let mut frames = vec![playing.frame()];
        while !playing.done() {
            playing.advance(std::time::Duration::from_secs_f32(BITE.hold));
            frames.push(playing.frame());
        }
        assert!(
            frames.contains(&bite_lands()),
            "the swing skips its own blow"
        );
    }

    #[test]
    fn a_worm_faces_whoever_is_standing_next_to_it() {
        use crate::actor::camera::from_screen;
        let at = Vec2::new(40.0, 40.0);
        assert_eq!(facing(at, at + from_screen(Vec2::X) * 20.0, -1.0), 1.0);
        assert_eq!(facing(at, at + from_screen(Vec2::NEG_X) * 20.0, 1.0), -1.0);
        assert_eq!(facing(at, at + from_screen(Vec2::Y) * 20.0, -1.0), -1.0);
    }
}
