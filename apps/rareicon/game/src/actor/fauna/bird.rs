//! Garden birds, streamed in around the player. Art is CC0; see `assets/gardenbirds/LICENSE.txt`.
//!
//! Every species but the blue jay shares one sheet so they batch into one draw call; corpses are
//! stamped into the sheet's empty bottom row at startup for the same reason. The jay has a sheet
//! of its own, drawn in four facings rather than one mirrored.
//!
//! [`Roaming::at`] is the ground under a bird, not its sprite: lift is added at draw time and never
//! touches the sort.

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::GameSet;
use crate::actor::fauna::art::Rig;
use crate::actor::fauna::{Afoot, Cells, Clip, Gone, Play, Playing, Quarry, Roaming};
use crate::actor::memao::Facing;
use crate::actor::player::{OVERLAY_Z, Player};
use crate::actor::shadow::{Caster, Lit};
use crate::actor::stats::{Embody, Stats};
use crate::actor::vitals::{Dead, Energy, Struck};
use crate::input::{Action, Bindings};
use crate::scenery::flora::sort_z_at;
use crate::scenery::harvest::{Focus, What, choose_focus};
use crate::scenery::tree::{Rooted, perches};
use crate::world::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE, world_to_tile};
use crate::world::scatter::{Scatter, Spread, centred_on};
use crate::world::terrain::hash;
use rareicon_world::art::Motion;
use rareicon_world::live::Made;
use rareicon_world::sheet;

/// The sheet and clips every species but the jay shares, read off the cardinal's
/// row. Each species' row says where its block is; a test holds the rest of every
/// row to this one, since one atlas draws them all.
pub(crate) static LAID: Made<Rig> = Made::new(|| Rig::of(Species::Cardinal.slug()));

pub(crate) static JAY: Made<Rig> = Made::new(|| Rig::of(Species::BlueJay.slug()));

/// The jay's cells are twice the size of the shared sheet's.
const JAY_SIZE: f32 = 0.5;

/// How much larger the jay is drawn at [`CRUISE`] than on the ground. Nearer the eye is the one
/// cue for height a top-down view has besides the shade.
const JAY_NEARER: f32 = 0.3;

static FRAME: Made<UVec2> = Made::new(|| LAID.frame());

fn columns() -> u32 {
    LAID.columns()
}

fn rows() -> u32 {
    LAID.rows()
}

/// One species' block, in frames: the pack's tiling.
const BLOCK: u32 = 4;

/// Every bird is drawn facing whichever way its row says, and flipped for the
/// other.
fn drawn(motion: Motion) -> Clip {
    LAID.clip(motion, Facing::Left)
}

/// Sit and hit end in a pose and hold it; a looping sit made settled birds stand up and sit down
/// forever. The walk is tuned against [`HOP_SPEED`] so the feet do not slide.
static FLIGHT: Made<Clip> = Made::new(|| drawn(Motion::Fly));
static HIT: Made<Clip> = Made::new(|| drawn(Motion::Hurt));
static SIT: Made<Clip> = Made::new(|| drawn(Motion::Sit));
static WALK: Made<Clip> = Made::new(|| drawn(Motion::Walk));

/// The sheet's empty bottom block row; [`mark_the_dead`] stamps one corpse per species there so
/// the dead batch with the living.
const DEAD_ROW: u32 = 12;

const DEAD: Clip = Clip {
    row: 0,
    column: 0,
    frames: 1,
    hold: 1.0,
    play: Play::Once,
};

/// The corpse is the last sit frame; the crossed eye and [`TIP`] are what make it read as dead.
static CORPSE: Made<UVec2> = Made::new(|| UVec2::new(SIT.frames - 1, SIT.row));

/// The smallest mark that still reads as an X over a one-pixel eye.
const X_ARMS: [IVec2; 5] = [
    IVec2::new(0, 0),
    IVec2::new(-1, -1),
    IVec2::new(1, 1),
    IVec2::new(-1, 1),
    IVec2::new(1, -1),
];

/// Chosen per species from the pixels under the mark: a pale cross on dark birds, dark on pale.
const X_LIGHT: [u8; 4] = [240, 236, 228, 255];
const X_DARK: [u8; 4] = [18, 14, 20, 255];
const X_CONTRAST: f32 = 0.5;

/// Radians, about the feet the sprite is anchored at. Short of a quarter turn so the species is
/// still recognisable lying down.
const TIP: f32 = 1.4;

/// World units a second. There is no gravity in this game.
const FALL: f32 = 150.0;

/// How far from a tile's middle a bird may stand, in world units.
const JITTER: f32 = 5.0;

/// Chebyshev radius in chunks. A bird startled at the edge of the view needs loaded ground to fly
/// to.
const BIRD_RADIUS: i32 = 1;

/// World units: three tiles.
const STARTLE: f32 = 48.0;

const HOP_SPEED: f32 = 16.0;
const HOP_REACH: f32 = 22.0;

const SIT_SHORTEST: f32 = 1.5;
const SIT_LONGEST: f32 = 5.0;

/// Three speeds, because one speed leaves at walking pace and lands at a cruise.
const LAUNCH_SPEED: f32 = 170.0;
const FLIGHT_SPEED: f32 = 110.0;
const LANDING_SPEED: f32 = 26.0;

/// How hard a bird may change speed, in world units per second per second.
const WING: f32 = 240.0;

/// Radians per second. A flight turns from its heading rather than tweening to the goal; slower
/// circles like an aeroplane, faster loses the curve.
const TURN: f32 = 4.2;

/// Speed kept while turning hardest. Turn radius is speed over [`TURN`], so without slowing a bird
/// loops most of a tile to reach a nearby goal.
const TIGHTEN: f32 = 0.45;

/// How close to the goal a flight is over, in world units.
const TOUCHDOWN: f32 = 1.5;

/// World units over which a bird descends and slows to [`LANDING_SPEED`], so it glides in rather
/// than flying flat and sinking onto the spot.
const APPROACH: f32 = 60.0;

/// Whole pixels. Rounded because a sub-pixel sine shimmers under nearest-neighbour sampling. Added
/// to the drawn height only: [`Bird::lift`] drives the shadow and the landing.
const BOB: f32 = 1.0;

/// Tied to the flight clip; a hand-typed period drifted out of phase with the wings.
static BEAT: Made<f32> = Made::new(|| FLIGHT.hold * FLIGHT.frames as f32);

/// How far a bird flees, in world units.
const FLEE_REACH: f32 = 220.0;

/// How often a startled bird leaves for good. Spawns are a pure function of the tile, so the chunk
/// repopulates the next time it streams in.
const LEAVE_URGE: f32 = 0.3;

/// World units from the player: past the window edge (about 200) and short of the loaded ground,
/// so a bird is never despawned in view.
const LEAVE_RANGE: f32 = 520.0;

/// Above [`CRUISE`], so a departing bird keeps climbing instead of levelling off.
const DEPARTURE_LIFT: f32 = 52.0;

/// Drawn height in pixels, and how fast it changes. There is no simulated third axis.
const CRUISE: f32 = 30.0;
const CLIMB: f32 = 60.0;

/// Chance a bird done sitting flies to a tree instead of hopping; low, because the ground is where
/// birds are seen.
const FLY_URGE: f32 = 0.18;

/// World units, measured from the planned landing spot rather than the bird, so a startled bird
/// never doubles back past the player to reach a tree.
const PERCH_HUNT: f32 = 96.0;

/// How far ahead of itself a flight looks for rock, in world units. Far enough that the climb at
/// [`CLIMB`] is finished by the time the wall is under the bird.
const CLEARANCE_LOOK: f32 = 48.0;

/// Drawn height kept above a wall's own top, in pixels.
const CLEARANCE: f32 = 6.0;

/// Radians of wobble left around the diagonal a flight is pulled onto.
const SLANT_WOBBLE: f32 = 0.22;

/// The four diagonals, as the only headings a flight is laid on; see [`aslant`].
const SLANTS: [f32; 4] = [
    std::f32::consts::FRAC_PI_4,
    3.0 * std::f32::consts::FRAC_PI_4,
    -3.0 * std::f32::consts::FRAC_PI_4,
    -std::f32::consts::FRAC_PI_4,
];

const ROOST_SHORTEST: f32 = 6.0;
const ROOST_LONGEST: f32 = 18.0;

/// Half a pixel south: one sort step in front of its tree, with no epsilon of its own to keep in
/// step with [`sort_z_at`].
const PERCH_FORWARD: f32 = 0.5;

/// Must match `tree.rs` and `shadow.rs`, or they draw three different floors.
const GROUND_SQUASH: f32 = 0.46;

/// World units; about the bird's body width.
const SHADE_SPREAD: f32 = 4.0;

/// Out of 255. Darker than a character's silhouette (104) because this small soft blob loses most
/// of its area to the falloff; what has to match is how dark the middle lands.
const SHADE_ALPHA: f32 = 140.0;

/// Stretch and remaining opacity at [`CRUISE`]: higher birds cast wider, fainter shade.
const SHADE_SPREAD_ALOFT: f32 = 1.9;
const SHADE_FADE_ALOFT: f32 = 0.34;

/// A standing bird's body height, so its shade sits off its feet like everything else's.
const STANDING_HEIGHT: f32 = 3.0;

/// A share of the bird's own pool, not a flat cost, since pools differ by species. It exists only
/// so birds flushed repeatedly settle to hopping; escapes fly regardless (see [`pay_for_flight`]).
const FLIGHT_SHARE: f32 = 1.0 / 40.0;

/// Never less than a point, or a small enough pool would fly for free.
fn flight_cost(energy: &Energy) -> u32 {
    ((energy.most() as f32 * FLIGHT_SHARE).round() as u32).max(1)
}

/// Share of the pool regained per second on the ground. Not `actor::vitals`' rule, which needs a
/// gait and a velocity a bird does not have.
const WING_RECOVERY: f32 = 0.01;

/// World units; less than a cell because the bird is drawn small inside its frame.
pub(crate) const BIRD_TOP: f32 = 11.0;

/// World units, for the cursor.
const BIRD_HALF: f32 = 6.0;

/// Above footprints and below stones and plants, so a shadow goes behind a stone, not over it.
const SHADE_Z: f32 = 1.2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Species {
    BlueJay,
    Cardinal,
    CedarWaxwing,
    Chickadee,
    Crow,
    HouseFinch,
    Hummingbird,
    Magpie,
    RedRobin,
    StellersJay,
    WhiteDove,
    WoodThrush,
}

/// The order picks each species' corpse cell; see [`Species::nth`].
pub const SPECIES: [Species; 12] = [
    Species::BlueJay,
    Species::Cardinal,
    Species::CedarWaxwing,
    Species::Chickadee,
    Species::Crow,
    Species::HouseFinch,
    Species::Hummingbird,
    Species::Magpie,
    Species::RedRobin,
    Species::StellersJay,
    Species::WhiteDove,
    Species::WoodThrush,
];

impl Species {
    fn rig(self) -> Rig {
        match self.alone() {
            true => *JAY,
            false => *LAID,
        }
    }

    /// Drawn from a sheet of its own rather than the shared one.
    fn alone(self) -> bool {
        self == Species::BlueJay
    }

    /// Block column and row, from where its row says it is on the sheet rather than from order: a
    /// wrong block is a cardinal that flies like a crow with no error anywhere.
    fn block(self) -> UVec2 {
        UVec2::from_array(Rig::of(self.slug()).art().origin) / BLOCK
    }

    fn cells(self) -> Cells {
        Rig::of(self.slug()).cells()
    }

    fn nth(self) -> u32 {
        SPECIES
            .iter()
            .position(|kind| *kind == self)
            .expect("every species is in SPECIES") as u32
    }

    fn dead(self) -> Cells {
        Cells {
            columns: columns(),
            first: DEAD_ROW * columns() + self.nth(),
        }
    }

    /// Pixel of the corpse frame, read off the sheet: no heuristic found every species' eye. A test
    /// holds each to a pixel the bird is drawn on.
    fn eye(self) -> UVec2 {
        let (x, y) = match self {
            Species::BlueJay => (3, 7),
            Species::Cardinal => (3, 7),
            Species::CedarWaxwing => (5, 9),
            Species::Chickadee => (3, 10),
            Species::Crow => (3, 9),
            Species::HouseFinch => (4, 9),
            Species::Hummingbird => (5, 9),
            Species::Magpie => (4, 9),
            Species::RedRobin => (3, 9),
            Species::StellersJay => (3, 8),
            Species::WhiteDove => (3, 6),
            Species::WoodThrush => (3, 7),
        };
        UVec2::new(x, y)
    }

    /// `attack` must stay zero on every species; a test enforces it.
    pub fn stats(self) -> Stats {
        sheet::of(self.slug())
    }

    /// The slug of its `docs/npcdb` row. Written out rather than derived from the name, which would
    /// mangle "Steller's Jay".
    pub fn slug(self) -> &'static str {
        match self {
            Species::BlueJay => "blue-jay",
            Species::Cardinal => "cardinal",
            Species::CedarWaxwing => "cedar-waxwing",
            Species::Chickadee => "chickadee",
            Species::Crow => "crow",
            Species::HouseFinch => "house-finch",
            Species::Hummingbird => "hummingbird",
            Species::Magpie => "magpie",
            Species::RedRobin => "red-robin",
            Species::StellersJay => "stellers-jay",
            Species::WhiteDove => "white-dove",
            Species::WoodThrush => "wood-thrush",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Species::BlueJay => "Blue Jay",
            Species::Cardinal => "Cardinal",
            Species::CedarWaxwing => "Cedar Waxwing",
            Species::Chickadee => "Chickadee",
            Species::Crow => "Crow",
            Species::HouseFinch => "House Finch",
            Species::Hummingbird => "Hummingbird",
            Species::Magpie => "Magpie",
            Species::RedRobin => "Red Robin",
            Species::StellersJay => "Steller's Jay",
            Species::WhiteDove => "White Dove",
            Species::WoodThrush => "Wood Thrush",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Doing {
    Sitting,
    Hopping,
    Flying,
    Roosting,
    Leaving,
    Flinching,
    Falling,
    Dead,
}

/// `foot` is the ground under the tree, which the bird sorts on; `lift` is the branch height.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Perch {
    foot: Vec2,
    lift: f32,
}

#[derive(Component)]
pub struct Bird {
    pub species: Species,
    doing: Doing,
    /// Pixels above its position the sprite is drawn.
    lift: f32,
    /// Steered rather than set; see [`TURN`].
    drift: Vec2,
    /// Where it is in its wingbeat, in `0.0..1.0`.
    beat: f32,
    /// Taken when the blow lands, since the attacker may have moved by the time the flinch ends.
    shoved: Vec2,
    /// Energy recovered but not yet banked: pools are whole and per-frame recovery is under a point.
    rested: f32,
    /// The branch this flight is for; `None` lands on the grass.
    bound: Option<Perch>,
    /// Kept while it stands still, so it does not snap back to one side.
    facing: Facing,
}

impl Bird {
    /// `None` while leaving: it is about to despawn, and a readout following it would vanish
    /// mid-sentence.
    pub fn quarry(&self) -> Option<Quarry> {
        (self.doing != Doing::Leaving).then(|| Quarry {
            top: BIRD_TOP + self.lift,
            wide: BIRD_HALF,
            name: self.species.name(),
        })
    }

    /// Only once it is down: a falling bird is dead but must not be collectable in mid-air.
    pub fn corpse(&self) -> bool {
        self.doing == Doing::Dead
    }

    fn sitting(species: Species) -> Self {
        Bird {
            species,
            doing: Doing::Sitting,
            lift: 0.0,
            drift: Vec2::ZERO,
            beat: 0.0,
            shoved: Vec2::ZERO,
            rested: 0.0,
            bound: None,
            facing: Facing::Left,
        }
    }

    fn drawn(&self, motion: Motion) -> Clip {
        match (self.species.alone(), motion) {
            (true, _) => JAY.clip(motion, self.facing),
            (false, Motion::Fly) => *FLIGHT,
            (false, Motion::Hurt) => *HIT,
            (false, Motion::Sit) => *SIT,
            (false, _) => *WALK,
        }
    }

    /// The jay grows as it climbs; see [`JAY_NEARER`].
    fn size(&self) -> f32 {
        match self.species.alone() {
            true => JAY_SIZE * (1.0 + JAY_NEARER * self.lift / CRUISE),
            false => 1.0,
        }
    }
}

/// The species cut from the shared sheet.
fn shared() -> impl Iterator<Item = Species> {
    SPECIES.into_iter().filter(|species| !species.alone())
}

/// Per-chunk parent, so a chunk leaving range is one despawn.
#[derive(Component, Default)]
struct Flocked;

impl Scatter for Flocked {
    const RADIUS: i32 = BIRD_RADIUS;
}

/// Shared handles, so every bird batches into one draw call.
#[derive(Resource)]
#[cfg_attr(test, derive(Default))]
pub struct Flock {
    image: Handle<Image>,
    layout: Handle<TextureAtlasLayout>,
    jay: Handle<Image>,
    jay_layout: Handle<TextureAtlasLayout>,
    shade: Handle<Image>,
    /// False if the sheet could not be read. An atlas index with nothing behind it does not draw
    /// nothing, so the dead only shift onto corpse cells when this is true.
    marked: bool,
}

/// Held until [`mark_the_dead`] has it; images load on their own thread, so this is the note that
/// the work is still pending.
#[derive(Resource)]
struct RawBirds(Handle<Image>);

/// A message so that `scenery::spoils` decides what a bird is worth, and so a server can confirm
/// the pickup later.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Collected {
    pub species: Species,
    #[allow(dead_code, reason = "for an inventory; nothing carries a bird yet")]
    pub at: Vec2,
    /// The tile the world generated it on, which is the only name it has:
    /// `at` is where it was caught and says nothing about which bird it was.
    #[cfg_attr(not(feature = "net"), allow(dead_code, reason = "offline nobody asks"))]
    pub born: IVec2,
}

/// A sibling of the bird rather than a child: the bird's transform carries its height, and the
/// shade must stay on the ground.
#[derive(Component)]
struct Shade {
    of: Entity,
}

pub struct BirdPlugin;

impl Plugin for BirdPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Spread<Flocked>>()
            .add_message::<Collected>()
            .add_systems(Startup, load_sheet)
            .add_systems(Update, mark_the_dead.run_if(resource_exists::<RawBirds>))
            .add_systems(
                Update,
                (flinch, startle, roam, perish, catch_breath)
                    .chain()
                    .in_set(GameSet::Movement)
                    .run_if(not(resource_exists::<crate::net::Online>))
                    .run_if(not(crate::museum::open)),
            )
            .add_systems(
                Update,
                (draw.run_if(resource_exists::<Flock>), cast_shade)
                    .chain()
                    .in_set(GameSet::Present),
            )
            // After the focus it reads, so the key takes what is under the cursor this frame.
            .add_systems(
                Update,
                collect.after(choose_focus).in_set(GameSet::Simulate),
            )
            .add_systems(
                Update,
                (stream_birds.run_if(resource_exists::<Flock>), depart)
                    .in_set(GameSet::Streaming)
                    .run_if(not(resource_exists::<crate::net::Online>))
                    .run_if(not(crate::museum::open)),
            )
            // The other half of the pair above: what the flight decides alone,
            // the wire decides online.
            .add_systems(
                Update,
                super::follow_server::<Bird>
                    .in_set(GameSet::Movement)
                    .run_if(resource_exists::<crate::net::Online>),
            );

        // A bird strikes nobody; this is for the flinch the server's blows
        // draw, which `flinch` draws alone.
        #[cfg(feature = "net")]
        app.add_systems(
            Update,
            crate::actor::afoot::follow_strikes::<Bird>
                .in_set(GameSet::Movement)
                .after(super::follow_server::<Bird>)
                .run_if(resource_exists::<crate::net::Online>),
        );
    }
}

fn load_sheet(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(RawBirds(assets.load(LAID.sheet())));
}

/// Runs until the sheet has loaded or failed; removing [`RawBirds`] stops it. An unreadable sheet
/// is used as it came, with [`Flock::marked`] false.
fn mark_the_dead(
    mut commands: Commands,
    assets: Res<AssetServer>,
    raw: Res<RawBirds>,
    mut images: ResMut<Assets<Image>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
) {
    let (image, marked) = match images.get(&raw.0) {
        Some(sheet) => match crossed_out(sheet) {
            Some(built) => {
                let image = images.add(built);
                crate::dev::reload::remade(
                    &mut commands,
                    std::slice::from_ref(&raw.0),
                    &image,
                    |sheets| crossed_out(sheets[0]),
                );
                (image, true)
            }
            None => {
                warn!("the bird sheet is not the shape this expects; the dead go unmarked");
                (raw.0.clone(), false)
            }
        },
        // The art is not in the repository (`assets/.gitignore`), so this is an ordinary state.
        None if assets.load_state(&raw.0).is_failed() => (raw.0.clone(), false),
        None => return,
    };

    commands.insert_resource(Flock {
        image,
        layout: layouts.add(LAID.grid()),
        jay: assets.load(JAY.sheet()),
        jay_layout: layouts.add(JAY.grid()),
        shade: images.add(shade_art()),
        marked,
    });
    commands.remove_resource::<RawBirds>();
}

/// `None` unless the image is the 8-bit rgba grid this expects. Copied into new cells rather than
/// drawn over in place, or every sitting bird would get a crossed eye.
fn crossed_out(sheet: &Image) -> Option<Image> {
    let width = sheet.width();
    let height = sheet.height();
    if width != columns() * FRAME.x || height != rows() * FRAME.y {
        return None;
    }
    let source = sheet.data.as_ref()?;
    if source.len() != (width * height * 4) as usize {
        return None;
    }

    let mut data = source.clone();
    let at = |pixel: UVec2| ((pixel.y * width + pixel.x) * 4) as usize;

    for species in shared() {
        let from = (species.block() * BLOCK + *CORPSE) * *FRAME;
        let onto = UVec2::new(species.nth(), DEAD_ROW) * *FRAME;
        for y in 0..FRAME.y {
            for x in 0..FRAME.x {
                let step = UVec2::new(x, y);
                let (read, write) = (at(from + step), at(onto + step));
                data.copy_within(read..read + 4, write);
            }
        }

        // Transparent pixels are skipped, or an eye near the silhouette's edge averages against empty
        // canvas and reads pale.
        let eye = (onto + species.eye()).as_ivec2();
        let mut lit = 0.0;
        let mut counted = 0.0;
        for step in X_ARMS {
            let Some(pixel) = inside(eye + step, onto) else {
                continue;
            };
            let read = at(pixel);
            if data[read + 3] < 128 {
                continue;
            }
            lit += brightness([data[read], data[read + 1], data[read + 2]]);
            counted += 1.0;
        }
        let pale = counted > 0.0 && lit / counted >= X_CONTRAST;
        let ink = match pale {
            true => X_DARK,
            false => X_LIGHT,
        };

        for step in X_ARMS {
            let Some(pixel) = inside(eye + step, onto) else {
                continue;
            };
            let write = at(pixel);
            data[write..write + 4].copy_from_slice(&ink);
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

/// Keeps the cross inside its cell, so it cannot mark the neighbouring bird.
fn inside(pixel: IVec2, cell: UVec2) -> Option<UVec2> {
    let within = pixel - cell.as_ivec2();
    let room = FRAME.as_ivec2();
    (within.cmpge(IVec2::ZERO).all() && within.cmplt(room).all()).then(|| pixel.as_uvec2())
}

/// Unweighted, 0 to 1: a luma weighting calls the blue jay and the cardinal dark, and they are not.
fn brightness(colour: [u8; 3]) -> f32 {
    colour.iter().map(|channel| *channel as f32).sum::<f32>() / (3.0 * 255.0)
}

/// Squared falloff, since a linear one reads as a spotlight. Drawn at ground size and stretched up
/// from there, so a sitting bird is not on a blur.
fn shade_art() -> Image {
    let radius = Vec2::new(SHADE_SPREAD, SHADE_SPREAD * GROUND_SQUASH);
    // A clear pixel of margin, so the rim is not cut off square.
    let width = (radius.x * 2.0).ceil() as u32 + 2;
    let height = (radius.y * 2.0).ceil() as u32 + 2;
    let middle = Vec2::new(width as f32, height as f32) / 2.0;

    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let away = ((at - middle) / radius).length();
            let depth = (1.0 - away * away).clamp(0.0, 1.0) * SHADE_ALPHA;
            data.extend_from_slice(&[0, 0, 0, depth as u8]);
        }
    }

    Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// A pure function of the tile, so server and client agree on spawns without sending them; roaming
/// afterwards is the client's own. Never on water.
pub fn bird_at(tile: IVec2) -> Option<Species> {
    let roll = rareicon_world::fauna::bird_at(tile)?;
    Some(SPECIES[roll as usize % SPECIES.len()])
}

fn stands_at(tile: IVec2) -> Vec2 {
    let middle = tile.as_vec2() * TILE_SIZE as f32 + Vec2::splat(TILE_SIZE as f32 / 2.0);
    let roll = hash(tile + IVec2::new(1721, 8543));
    let off = Vec2::new(
        (roll % 1000) as f32 / 1000.0 - 0.5,
        ((roll / 1000) % 1000) as f32 / 1000.0 - 0.5,
    );
    middle + off * 2.0 * JITTER
}

fn birds_in(coord: ChunkCoord, gone: &Gone) -> Vec<(Species, Vec2)> {
    let origin = coord.origin_tile();
    (0..CHUNK_TILES as i32)
        .flat_map(|row| (0..CHUNK_TILES as i32).map(move |column| IVec2::new(column, row)))
        .map(|offset| origin + offset)
        .filter(|tile| !gone.0.contains(tile))
        .filter_map(|tile| bird_at(tile).map(|species| (species, stands_at(tile))))
        .collect()
}

fn stream_birds(
    mut commands: Commands,
    gone: Res<Gone>,
    flock: Res<Flock>,
    mut spread: ResMut<Spread<Flocked>>,
    player: Query<&Transform, With<Player>>,
) {
    let Some(centre) = centred_on(&player) else {
        return;
    };

    spread.around(&mut commands, centre, |commands, coord, parent| {
        // One at a time rather than batched: each shade names its bird, and a batch hands back no
        // entities.
        for (species, at) in birds_in(coord, &gone) {
            spawn(commands, &flock, parent, species, at, world_to_tile(at));
        }
    });
}

/// One bird, under `parent`.
///
/// Split out of the streamer for `net::beasts`, which is handed a body by
/// replication and has no chunk to hang it from. One definition rather than
/// two, or the bird somebody else sees is not the one you do.
/// Below this a bird is not travelling, and the drawn side is kept rather than
/// flipped on float noise.
const STIRRING: f32 = 1.0;

/// What a bird makes of the motion the server sent it.
///
/// Flinching, falling, being dead and leaving are left alone, the same way the
/// slime leaves its own: they say what happened to a bird rather than where it
/// is going, and a departure is already climbing under its own power.
impl Afoot for Bird {
    fn slain(&mut self, playing: &mut Playing, delta: f32) {
        match self.doing {
            // No decay timer: it lies there until its chunk unloads or it is picked up.
            Doing::Dead => {}

            Doing::Falling => {
                self.lift = (self.lift - FALL * delta).max(0.0);
                if self.lift <= 0.0 {
                    self.doing = Doing::Dead;
                }
            }

            Doing::Flinching if !playing.done() => {}
            Doing::Flinching => self.doing = Doing::Dead,

            _ => {
                self.drift = Vec2::ZERO;
                self.doing = match self.lift > 0.0 {
                    true => Doing::Falling,
                    false => Doing::Flinching,
                };
                playing.restart(self.drawn(Motion::Hurt));
            }
        }
    }

    fn afoot(&mut self, going: Vec2, delta: f32) {
        let travelling = going.length_squared() > STIRRING * STIRRING;
        if travelling {
            self.drift = going;
        }

        if matches!(
            self.doing,
            Doing::Flinching | Doing::Falling | Doing::Dead | Doing::Leaving
        ) {
            return;
        }

        self.beat = (self.beat + delta / *BEAT).fract();
        let want = match travelling {
            true => CRUISE,
            false => 0.0,
        };
        self.lift = step_toward(self.lift, want, CLIMB * delta);
        self.doing = match travelling || self.lift > 0.0 {
            true => Doing::Flying,
            false => Doing::Sitting,
        };
    }

    /// `draw` owns this one: a bird's cell is picked from its wingbeat and its
    /// height as much as from what it is doing, and it runs whoever is flying
    /// the bird.
    fn clip(&self) -> Option<Clip> {
        None
    }

    fn hurt(&mut self, playing: &mut Playing) {
        self.doing = Doing::Flinching;
        playing.restart(self.drawn(Motion::Hurt));
    }

    /// Alone the flinch ends in a flight away from the blow; online where it
    /// goes is the server's, so it only stops flinching and [`Afoot::afoot`]
    /// says whether it is up.
    fn settle(&mut self, playing: &Playing) {
        if self.doing == Doing::Flinching && playing.done() {
            self.doing = Doing::Sitting;
        }
    }
}

pub fn spawn(
    commands: &mut Commands,
    flock: &Flock,
    parent: Entity,
    species: Species,
    at: Vec2,
    born: IVec2,
) {
    {
        {
            // Staggered, so a chunk full of birds does not hop in unison.
            let mut roaming = Roaming::new(at, SIT_SHORTEST);
            // Only online is it put down somewhere other than where it grew,
            // and reseeding alone would change every offline bird's rolls.
            if roaming.born() != born {
                roaming = roaming.born_on(born);
            }
            let wait = sit_for(&mut roaming);
            roaming.next = Timer::from_seconds(wait, TimerMode::Once);

            let bird = commands
                .spawn((
                    ChildOf(parent),
                    Bird::sitting(species),
                    roaming,
                    rareicon_world::sheet::NpcId::of(species.slug()).bundle(),
                    body(flock, species, at),
                ))
                .id();
            commands.spawn((ChildOf(parent), shade(flock, bird, at)));
        }
    }
}

/// The shade of the bird [`body`] at `at`, a sibling: see [`Shade`].
pub(crate) fn shade(flock: &Flock, bird: Entity, at: Vec2) -> impl Bundle {
    (
        Shade { of: bird },
        Sprite::from_image(flock.shade.clone()),
        Transform::from_translation(at.extend(SHADE_Z)),
    )
}

/// What is seen of a bird sat on the grass, without what it does: the museum
/// stands this on a plinth.
pub(crate) fn body(flock: &Flock, species: Species, at: Vec2) -> impl Bundle {
    let cells = species.cells();
    let (image, layout) = match species.alone() {
        true => (flock.jay.clone(), flock.jay_layout.clone()),
        false => (flock.image.clone(), flock.layout.clone()),
    };
    let sitting = Bird::sitting(species);
    let sit = sitting.drawn(Motion::Sit);
    (
        Playing::new(sit, cells),
        Sprite {
            image,
            texture_atlas: Some(TextureAtlas {
                layout,
                index: (cells.first + sit.row * cells.columns) as usize,
            }),
            ..default()
        },
        // The position is the ground it stands on; the art stands on its cell's bottom row.
        species.rig().foot(),
        Transform::from_translation(at.extend(sort_z_at(at.y)))
            .with_scale(Vec3::splat(sitting.size())),
        // The same lighting rule as the characters, rather than a second one to keep in step.
        (Caster, Lit::default()),
    )
}

fn sit_for(roaming: &mut Roaming) -> f32 {
    SIT_SHORTEST + roaming.roll() * (SIT_LONGEST - SIT_SHORTEST)
}

/// Off [`Struck`] rather than [`Hurt`]: a blow the guard turned aside should not make it flinch.
fn flinch(
    mut landed: MessageReader<Struck>,
    at: Query<&GlobalTransform>,
    mut birds: Query<(&mut Bird, &Roaming, &mut Playing), Without<Dead>>,
) {
    for blow in landed.read() {
        let Ok((mut bird, roaming, mut playing)) = birds.get_mut(blow.who) else {
            continue;
        };

        // Away from the attacker if it is known and still here, else along its current heading.
        bird.shoved = blow
            .from
            .and_then(|attacker| at.get(attacker).ok())
            .map(|attacker| (roaming.at - attacker.translation().truncate()).normalize_or(Vec2::Y))
            .unwrap_or_else(|| roaming.heading().normalize_or(Vec2::Y));
        bird.doing = Doing::Flinching;
        playing.restart(bird.drawn(Motion::Hurt));
    }
}

/// Ground birds only: re-aiming a flying bird every frame it is near the player makes it orbit
/// them.
fn startle(
    // Anyone on our side, not only the driven character.
    ours: crate::actor::party::Standing,
    trees: Query<(&Rooted, &Transform)>,
    mut birds: Query<(&mut Bird, &mut Roaming, &mut Energy), Without<Dead>>,
) {
    for (mut bird, mut roaming, mut energy) in &mut birds {
        if airborne(&bird) || bird.doing == Doing::Flinching {
            continue;
        }
        let Some((_, player)) = crate::actor::party::nearest(roaming.at, &ours) else {
            continue;
        };
        if roaming.at.distance(player) > STARTLE {
            continue;
        }
        let from = roaming.at;
        let away = (from - player).normalize_or(Vec2::Y);
        // Escapes fly whatever the pool says; see [`pay_for_flight`].
        pay_for_flight(&mut energy);
        match roaming.roll() < LEAVE_URGE {
            true => leave(&mut bird, &mut roaming, from, away),
            false => take_off(&mut bird, &mut roaming, from, Some(away), Some(&trees)),
        }
    }
}

fn airborne(bird: &Bird) -> bool {
    matches!(bird.doing, Doing::Flying | Doing::Leaving)
}

/// Always charges; the answer only gates flights a bird chose. Escapes fly regardless, and a bird
/// that cannot afford a chosen flight hops instead.
fn pay_for_flight(energy: &mut Energy) -> bool {
    let cost = flight_cost(energy);
    let afford = energy.now() >= cost;
    energy.take(cost);
    afford
}

/// Ground only, or a flight would never actually cost anything.
fn catch_breath(time: Res<Time>, mut birds: Query<(&mut Bird, &mut Energy), Without<Dead>>) {
    let delta = time.delta_secs();
    for (mut bird, mut energy) in &mut birds {
        if airborne(&bird) || energy.now() == energy.most() {
            bird.rested = 0.0;
            continue;
        }
        bird.rested += WING_RECOVERY * energy.most() as f32 * delta;
        let whole = bird.rested.floor();
        bird.rested -= whole;
        if whole >= 1.0 {
            energy.restore(whole as u32);
        }
    }
}

/// The open ground is picked first and a tree near it second, so a startled bird never turns back
/// towards the threat to reach a tree.
fn take_off(
    bird: &mut Bird,
    roaming: &mut Roaming,
    from: Vec2,
    toward: Option<Vec2>,
    trees: Option<&Query<(&Rooted, &Transform)>>,
) {
    let open = roaming.somewhere(from, FLEE_REACH, toward);
    let slant = roaming.roll();
    // Flight crosses rock freely; only the landing has to be ground a bird can stand on.
    let open = crate::actor::solid::nearest_standing(aslant(from, open, slant, toward));
    let perch = trees.and_then(|trees| perch_near(open, roaming, trees));
    let goal = perch.map_or(open, |perch| perch.foot);

    bird.doing = Doing::Flying;
    bird.bound = perch;
    // Launched along the push, not at the goal; it comes round onto its heading in the air.
    let away = toward
        .or_else(|| (goal - from).try_normalize())
        .unwrap_or(Vec2::Y);
    bird.drift = away * LAUNCH_SPEED;
    roaming.goal = Some(goal);
}

/// The goal is past despawn range, so the flight never arrives.
fn leave(bird: &mut Bird, roaming: &mut Roaming, from: Vec2, away: Vec2) {
    bird.doing = Doing::Leaving;
    bird.bound = None;
    bird.drift = away * LAUNCH_SPEED;
    let gone = from + away * LEAVE_RANGE * 2.0;
    roaming.goal = Some(aslant(from, gone, roaming.roll(), None));
}

/// The goal pulled onto a diagonal, keeping its distance from `from`.
///
/// A flight straight up the screen or straight along it reads as a sprite sliding rather than a bird
/// crossing the field -- the art is drawn facing left and the bank is all that sells the motion. The
/// pull is to the nearest diagonal that is not back past whatever it is fleeing, with enough wobble
/// left that a flock does not leave on rails.
fn aslant(from: Vec2, goal: Vec2, roll: f32, toward: Option<Vec2>) -> Vec2 {
    let away = goal - from;
    let Ok(heading) = Dir2::new(away) else {
        return goal;
    };
    let flee = toward.and_then(|want| Dir2::new(want).ok());
    let allowed = |turn: f32| match flee {
        Some(flee) => Vec2::from_angle(turn).dot(*flee) >= 0.0,
        None => true,
    };

    let Some(slant) = SLANTS
        .into_iter()
        .filter(|slant| allowed(*slant))
        .min_by(|a, b| {
            let off = |turn: &f32| Vec2::from_angle(*turn).angle_to(*heading).abs();
            off(a).total_cmp(&off(b))
        })
    else {
        return goal;
    };

    // Dropped rather than clamped where it would cross back: a wobble that has to be trimmed to the
    // edge of the flee half puts every such bird on the same heading, which is what the pull is for.
    let turn = slant + (roll - 0.5) * 2.0 * SLANT_WOBBLE;
    let turn = if allowed(turn) { turn } else { slant };
    from + Vec2::from_angle(turn) * away.length()
}

fn gone(at: Vec2, player: Vec2) -> bool {
    at.distance(player) > LEAVE_RANGE
}

/// The nearest tree and a random branch: scoring every limb is not worth it for an 8-pixel bird.
fn perch_near(
    open: Vec2,
    roaming: &mut Roaming,
    trees: &Query<(&Rooted, &Transform)>,
) -> Option<Perch> {
    let (tree, at) = trees
        .iter()
        .map(|(tree, at)| (tree, at.translation.truncate()))
        .filter(|(_, at)| at.distance(open) <= PERCH_HUNT)
        // Nothing to land on is the same as no tree: a seedling is a stick, and
        // taking the nearest regardless would keep a bird on the ground beside
        // one while a full tree stood behind it.
        .filter(|(tree, _)| !perches(tree.drawing).is_empty())
        .min_by(|(_, one), (_, other)| {
            one.distance_squared(open)
                .total_cmp(&other.distance_squared(open))
        })?;

    let branches = perches(tree.drawing);
    let pick = (roaming.roll() * branches.len() as f32) as usize;
    let branch = branches[pick.min(branches.len() - 1)];

    Some(Perch {
        foot: at + Vec2::new(branch.x, 0.0),
        lift: branch.y,
    })
}

fn roam(
    time: Res<Time>,
    clock: Res<crate::world::clock::Clock>,
    trees: Query<(&Rooted, &Transform)>,
    mut shakes: MessageWriter<crate::scenery::drift::Shaken>,
    mut birds: Query<(&mut Bird, &mut Roaming, &Playing, &mut Energy), Without<Dead>>,
) {
    let delta = time.delta_secs();
    // One clock for the frame's shakes, as `drift::shed` keeps one for its rolls; the foot keeps
    // two birds leaving two trees on the same frame from drawing the same three leaves.
    let tick = (time.elapsed_secs() * 1000.0) as i32;

    for (mut bird, mut roaming, playing, mut energy) in &mut birds {
        match bird.doing {
            Doing::Sitting => {
                if !roaming.next.tick(time.delta()).is_finished() {
                    continue;
                }
                let restless = roaming.roll() < FLY_URGE && pay_for_flight(&mut energy);
                let home = roaming.home;
                if restless {
                    take_off(&mut bird, &mut roaming, home, None, Some(&trees));
                    if bird.bound.is_some() {
                        continue;
                    }
                }
                roaming.goal = Some(roaming.somewhere_afoot(home, HOP_REACH, None));
                bird.doing = Doing::Hopping;
            }

            Doing::Hopping => {
                if roaming.step(HOP_SPEED, delta, clock.0) {
                    settle(&mut bird, &mut roaming, Doing::Sitting);
                }
            }

            Doing::Roosting => {
                if !roaming.next.tick(time.delta()).is_finished() {
                    continue;
                }
                // Down to the grass, never tree to tree, so birds are seen on the ground. Or it leaves.
                let from = roaming.at;
                // Charged but not gated: flying is its only way down.
                pay_for_flight(&mut energy);
                shakes.write(crate::scenery::drift::Shaken {
                    foot: from,
                    seed: tick.wrapping_add(from.x as i32),
                });
                match roaming.roll() < LEAVE_URGE {
                    true => {
                        let away = Vec2::from_angle(roaming.roll() * std::f32::consts::TAU);
                        leave(&mut bird, &mut roaming, from, away);
                    }
                    false => take_off(&mut bird, &mut roaming, from, None, None),
                }
            }

            Doing::Flying => {
                if let Some(down) = fly(&mut bird, &mut roaming, delta) {
                    settle(&mut bird, &mut roaming, down);
                    // Only into a crown: landing in the grass shakes nothing.
                    if down == Doing::Roosting {
                        let foot = roaming.at;
                        shakes.write(crate::scenery::drift::Shaken {
                            foot,
                            seed: tick.wrapping_add(foot.y as i32),
                        });
                    }
                }
            }

            Doing::Flinching => {
                if playing.done() {
                    let from = roaming.at;
                    let shoved = bird.shoved;
                    pay_for_flight(&mut energy);
                    take_off(&mut bird, &mut roaming, from, Some(shoved), None);
                }
            }

            // Never asked whether it arrived: `depart` despawns it long before.
            Doing::Leaving => {
                fly(&mut bird, &mut roaming, delta);
            }

            // Unreachable, since this query skips the dead. Written out so a new state is a compile error
            // rather than a silent no-op.
            Doing::Falling | Doing::Dead => {}
        }
    }
}

/// Returns the next state once it is down. The goal is cleared on arrival, which is what starts
/// the final descent.
fn fly(bird: &mut Bird, roaming: &mut Roaming, delta: f32) -> Option<Doing> {
    // Runs the whole flight, so the bob never restarts mid-air.
    bird.beat = (bird.beat + delta / *BEAT).fract();

    let resting = bird.bound.map_or(0.0, |perch| perch.lift);
    let left = roaming.goal.map_or(0.0, |goal| roaming.at.distance(goal));
    let arrived = match roaming.goal {
        None => true,
        Some(goal) => steer(bird, roaming, goal, delta),
    };

    // Height follows the distance left, so it glides down over [`APPROACH`]. A branch above cruising
    // height is cruised at, never dived under and climbed to.
    let ceiling = match bird.doing {
        Doing::Leaving => DEPARTURE_LIFT,
        _ => CRUISE.max(resting),
    };
    let want = resting + (ceiling - resting) * (left / APPROACH).clamp(0.0, 1.0);
    // Over the glide, not folded into the ceiling: a descent toward ground beside a wall must still
    // clear the wall it passes over on the way in.
    let want = want.max(clears_rock(roaming.at, bird.drift, left));
    bird.lift = step_toward(bird.lift, want, CLIMB * delta);

    if !arrived || bird.lift != resting {
        return None;
    }
    bird.drift = Vec2::ZERO;
    Some(match bird.bound.take() {
        None => Doing::Sitting,
        Some(_) => Doing::Roosting,
    })
}

/// Drawn height that clears the tallest wall under the bird or just ahead of it, and zero over open
/// ground.
///
/// There is no third axis: a fall is spent on the map rather than on a screen offset, so a wall is
/// art that a bird cruising at [`CRUISE`] would cross at the height of its foot. The lift is faked
/// up to the wall's own top instead, which is the whole of what flying over a cliff means here.
///
/// The look ahead is capped by the distance left so a bird landing near a cliff is not held in the
/// air by rock it is never going to reach.
fn clears_rock(at: Vec2, drift: Vec2, left: f32) -> f32 {
    let Some(heading) = drift.try_normalize() else {
        return wall_top(at);
    };
    let look = CLEARANCE_LOOK.min(left);
    let ahead = at + heading * look;
    let steps = (look / TILE_SIZE as f32).ceil().max(1.0) as i32;
    (0..=steps)
        .map(|step| at.lerp(ahead, step as f32 / steps as f32))
        .map(wall_top)
        .fold(0.0, f32::max)
}

/// Drawn height of the top of the wall this point stands in, or zero off a face.
fn wall_top(at: Vec2) -> f32 {
    crate::world::terrain::face_at(world_to_tile(at))
        // `below` is rows between this tile and the lip above it, so the lip is one more row up.
        .map_or(0.0, |face| {
            (face.below + 1) as f32 * TILE_SIZE as f32 + CLEARANCE
        })
}

/// Returns whether it arrived.
fn steer(bird: &mut Bird, roaming: &mut Roaming, goal: Vec2, delta: f32) -> bool {
    let left = goal - roaming.at;
    let reach = bird.drift.length() * delta;
    if left.length() <= TOUCHDOWN.max(reach) {
        roaming.at = goal;
        roaming.goal = None;
        return true;
    }

    let want = left.normalize();
    let heading = bird.drift.try_normalize().unwrap_or(want);
    // Clamped, so a full reversal becomes an arc over several frames.
    let turn = heading.angle_to(want).clamp(-TURN * delta, TURN * delta);
    let on_course = heading.dot(want);
    let heading = Vec2::from_angle(heading.to_angle() + turn);

    let speed = step_toward(
        bird.drift.length(),
        cruise_at(left.length(), on_course),
        WING * delta,
    );
    bird.drift = heading * speed;
    roaming.at += bird.drift * delta;
    false
}

/// `on_course` is 1 heading straight at the goal and -1 straight away. Slows on the approach and
/// into turns, since turn radius is speed over [`TURN`].
fn cruise_at(left: f32, on_course: f32) -> f32 {
    let along = (left / APPROACH).clamp(0.0, 1.0);
    let cruise = LANDING_SPEED + (FLIGHT_SPEED - LANDING_SPEED) * along;
    cruise * (TIGHTEN + (1.0 - TIGHTEN) * (0.5 + 0.5 * on_course))
}

/// Zero off the wing, and fades over the approach so a landing does not bounce.
fn bob_of(bird: &Bird, roaming: &Roaming) -> f32 {
    if !airborne(bird) {
        return 0.0;
    }
    let left = roaming.goal.map_or(0.0, |goal| roaming.at.distance(goal));
    let fading = (left / APPROACH).clamp(0.0, 1.0);
    // Whole pixels: see [`BOB`].
    ((bird.beat * std::f32::consts::TAU).sin() * BOB * fading).round()
}

fn settle(bird: &mut Bird, roaming: &mut Roaming, doing: Doing) {
    roaming.home = roaming.at;
    bird.doing = doing;
    let wait = match doing {
        Doing::Roosting => ROOST_SHORTEST + roaming.roll() * (ROOST_LONGEST - ROOST_SHORTEST),
        _ => sit_for(roaming),
    };
    roaming.next = Timer::from_seconds(wait, TimerMode::Once);
}

/// Starts the knock here because the killing blow never reaches [`flinch`]: `vitals::strike` marks
/// the body [`Dead`] alongside the [`Struck`], and [`flinch`] skips the dead.
fn perish(time: Res<Time>, mut birds: Query<(&mut Bird, &mut Roaming, &mut Playing), With<Dead>>) {
    let delta = time.delta_secs();

    for (mut bird, mut roaming, mut playing) in &mut birds {
        // Drop any goal, or a corpse is one blow away from finishing its walk.
        roaming.goal = None;
        bird.slain(&mut playing, delta);
    }
}

/// What `doing` is drawn with, whichever cell its clip is shifted to.
fn motion_of(doing: Doing) -> Motion {
    match doing {
        Doing::Sitting | Doing::Roosting => Motion::Sit,
        Doing::Hopping => Motion::Walk,
        Doing::Flying | Doing::Leaving => Motion::Fly,
        Doing::Flinching | Doing::Falling | Doing::Dead => Motion::Hurt,
    }
}

fn draw(
    flock: Res<Flock>,
    online: Option<Res<crate::net::Online>>,
    mut birds: Query<(
        &mut Bird,
        &Roaming,
        &mut Playing,
        &mut Sprite,
        &mut Transform,
    )>,
) {
    let online = online.is_some();
    for (mut bird, roaming, mut playing, mut sprite, mut transform) in &mut birds {
        let motion = motion_of(bird.doing);
        let before = bird.drawn(motion);

        // A flying bird faces its drift, not its goal, so a banking bird faces the way it travels.
        let heading = match bird.doing {
            Doing::Flying | Doing::Leaving => bird.drift,
            _ => roaming.heading(),
        };
        if let Some(facing) = facing_of(bird.species, heading)
            && bird.facing != facing
        {
            bird.facing = facing;
        }

        match bird.doing {
            // Shifted rather than played: the corpse cell is outside the species' block.
            Doing::Dead if flock.marked && !bird.species.alone() => {
                playing.shift(bird.species.dead());
                playing.hold(DEAD);
            }
            // An unstamped sheet, or still falling: hold the last frame of the knock.
            Doing::Dead | Doing::Falling => playing.hold(bird.drawn(Motion::Hurt)),
            // A turn keeps its place in the clip, or a circling jay restarts its wingbeat at every
            // quarter.
            _ if playing.clip() == before => {
                let at = playing.frame();
                playing.enter(bird.drawn(motion), at);
            }
            _ => playing.play(bird.drawn(motion)),
        }

        let flip = bird.species.rig().flip(motion, bird.facing);
        if sprite.flip_x != flip {
            sprite.flip_x = flip;
        }

        let height = bird.lift + bob_of(&bird, roaming);
        // The turn follows the flip, so both facings end face down rather than one rolling backward.
        let rotation = match bird.doing == Doing::Dead {
            true => Quat::from_rotation_z(match sprite.flip_x {
                true => -TIP,
                false => TIP,
            }),
            false => Quat::IDENTITY,
        };
        // Unchanged is left unwritten, so a sitting bird is skipped by transform propagation.
        transform.set_if_neq(Transform {
            translation: (roaming.at + Vec2::new(0.0, height))
                .extend(super::art_z(online, depth(&bird, roaming))),
            rotation,
            scale: Vec3::splat(bird.size()),
        });
    }
}

/// `None` keeps the way it last faced. Only the jay has a north and a south to turn to.
fn facing_of(species: Species, heading: Vec2) -> Option<Facing> {
    if species.alone() && heading.y.abs() > heading.x.abs() {
        return Some(match heading.y > 0.0 {
            true => Facing::Back,
            false => Facing::Front,
        });
    }
    (heading.x != 0.0).then_some(match heading.x < 0.0 {
        true => Facing::Left,
        false => Facing::Right,
    })
}

/// Airborne birds draw above everything short of the overlays; a roosting one sorts just in front
/// of its tree.
fn depth(bird: &Bird, roaming: &Roaming) -> f32 {
    match bird.doing {
        Doing::Roosting => sort_z_at(roaming.at.y - PERCH_FORWARD),
        _ => match bird.lift > 0.0 {
            true => OVERLAY_Z - 1.0,
            false => sort_z_at(roaming.at.y),
        },
    }
}

/// Despawned one at a time, unlike the rest: a departing bird's chunk is still loaded under the
/// player.
fn depart(
    mut commands: Commands,
    ours: crate::actor::party::Standing,
    birds: Query<(Entity, &Bird, &Roaming)>,
    shades: Query<(Entity, &Shade)>,
) {
    for (entity, bird, roaming) in &birds {
        if bird.doing != Doing::Leaving {
            continue;
        }
        let Some((_, player)) = crate::actor::party::nearest(roaming.at, &ours) else {
            continue;
        };
        if !gone(roaming.at, player) {
            continue;
        }
        for (shade, of) in &shades {
            if of.of == entity {
                commands.entity(shade).despawn();
            }
        }
        commands.entity(entity).despawn();
    }
}

/// Deliberately not `harvest::pick`: a flower is recorded so it cannot regrow, a corpse is simply
/// gone. Both cannot fire on one press, since `What::takeable` answers nothing for a carcass.
fn collect(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    bound: Res<Bindings>,
    mut focus: ResMut<Focus>,
    mut taken: MessageWriter<Collected>,
    mut gone: ResMut<Gone>,
    birds: Query<(&Bird, &Roaming)>,
    shades: Query<(Entity, &Shade)>,
) {
    if !bound.just_pressed(Action::Work, &keys) {
        return;
    }
    let Some(found) = focus.0 else {
        return;
    };
    // Pointing at a bird across the field is allowed; picking it up is not.
    if !found.in_reach || !matches!(found.what, What::Carcass(_)) {
        return;
    }
    // The focus may be a frame old, and the entity may have gone with its chunk.
    let Ok((bird, roaming)) = birds.get(found.entity) else {
        return;
    };
    focus.0 = None;

    // Recorded before the despawn, or the chunk streaming straight back in
    // puts the bird back where it was born.
    gone.0.insert(roaming.born());
    taken.write(Collected {
        species: bird.species,
        at: roaming.at,
        born: roaming.born(),
    });
    // The shade is a sibling, not a child, so it goes separately.
    for (shade, of) in &shades {
        if of.of == found.entity {
            commands.entity(shade).despawn();
        }
    }
    commands.entity(found.entity).despawn();
}

/// Offset, spread and fade all follow the bird's height; direction and strength come from
/// [`Lit`].
fn cast_shade(
    birds: Query<(Option<&Bird>, Option<&Roaming>, &Transform, &Lit), Without<Shade>>,
    mut shades: Query<(&Shade, &mut Sprite, &mut Transform, &mut Visibility)>,
) {
    for (shade, mut sprite, mut at, mut showing) in &mut shades {
        let Ok((bird, roaming, body, lit)) = birds.get(shade.of) else {
            // The bird went first; the chunk's despawn takes both.
            *showing = Visibility::Hidden;
            continue;
        };

        // Hidden rather than zero alpha, which the renderer would still sort.
        if lit.strength <= 0.0 {
            showing.set_if_neq(Visibility::Hidden);
            continue;
        }
        showing.set_if_neq(Visibility::Inherited);

        // A body with no brain, the museum's, sits where it was put.
        let ground = roaming.map_or(body.translation.truncate(), |roaming| roaming.at);
        let (away, spread, alpha) = shade_of(bird.map_or(0.0, |bird| bird.lift), lit);
        at.set_if_neq(Transform {
            translation: (ground + away).extend(SHADE_Z),
            scale: Vec3::splat(spread),
            ..*at
        });
        let color = Color::srgba(1.0, 1.0, 1.0, alpha);
        if sprite.color != color {
            sprite.color = color;
        }
    }
}

/// Offset, stretch and alpha. [`Lit::throw`] is where one unit of height lands on the ground under
/// the light.
fn shade_of(lift: f32, lit: &Lit) -> (Vec2, f32, f32) {
    let height = lift + STANDING_HEIGHT;
    // Clamped at cruise, so a roosting bird's shade does not fade to nothing.
    let aloft = (lift / CRUISE).clamp(0.0, 1.0);
    (
        lit.throw * height,
        1.0 + aloft * (SHADE_SPREAD_ALOFT - 1.0),
        lit.strength * (1.0 - aloft * SHADE_FADE_ALOFT),
    )
}

fn step_toward(from: f32, to: f32, most: f32) -> f32 {
    let left = to - from;
    match left.abs() <= most {
        true => to,
        false => from + left.signum() * most,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server picks a bird's sheet from the roll alone, so the shared
    /// table has to be in the order a roll picks a species.
    #[test]
    fn the_shared_sheets_are_in_the_order_a_roll_picks() {
        for (nth, species) in SPECIES.iter().enumerate() {
            assert_eq!(species.stats(), sheet::bird(nth as u32), "{species:?}");
        }
    }
    use crate::world::daylight::sun_strength;
    use crate::world::terrain::is_water;
    use std::path::Path;
    use std::time::Duration;

    /// The art is not in the repository, so the tests that read it skip when it is absent.
    fn sheet() -> Option<image::RgbaImage> {
        let path = Path::new("assets").join(LAID.sheet());
        path.exists().then(|| {
            image::open(&path)
                .expect("the sheet is not a png")
                .to_rgba8()
        })
    }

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

    fn corpse_of(species: Species, doing: Doing, lift: f32) -> (Bird, Roaming, Playing) {
        (
            bird(species, doing, lift),
            Roaming::new(Vec2::new(20.0, 20.0), 1.0),
            Playing::new(*SIT, species.cells()),
        )
    }

    #[test]
    fn every_corpse_has_a_cell_of_its_own_and_none_of_them_is_a_living_bird() {
        let live: Vec<u32> = shared()
            .flat_map(|species| {
                let cells = species.cells();
                (0..BLOCK).flat_map(move |row| {
                    (0..BLOCK).map(move |column| cells.first + row * columns() + column)
                })
            })
            .collect();

        let mut mine: Vec<u32> = shared().map(|species| species.dead().first).collect();
        for cell in &mine {
            assert!(
                *cell < columns() * rows(),
                "a corpse is off the sheet, at cell {cell}"
            );
            assert!(!live.contains(cell), "cell {cell} is a bird that is alive");
        }
        mine.sort_unstable();
        mine.dedup();
        assert_eq!(mine.len(), shared().count(), "two species share a corpse");
    }

    #[test]
    fn the_row_the_corpses_go_on_has_nothing_drawn_on_it() {
        let Some(sheet) = sheet() else {
            return;
        };
        for species in shared() {
            let at = UVec2::new(species.nth(), DEAD_ROW) * *FRAME;
            let drawn = (0..FRAME.y)
                .flat_map(|y| (0..FRAME.x).map(move |x| (x, y)))
                .filter(|(x, y)| sheet.get_pixel(at.x + x, at.y + y).0[3] > 0)
                .count();
            assert_eq!(
                drawn,
                0,
                "{} would be stamped over art at {at}",
                species.name()
            );
        }
    }

    #[test]
    fn the_cross_is_put_on_the_bird_rather_than_beside_it() {
        let Some(sheet) = sheet() else {
            return;
        };
        for species in shared() {
            let at = (species.block() * BLOCK + *CORPSE) * *FRAME + species.eye();
            let pixel = sheet.get_pixel(at.x, at.y).0;
            assert!(
                pixel[3] == 255,
                "{}'s eye at {at} is not on the bird",
                species.name()
            );
        }
    }

    #[test]
    fn a_corpse_is_the_resting_pose_with_its_eye_struck_out() {
        let Some(art) = sheet() else {
            return;
        };
        let built = crossed_out(&as_image(&art)).expect("the sheet could not be read");
        let data = built.data.as_ref().expect("the built sheet has no pixels");
        let read = |at: UVec2| -> [u8; 4] {
            let start = ((at.y * columns() * FRAME.x + at.x) * 4) as usize;
            data[start..start + 4].try_into().expect("four to a pixel")
        };

        for species in shared() {
            let from = (species.block() * BLOCK + *CORPSE) * *FRAME;
            let onto = UVec2::new(species.nth(), DEAD_ROW) * *FRAME;
            let crosses: Vec<UVec2> = X_ARMS
                .iter()
                .filter_map(|arm| inside((onto + species.eye()).as_ivec2() + *arm, onto))
                .collect();
            assert_eq!(crosses.len(), X_ARMS.len(), "the cross ran off the cell");

            let mut marked = 0;
            for y in 0..FRAME.y {
                for x in 0..FRAME.x {
                    let step = UVec2::new(x, y);
                    if crosses.contains(&(onto + step)) {
                        marked += 1;
                        continue;
                    }
                    assert_eq!(
                        read(onto + step),
                        art.get_pixel(from.x + x, from.y + y).0,
                        "{} is not the pose it rests in, at {step}",
                        species.name()
                    );
                }
            }
            assert_eq!(marked, X_ARMS.len(), "the cross is not five pixels");

            let eye = onto + species.eye();
            let ink = read(eye);
            assert!(
                ink == X_LIGHT || ink == X_DARK,
                "{} was crossed out in {ink:?}",
                species.name()
            );
            // Judged on everything the mark covers, as the choice is: a magpie's eye is a white patch in a
            // black head.
            let covered: Vec<[u8; 4]> = X_ARMS
                .iter()
                .filter_map(|arm| inside(eye.as_ivec2() + *arm, onto))
                .map(|pixel| {
                    art.get_pixel(from.x + pixel.x - onto.x, from.y + pixel.y - onto.y)
                        .0
                })
                .filter(|pixel| pixel[3] >= 128)
                .collect();
            let under = covered
                .iter()
                .map(|pixel| brightness([pixel[0], pixel[1], pixel[2]]))
                .sum::<f32>()
                / covered.len() as f32;
            let apart = (brightness([ink[0], ink[1], ink[2]]) - under).abs();
            assert!(
                apart > 0.25,
                "{}'s cross is the colour of its own head",
                species.name()
            );
        }

        let live = (0..columns() * rows())
            .map(|cell| UVec2::new(cell % columns(), cell / columns()))
            .filter(|cell| cell.y != DEAD_ROW);
        for cell in live {
            let at = cell * *FRAME;
            assert_eq!(
                read(at),
                art.get_pixel(at.x, at.y).0,
                "cell {cell} was disturbed"
            );
        }
    }

    #[test]
    fn a_killed_bird_takes_the_knock_and_then_lies_where_it_stood() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_systems(Update, perish);

        let bird = app
            .world_mut()
            .spawn((corpse_of(Species::Chickadee, Doing::Hopping, 0.0), Dead))
            .id();
        app.world_mut()
            .entity_mut(bird)
            .get_mut::<Roaming>()
            .expect("it was given one")
            .goal = Some(Vec2::new(90.0, 90.0));

        app.update();
        assert_eq!(
            app.world()
                .get::<Bird>(bird)
                .expect("it is still here")
                .doing,
            Doing::Flinching,
            "it went straight to the ground without taking the blow"
        );
        assert!(
            app.world()
                .get::<Roaming>(bird)
                .expect("here")
                .goal
                .is_none(),
            "a corpse is still on its way somewhere"
        );

        for _ in 0..HIT.frames + 1 {
            app.world_mut()
                .entity_mut(bird)
                .get_mut::<Playing>()
                .expect("here")
                .advance(Duration::from_secs_f32(HIT.hold));
            app.update();
        }
        assert_eq!(
            app.world().get::<Bird>(bird).expect("here").doing,
            Doing::Dead
        );
    }

    #[test]
    fn a_bird_killed_in_the_air_comes_down_before_it_lies_down() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_systems(Update, perish);

        let bird = app
            .world_mut()
            .spawn((corpse_of(Species::Crow, Doing::Flying, CRUISE), Dead))
            .id();

        app.update();
        assert_eq!(
            app.world().get::<Bird>(bird).expect("here").doing,
            Doing::Falling,
            "it stayed up there"
        );

        let mut steps = 0;
        while app.world().get::<Bird>(bird).expect("here").doing == Doing::Falling {
            steps += 1;
            assert!(steps < 10_000, "it never came down");
            app.update();
        }
        let down = app.world().get::<Bird>(bird).expect("here");
        assert_eq!(down.doing, Doing::Dead);
        assert_eq!(down.lift, 0.0, "it is lying in the air");
    }

    #[test]
    fn no_two_species_share_a_block_and_all_of_them_are_on_the_sheet() {
        let mut blocks: Vec<UVec2> = shared().map(|species| species.block()).collect();
        for block in &blocks {
            assert!(
                block.x < columns() / BLOCK && block.y < rows() / BLOCK,
                "block {block} is off the sheet"
            );
        }
        blocks.sort_by_key(|block| (block.y, block.x));
        blocks.dedup();
        assert_eq!(blocks.len(), shared().count(), "two species share a block");
    }

    #[test]
    fn every_species_block_has_a_bird_drawn_in_it() {
        let Some(sheet) = sheet() else {
            return;
        };
        let side = BLOCK * FRAME.x;
        for species in shared() {
            let at = species.block() * side;
            let drawn = (0..side)
                .flat_map(|y| (0..side).map(move |x| (x, y)))
                .filter(|(x, y)| sheet.get_pixel(at.x + x, at.y + y).0[3] > 0)
                .count();
            assert!(
                drawn > 64,
                "{} points at an empty block at {at}",
                species.name()
            );
        }
    }

    #[test]
    fn the_blocks_are_the_birds_they_are_named_after() {
        let Some(sheet) = sheet() else {
            return;
        };
        // Told apart by colour; a swapped pair of blocks survives every other test in this file.
        let brightest = |species: Species| {
            let side = BLOCK * FRAME.x;
            let at = species.block() * side;
            (0..side)
                .flat_map(|y| (0..side).map(move |x| (x, y)))
                .map(|(x, y)| sheet.get_pixel(at.x + x, at.y + y).0)
                .filter(|pixel| pixel[3] > 0)
                .max_by_key(|pixel| {
                    // Redness, and lightness to break the tie.
                    (
                        pixel[0] as i32 * 2 - pixel[1] as i32 - pixel[2] as i32,
                        pixel[0] as i32 + pixel[1] as i32 + pixel[2] as i32,
                    )
                })
                .expect("an empty block")
        };

        let cardinal = brightest(Species::Cardinal);
        assert!(
            cardinal[0] as i32 - cardinal[1] as i32 > 80,
            "the cardinal's block is not red: {cardinal:?}"
        );

        let side = BLOCK * FRAME.x;
        let at = Species::WhiteDove.block() * side;
        let pale = (0..side)
            .flat_map(|y| (0..side).map(move |x| (x, y)))
            .map(|(x, y)| sheet.get_pixel(at.x + x, at.y + y).0)
            .filter(|pixel| pixel[3] > 0 && pixel.iter().take(3).all(|shade| *shade > 200))
            .count();
        assert!(
            pale > 200,
            "the dove's block is not white: {pale} pale pixels"
        );
    }

    #[test]
    fn what_a_bird_settles_into_holds_and_what_it_repeats_loops() {
        for moving in [*FLIGHT, *WALK] {
            assert_eq!(
                moving.play,
                Play::Loop,
                "row {} stops mid-cycle",
                moving.row
            );
        }
        for ending in [*SIT, *HIT] {
            assert_eq!(ending.play, Play::Once, "row {} starts over", ending.row);
        }

        let mut playing = Playing::new(*SIT, Species::Crow.cells());
        for _ in 0..40 {
            playing.advance(Duration::from_secs_f32(SIT.hold));
        }
        assert!(playing.done());
        assert_eq!(
            playing.index(),
            (Species::Crow.cells().first + SIT.row * columns() + SIT.frames - 1) as usize
        );
    }

    /// One atlas and one set of clips draws every species but the jay, so their
    /// rows may differ only in where the species' block is.
    #[test]
    fn every_species_is_drawn_as_the_first_is() {
        for species in shared() {
            let rig = Rig::of(species.slug());
            let art = rig.art();
            assert!(rig.laid_like(&LAID), "{}", species.name());
            assert_eq!(rig.sheet(), LAID.sheet(), "{}", species.name());
            assert_eq!(art.clips, LAID.art().clips, "{}", species.name());
            assert_eq!(art.ground_row, LAID.ground_row(), "{}", species.name());
        }
    }

    #[test]
    fn the_jay_turns_all_four_ways_and_the_rest_only_two() {
        let ways = [
            (Vec2::X, Facing::Right),
            (Vec2::NEG_X, Facing::Left),
            (Vec2::Y, Facing::Back),
            (Vec2::NEG_Y, Facing::Front),
        ];
        for (heading, facing) in ways {
            assert_eq!(facing_of(Species::BlueJay, heading), Some(facing));
        }
        assert_eq!(facing_of(Species::Crow, Vec2::Y), None);
        assert_eq!(
            facing_of(Species::Crow, Vec2::new(-0.1, 1.0)),
            Some(Facing::Left)
        );

        let mut jay = bird(Species::BlueJay, Doing::Flying, 0.0);
        let grounded = jay.size();
        jay.lift = CRUISE;
        assert!(
            jay.size() > grounded,
            "the jay does not near the eye as it climbs"
        );
        assert_eq!(bird(Species::Crow, Doing::Flying, CRUISE).size(), 1.0);
    }

    #[test]
    fn the_four_clips_are_the_four_rows_of_a_block() {
        let clips = [*FLIGHT, *HIT, *SIT, *WALK];
        for clip in clips {
            assert!(clip.row < BLOCK, "row {} is off the block", clip.row);
            assert!(
                clip.frames > 0 && clip.frames <= BLOCK,
                "{} frames in a row of {BLOCK}",
                clip.frames
            );
        }
        let mut rows: Vec<u32> = clips.iter().map(|clip| clip.row).collect();
        rows.sort_unstable();
        rows.dedup();
        assert_eq!(rows.len(), clips.len(), "two clips share a row");
    }

    #[test]
    fn every_cell_any_species_can_ask_for_is_in_the_atlas() {
        let total = (columns() * rows()) as usize;
        for species in shared() {
            for clip in [*FLIGHT, *HIT, *SIT, *WALK] {
                // The last frame is the only index that can fall off the sheet.
                let last = species.cells().first + clip.row * columns() + clip.frames - 1;
                assert!(
                    (last as usize) < total,
                    "{}'s row {} runs off the sheet at cell {last}",
                    species.name(),
                    clip.row
                );
            }
        }
    }

    #[test]
    fn no_bird_stands_in_the_water() {
        let mut found = 0;
        for y in -80..80 {
            for x in -80..80 {
                let tile = IVec2::new(x, y);
                if bird_at(tile).is_some() {
                    found += 1;
                    assert!(!is_water(tile), "a bird is swimming at {tile}");
                }
            }
        }
        assert!(found > 0, "25,600 tiles and not one bird");
    }

    #[test]
    fn a_chunk_holds_a_few_birds_rather_than_none_or_a_flock() {
        // Over a good spread of chunks, because any one of them may be a pond.
        let mut total = 0;
        let chunks = 64;
        for i in 0..chunks {
            total += birds_in(ChunkCoord(IVec2::new(i % 8, i / 8)), &Gone::default()).len();
        }
        let each = total as f32 / chunks as f32;
        assert!(
            (0.5..4.0).contains(&each),
            "{each} birds a chunk, which is not a garden"
        );
    }

    /// Launched the way [`take_off`] launches one: at speed, pointed along the push.
    fn in_the_air(from: Vec2, goal: Vec2, bound: Option<Perch>) -> (Bird, Roaming) {
        launched(from, goal, bound, (goal - from).normalize_or(Vec2::Y))
    }

    fn launched(from: Vec2, goal: Vec2, bound: Option<Perch>, away: Vec2) -> (Bird, Roaming) {
        let mut roaming = Roaming::new(from, 1.0);
        roaming.goal = Some(goal);
        (
            Bird {
                species: Species::Crow,
                doing: Doing::Flying,
                lift: 0.0,
                drift: away * LAUNCH_SPEED,
                beat: 0.0,
                shoved: Vec2::ZERO,
                rested: 0.0,
                bound,
                facing: Facing::Left,
            },
            roaming,
        )
    }

    const FRAME_TIME: f32 = 1.0 / 60.0;

    fn bird(species: Species, doing: Doing, lift: f32) -> Bird {
        Bird {
            species,
            doing,
            lift,
            drift: Vec2::ZERO,
            beat: 0.0,
            shoved: Vec2::ZERO,
            rested: 0.0,
            bound: None,
            facing: Facing::Left,
        }
    }

    /// The server walks a bird along the ground and the flight that would lift it is off, so the
    /// wire's velocity is the only thing that can put it in the air.
    /// A bird going into a crown or coming out of one takes leaves with it; `scenery::drift`
    /// turns the shake into the leaves, which is why this only has to see the message.
    #[test]
    fn a_bird_leaving_a_crown_shakes_it() {
        let foot = Vec2::new(64.0, -32.0);
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<crate::world::clock::Clock>()
            .add_message::<crate::scenery::drift::Shaken>()
            .add_systems(Update, roam);

        // Roosting with its rest already up, so the first update is the frame it leaves on.
        let mut roaming = Roaming::new(foot, 0.0);
        roaming.next = Timer::from_seconds(0.0, TimerMode::Once);
        app.world_mut().spawn((
            bird(Species::Crow, Doing::Roosting, CRUISE),
            roaming,
            Playing::new(*SIT, Species::Crow.cells()),
            Energy::new(Species::Crow.stats().max_ep as u32),
        ));

        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(FRAME_TIME));
        app.update();

        let shakes: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<crate::scenery::drift::Shaken>>()
            .drain()
            .collect();
        assert_eq!(shakes.len(), 1, "it left without touching a branch");
        assert_eq!(shakes[0].foot, foot, "the wrong tree was shaken");
    }

    /// Online `flinch` is off with the rest of the flight, so a bird the
    /// server hit sat through it unmoved.
    #[cfg(feature = "net")]
    #[test]
    fn a_blow_the_server_lands_is_flinched_from_and_got_over() {
        let mut app = App::new();
        app.add_message::<crate::actor::combat::Swung>()
            .add_message::<Struck>()
            .add_systems(Update, crate::actor::afoot::follow_strikes::<Bird>);
        let body = app.world_mut().spawn_empty().id();
        let who = app
            .world_mut()
            .spawn((
                bird(Species::Crow, Doing::Sitting, 0.0),
                Playing::new(*SIT, Species::Crow.cells()),
                ChildOf(body),
            ))
            .id();

        app.world_mut().write_message(Struck {
            who,
            from: None,
            amount: 2,
        });
        app.update();
        let hurt = app.world().get::<Bird>(who).unwrap().drawn(Motion::Hurt);
        assert_eq!(
            app.world().get::<Bird>(who).unwrap().doing,
            Doing::Flinching
        );
        assert_eq!(app.world().get::<Playing>(who).unwrap().clip(), hurt);

        app.world_mut().get_mut::<Playing>(who).unwrap().hold(hurt);
        app.update();
        assert_eq!(app.world().get::<Bird>(who).unwrap().doing, Doing::Sitting);
    }

    #[test]
    fn a_bird_the_server_walks_takes_to_the_air_and_lands_again() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_systems(Update, crate::actor::fauna::follow_server::<Bird>);
        let body = app
            .world_mut()
            .spawn(crate::actor::player::Velocity(Vec2::new(0.0, 40.0)))
            .id();
        let who = app
            .world_mut()
            .spawn((bird(Species::Crow, Doing::Sitting, 0.0), ChildOf(body)))
            .id();

        let tick = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(FRAME_TIME));
            app.update();
        };

        for _ in 0..(CRUISE / (CLIMB * FRAME_TIME)).ceil() as usize {
            tick(&mut app);
        }
        let flying = app.world().get::<Bird>(who).unwrap();
        assert_eq!(flying.doing, Doing::Flying, "it walked instead of flying");
        assert_eq!(flying.lift, CRUISE, "it flew along the ground");
        assert_eq!(flying.drift, Vec2::new(0.0, 40.0), "it flew the wrong way");

        *app.world_mut()
            .get_mut::<crate::actor::player::Velocity>(body)
            .unwrap() = crate::actor::player::Velocity(Vec2::ZERO);
        for _ in 0..(CRUISE / (CLIMB * FRAME_TIME)).ceil() as usize {
            tick(&mut app);
        }
        let landed = app.world().get::<Bird>(who).unwrap();
        assert_eq!(landed.doing, Doing::Sitting, "it hovered where it stopped");
        assert_eq!(landed.lift, 0.0, "it sat down in the air");
    }

    #[test]
    fn every_species_differs_from_its_neighbours_in_something() {
        // A duplicate pair is usually a sheet somebody forgot to fill in.
        let sheets: Vec<Stats> = SPECIES.iter().map(|species| species.stats()).collect();
        for (at, one) in sheets.iter().enumerate() {
            for (also, other) in sheets.iter().enumerate().skip(at + 1) {
                assert_ne!(
                    one,
                    other,
                    "{} and {} are the same bird",
                    SPECIES[at].name(),
                    SPECIES[also].name()
                );
            }
        }
    }

    #[test]
    fn no_species_can_fight_and_none_is_a_different_animal() {
        for species in SPECIES {
            let sheet = species.stats();
            let said = species.name();
            assert_eq!(sheet.attack, 0, "{said} has learned to fight");
            assert_eq!(sheet.defense, 0, "{said} has grown armour");
            assert!(
                (2..=6).contains(&sheet.max_hp),
                "{said} has {} life",
                sheet.max_hp
            );
            assert!(
                sheet.max_ep as u32 / flight_cost(&Energy::new(sheet.max_ep as u32)) >= 12,
                "{said} manages {} flights on a full pool",
                sheet.max_ep as u32 / flight_cost(&Energy::new(sheet.max_ep as u32))
            );
        }
    }

    #[test]
    fn a_hummingbird_is_the_quickest_and_a_crow_the_cleverest() {
        // Comparisons rather than numbers, so tuning is free and inverting the order is not.
        let quickest = SPECIES
            .iter()
            .max_by_key(|species| species.stats().agility)
            .unwrap();
        assert_eq!(
            *quickest,
            Species::Hummingbird,
            "something out-flew a hummingbird"
        );

        let cleverest = SPECIES
            .iter()
            .max_by_key(|species| species.stats().intelligence)
            .unwrap();
        assert_eq!(*cleverest, Species::Crow, "something out-thought a crow");

        let biggest = SPECIES
            .iter()
            .max_by_key(|species| species.stats().max_hp)
            .unwrap();
        assert_eq!(*biggest, Species::Crow);
    }

    #[test]
    fn every_species_names_a_row_that_exists() {
        use std::path::Path;

        let tables = Path::new("../../../docs/npcdb");
        if !tables.exists() {
            // The game is built from checkouts that do not carry the docs.
            return;
        }
        for species in SPECIES {
            let row = tables.join(format!("{}.mdx", species.slug()));
            assert!(
                row.exists(),
                "{} says its row is {}, and there is no such file",
                species.name(),
                species.slug()
            );
        }
    }

    #[test]
    fn a_flight_costs_a_bird_next_to_nothing() {
        for species in SPECIES {
            let sheet = species.stats();
            let pool = Energy::new(sheet.max_ep as u32);
            let cost = flight_cost(&pool);
            let flights = pool.most() / cost;
            assert!(
                flights >= 12,
                "{} manages {flights} flights on a full pool",
                species.name()
            );
            // The payback sit is the same for every species; see [`FLIGHT_SHARE`].
            let sitting = cost as f32 / (WING_RECOVERY * pool.most() as f32);
            assert!(
                sitting <= SIT_LONGEST,
                "{} needs {sitting:.1}s of sitting to pay for one flight",
                species.name()
            );
        }
    }

    #[test]
    fn a_bird_with_nothing_left_still_flees() {
        let mut spent = Energy::empty(sheet::of("chickadee").max_ep as u32);
        assert!(!pay_for_flight(&mut spent), "an empty bird could afford it");
        assert_eq!(spent.now(), 0, "it went into debt");

        let mut full = Energy::new(sheet::of("chickadee").max_ep as u32);
        let cost = flight_cost(&full);
        assert!(pay_for_flight(&mut full));
        assert_eq!(full.now(), sheet::of("chickadee").max_ep as u32 - cost);
    }

    #[test]
    fn a_bird_in_the_air_is_pointed_at_where_it_is_drawn() {
        let sitting = bird(Species::Crow, Doing::Sitting, 0.0);
        let aloft = bird(Species::Crow, Doing::Flying, 40.0);

        let low = sitting.quarry().expect("a sitting bird cannot be aimed at");
        let high = aloft.quarry().expect("a flying bird cannot be aimed at");
        assert_eq!(low.top, BIRD_TOP);
        assert_eq!(
            high.top - low.top,
            40.0,
            "the readout stayed on the grass while the bird flew off"
        );
    }

    /// A point at the foot of a wall, a row under its lip. Every cliff is one level and so two rows
    /// tall, which makes this the tallest wall there is: `deepest_wall_is_where_it_was` holds the
    /// world to it, so a shift in the plateaus shows up as that test rather than as a lift that
    /// quietly stopped mattering.
    const TALL: Vec2 = Vec2::new(-2776.0, 6376.0);

    #[test]
    fn deepest_wall_is_where_it_was() {
        let face = crate::world::terrain::face_at(world_to_tile(TALL))
            .expect("the tall wall is not rock any more");
        assert_eq!(face.below, 1, "the tall wall changed height");
    }

    #[test]
    fn a_bird_over_a_cliff_is_lifted_clear_of_it() {
        assert_eq!(wall_top(Vec2::ZERO), 0.0, "open ground lifted a bird");

        let over = wall_top(TALL);
        assert!(
            over > CRUISE,
            "a cruising bird would cross the wall at {over}, under its own top"
        );

        // `TALL` is the wall's foot, with the whole of it standing above: a row up the face has less
        // wall left over it and needs less lift, and the ground below has none.
        let up = wall_top(TALL + Vec2::Y * TILE_SIZE as f32);
        assert!(
            over > up && up > 0.0,
            "the lift does not follow the wall: {over} at its foot, {up} a row up it"
        );
        assert_eq!(
            wall_top(TALL - Vec2::Y * TILE_SIZE as f32),
            0.0,
            "the ground at the wall's foot lifted a bird"
        );
    }

    #[test]
    fn a_flight_climbs_before_it_reaches_the_rock_and_not_after_it_has_landed() {
        // The open ground at the wall's foot, which is south of it.
        let size = TILE_SIZE as f32;
        let foot = (1..=8)
            .map(|step| TALL - Vec2::Y * size * step as f32)
            .find(|at| crate::actor::solid::off_rock(*at).is_none())
            .expect("the tall wall has no ground at its foot");

        let coming = foot - Vec2::Y * (CLEARANCE_LOOK - size);
        let heading = Vec2::Y * FLIGHT_SPEED;
        assert!(
            clears_rock(coming, heading, FLEE_REACH) > CRUISE,
            "still at cruising height with the wall a wingspan off"
        );
        assert_eq!(
            clears_rock(coming, heading, 0.0),
            0.0,
            "rock it had already stopped short of held it in the air"
        );
    }

    #[test]
    fn a_bird_on_its_way_out_of_the_world_is_not_a_target() {
        let leaving = bird(Species::Crow, Doing::Leaving, 60.0);
        assert!(leaving.quarry().is_none(), "a departing bird was offered");
    }

    #[test]
    fn every_species_is_named_and_no_two_alike() {
        let mut names: Vec<&str> = SPECIES.iter().map(|species| species.name()).collect();
        for name in &names {
            assert!(!name.is_empty(), "a species has no name");
            assert!(
                name.starts_with(|first: char| first.is_uppercase()),
                "{name} is not written the way the readout writes it"
            );
        }
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SPECIES.len(), "two species share a name");
    }

    fn flown(bird: &mut Bird, roaming: &mut Roaming) -> Doing {
        flown_along(bird, roaming).0
    }

    fn flown_along(bird: &mut Bird, roaming: &mut Roaming) -> (Doing, Vec<Vec2>) {
        let mut path = vec![roaming.at];
        // Twenty seconds; a flight is two seconds at worst, so reaching this means circling.
        for _ in 0..1200 {
            let down = fly(bird, roaming, FRAME_TIME);
            path.push(roaming.at);
            if let Some(down) = down {
                return (down, path);
            }
        }
        panic!("the bird never came down at {}", roaming.at);
    }

    #[test]
    fn a_startled_bird_flies_away_and_lands() {
        let player = Vec2::new(0.0, -10.0);
        let mut roaming = Roaming::new(Vec2::ZERO, 1.0);
        let away = (roaming.at - player).normalize();
        let goal = roaming.somewhere(roaming.at, FLEE_REACH, Some(away));
        let (mut bird, mut roaming) = launched(Vec2::ZERO, goal, None, away);

        let mut climbed: f32 = 0.0;
        loop {
            let down = fly(&mut bird, &mut roaming, FRAME_TIME);
            climbed = climbed.max(bird.lift);
            if let Some(down) = down {
                assert_eq!(down, Doing::Sitting, "it landed in a tree it never had");
                break;
            }
            assert!(climbed < 1000.0, "the bird never came down");
        }

        assert!(climbed >= CRUISE, "it only got {climbed} off the ground");
        assert_eq!(bird.lift, 0.0, "it landed still in the air");
        assert!(
            roaming.at.distance(player) > STARTLE,
            "it landed at {}, still under the player's feet",
            roaming.at
        );
    }

    #[test]
    fn a_flight_to_a_branch_ends_on_the_branch() {
        let perch = Perch {
            foot: Vec2::new(90.0, 40.0),
            lift: 64.0,
        };
        let (mut bird, mut roaming) = in_the_air(Vec2::ZERO, perch.foot, Some(perch));

        assert_eq!(flown(&mut bird, &mut roaming), Doing::Roosting);
        assert_eq!(roaming.at, perch.foot, "it roosted beside its tree");
        assert_eq!(bird.lift, perch.lift, "it roosted below its branch");
        assert!(bird.bound.is_none(), "the flight is still outstanding");
    }

    #[test]
    fn a_bird_bound_for_a_high_branch_never_dives_on_the_way() {
        let perch = Perch {
            foot: Vec2::new(200.0, 0.0),
            lift: CRUISE * 3.0,
        };
        let (mut bird, mut roaming) = in_the_air(Vec2::ZERO, perch.foot, Some(perch));

        let mut highest: f32 = 0.0;
        loop {
            let down = fly(&mut bird, &mut roaming, FRAME_TIME);
            assert!(
                bird.lift >= highest,
                "it dropped from {highest} to {} on the way",
                bird.lift
            );
            highest = bird.lift;
            if down.is_some() {
                break;
            }
        }
        assert_eq!(bird.lift, perch.lift);
    }

    #[test]
    fn a_roosting_bird_draws_in_front_of_its_tree_and_below_a_flying_one() {
        let tree = Vec2::new(0.0, 40.0);
        let mut roaming = Roaming::new(tree, 1.0);
        roaming.at = tree;

        let roosting = bird(Species::Magpie, Doing::Roosting, 70.0);
        let flying = bird(Species::Magpie, Doing::Flying, 70.0);

        assert!(depth(&roosting, &roaming) > sort_z_at(tree.y));
        assert!(depth(&roosting, &roaming) < depth(&flying, &roaming));
    }

    #[test]
    fn a_bird_stays_up_a_tree_longer_than_it_sits_on_the_ground() {
        let mut bird = bird(Species::Chickadee, Doing::Flying, 0.0);
        let mut roaming = Roaming::new(Vec2::new(12.0, 34.0), 1.0);

        settle(&mut bird, &mut roaming, Doing::Roosting);
        let roost = roaming.next.duration().as_secs_f32();
        settle(&mut bird, &mut roaming, Doing::Sitting);
        let sit = roaming.next.duration().as_secs_f32();

        assert!((ROOST_SHORTEST..=ROOST_LONGEST).contains(&roost));
        assert!((SIT_SHORTEST..=SIT_LONGEST).contains(&sit));
        assert!(roost > sit, "a roost of {roost} against a sit of {sit}");
    }

    #[test]
    fn the_shade_slides_out_and_thins_as_a_bird_climbs() {
        let noon = Lit {
            throw: Lit::default().throw,
            strength: 1.0,
        };
        let sitting = bird(Species::Crow, Doing::Sitting, 0.0);
        let aloft = bird(Species::Crow, Doing::Flying, CRUISE);

        let (near, tight, dark) = shade_of(sitting.lift, &noon);
        let (far, wide, faint) = shade_of(aloft.lift, &noon);

        assert!(far.length() > near.length(), "the shade did not move");
        assert!(wide > tight, "the shade did not spread");
        assert!(faint < dark, "the shade did not thin");
        // The light comes from up and to the left, so the shade goes down and to the right.
        assert!(far.x > 0.0 && far.y < 0.0, "the shade fell towards the sun");
        assert!(near.length() > 0.0, "a standing bird casts nothing");
    }

    #[test]
    fn nothing_casts_a_shade_without_light() {
        let unlit = Lit {
            throw: Lit::default().throw,
            strength: 0.0,
        };
        let bird = bird(Species::WhiteDove, Doing::Flying, CRUISE);
        let (_, _, alpha) = shade_of(bird.lift, &unlit);
        assert_eq!(alpha, 0.0, "a shadow with no light on it");

        assert_eq!(sun_strength(0.0), 0.0, "midnight is lit");
        assert!(
            sun_strength(0.5) > sun_strength(0.25),
            "noon is not the brightest hour"
        );
    }

    #[test]
    fn a_flight_arrives_from_any_angle_without_circling() {
        // Launched straight backwards is the worst case for a bird that steers.
        for step in 0..32 {
            let turn = step as f32 / 32.0 * std::f32::consts::TAU;
            let goal = Vec2::new(140.0, -60.0);
            let away = Vec2::from_angle(turn);
            let (mut bird, mut roaming) = launched(Vec2::ZERO, goal, None, away);

            let (down, path) = flown_along(&mut bird, &mut roaming);
            assert_eq!(down, Doing::Sitting);
            assert_eq!(roaming.at, goal, "it landed short, leaving at {turn:.2}");

            let flown: f32 = path.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
            assert!(
                flown < goal.length() * 1.6 + APPROACH,
                "leaving at {turn:.2} it flew {flown} to cover {}",
                goal.length()
            );
        }
    }

    #[test]
    fn a_bird_leaves_in_the_direction_it_was_pushed_and_comes_round_in_the_air() {
        // Startled from the north: it goes south first and turns east after.
        let goal = Vec2::new(180.0, 0.0);
        let away = Vec2::NEG_Y;
        let (mut bird, mut roaming) = launched(Vec2::ZERO, goal, None, away);

        fly(&mut bird, &mut roaming, FRAME_TIME);
        assert!(
            roaming.at.y < 0.0 && bird.drift.y < 0.0,
            "it snapped onto its heading and left at {}",
            bird.drift
        );

        let mut facing = bird.drift;
        for _ in 0..240 {
            if fly(&mut bird, &mut roaming, FRAME_TIME).is_some() {
                break;
            }
            let turned = facing.angle_to(bird.drift).abs();
            assert!(
                turned <= TURN * FRAME_TIME + 1e-3,
                "it turned {turned} radians in one frame"
            );
            facing = bird.drift;
        }
        assert!(roaming.at.x > 0.0, "it never came round to its goal");
    }

    #[test]
    fn a_bird_leaves_fast_and_arrives_slowly() {
        let goal = Vec2::new(200.0, 0.0);
        let (mut bird, mut roaming) = in_the_air(Vec2::ZERO, goal, None);

        let mut fastest: f32 = 0.0;
        let mut last = LAUNCH_SPEED;
        loop {
            let down = fly(&mut bird, &mut roaming, FRAME_TIME);
            let speed = bird.drift.length();
            if down.is_some() {
                break;
            }
            fastest = fastest.max(speed);
            last = speed;
        }

        assert!(fastest >= FLIGHT_SPEED, "it never got up to a cruise");
        assert!(
            last < FLIGHT_SPEED,
            "it arrived at {last}, which is a crash rather than a landing"
        );
    }

    #[test]
    fn a_bird_glides_down_rather_than_sinking_onto_the_spot() {
        let goal = Vec2::new(220.0, 40.0);
        let (mut bird, mut roaming) = in_the_air(Vec2::ZERO, goal, None);

        // A bird that flies flat and then drops still has its whole cruise at this point.
        let mut height_on_arrival = None;
        loop {
            let over = roaming.goal.is_none();
            let down = fly(&mut bird, &mut roaming, FRAME_TIME);
            if over && height_on_arrival.is_none() {
                height_on_arrival = Some(bird.lift);
            }
            if down.is_some() {
                break;
            }
        }
        let left = height_on_arrival.expect("the flight never ended");
        assert!(
            left < CRUISE * 0.2,
            "it arrived {left} off the ground with {CRUISE} to give up"
        );
    }

    #[test]
    fn the_wingbeat_bobs_in_the_air_and_nowhere_else() {
        let goal = Vec2::new(300.0, 0.0);
        let (mut bird, mut roaming) = in_the_air(Vec2::ZERO, goal, None);

        let mut highest: f32 = 0.0;
        let mut lowest: f32 = 0.0;
        for _ in 0..120 {
            fly(&mut bird, &mut roaming, FRAME_TIME);
            let bob = bob_of(&bird, &roaming);
            highest = highest.max(bob);
            lowest = lowest.min(bob);
        }
        assert!(highest > 0.0 && lowest < 0.0, "the wingbeat is flat");
        assert!(highest <= BOB + 1e-3 && lowest >= -BOB - 1e-3);

        for doing in [Doing::Sitting, Doing::Hopping, Doing::Roosting] {
            bird.doing = doing;
            assert_eq!(bob_of(&bird, &roaming), 0.0, "a {doing:?} bird is bobbing");
        }
    }

    #[test]
    fn a_departing_bird_climbs_and_goes_and_never_settles() {
        let player = Vec2::ZERO;
        let mut bird = bird(Species::Magpie, Doing::Leaving, 0.0);
        let mut roaming = Roaming::new(Vec2::new(0.0, 8.0), 1.0);
        let away = Vec2::new(0.6, 0.8).normalize();
        let from = roaming.at;
        leave(&mut bird, &mut roaming, from, away);

        let mut frames = 0;
        while !gone(roaming.at, player) {
            assert!(
                fly(&mut bird, &mut roaming, FRAME_TIME).is_none(),
                "it came down at {} instead of leaving",
                roaming.at
            );
            frames += 1;
            assert!(frames < 900, "fifteen seconds and it is still in sight");
        }

        assert_eq!(bird.lift, DEPARTURE_LIFT);
        assert!(DEPARTURE_LIFT > CRUISE, "a departure is not a crossing");
    }

    #[test]
    fn a_bird_is_only_gone_once_it_is_well_out_of_sight() {
        let player = Vec2::new(40.0, -20.0);
        assert!(!gone(player + Vec2::new(LEAVE_RANGE - 1.0, 0.0), player));
        assert!(gone(player + Vec2::new(LEAVE_RANGE + 1.0, 0.0), player));

        // 1280 screen pixels at a 3x zoom: a little over 200 world units either side.
        assert!(
            LEAVE_RANGE > 1280.0 / 3.0 / 2.0,
            "a bird vanishes on screen"
        );
        let loaded = (BIRD_RADIUS as f32 + 0.5) * CHUNK_TILES as f32 * TILE_SIZE as f32;
        assert!(LEAVE_RANGE < loaded, "the chunk drops it before it leaves");
    }

    #[test]
    fn a_startled_bird_either_settles_nearby_or_goes_for_good() {
        let mut left = 0;
        let rolls = 400;
        for step in 0..rolls {
            let mut roaming = Roaming::new(Vec2::new(step as f32 * 3.0, step as f32), 1.0);
            if roaming.roll() < LEAVE_URGE {
                left += 1;
            }
        }
        let share = left as f32 / rolls as f32;
        assert!(
            (share - LEAVE_URGE).abs() < 0.1,
            "{share} of them left, against {LEAVE_URGE}"
        );
    }

    #[test]
    fn the_wingbeat_steps_in_whole_pixels_and_keeps_time_with_the_wings() {
        let goal = Vec2::new(400.0, 0.0);
        let (mut bird, mut roaming) = in_the_air(Vec2::ZERO, goal, None);

        for _ in 0..120 {
            fly(&mut bird, &mut roaming, FRAME_TIME);
            let bob = bob_of(&bird, &roaming);
            assert_eq!(bob, bob.round(), "the bob landed between two rows at {bob}");
            assert!(bob.abs() <= BOB, "the bob went {bob}, past {BOB}");
        }

        assert_eq!(*BEAT, FLIGHT.hold * FLIGHT.frames as f32);
    }

    #[test]
    fn a_struck_bird_flinches_where_it_stands_and_then_goes() {
        let mut bird = bird(Species::Chickadee, Doing::Flinching, 0.0);
        bird.shoved = Vec2::new(-1.0, 0.0);
        let mut roaming = Roaming::new(Vec2::new(30.0, 30.0), 1.0);
        let mut playing = Playing::new(*HIT, Species::Chickadee.cells());

        // Counts frames shown, not advances: the first frame shows before any advance, and `done` is
        // true on the last.
        let mut shown = 1;
        while !playing.done() {
            assert_eq!(bird.lift, 0.0, "it took off mid-flinch");
            assert_eq!(depth(&bird, &roaming), sort_z_at(roaming.at.y));
            playing.advance(Duration::from_secs_f32(HIT.hold));
            shown += 1;
        }
        assert_eq!(shown, HIT.frames, "the flinch was not the whole row");

        let from = roaming.at;
        let shoved = bird.shoved;
        take_off(&mut bird, &mut roaming, from, Some(shoved), None);
        assert_eq!(bird.doing, Doing::Flying);
        assert!(
            bird.drift.normalize().dot(shoved) > 0.0,
            "it fled towards whatever hit it"
        );
    }

    #[test]
    fn the_hit_row_plays_once_and_is_not_a_loop() {
        assert_eq!(HIT.play, Play::Once);
        assert_eq!(HIT.row, 1, "the hit row moved");
    }

    #[test]
    fn a_hopping_bird_keeps_to_its_patch() {
        let mut roaming = Roaming::new(Vec2::new(100.0, 100.0), 1.0);
        for _ in 0..200 {
            let home = roaming.home;
            let goal = roaming.somewhere(home, HOP_REACH, None);
            assert!(
                goal.distance(home) <= HOP_REACH + 1e-3,
                "hopped to {goal}, off its patch"
            );
        }
    }

    #[test]
    fn a_flying_bird_draws_over_the_world_and_a_sitting_one_in_it() {
        let sitting = bird(Species::Magpie, Doing::Sitting, 0.0);
        let flying = bird(Species::Magpie, Doing::Flying, CRUISE);
        let roaming = Roaming::new(Vec2::new(0.0, 40.0), 1.0);

        assert_eq!(depth(&sitting, &roaming), sort_z_at(40.0));
        assert!(depth(&flying, &roaming) > depth(&sitting, &roaming));
        assert!(
            depth(&flying, &roaming) < OVERLAY_Z,
            "a bird flew over the interface"
        );
    }
}
