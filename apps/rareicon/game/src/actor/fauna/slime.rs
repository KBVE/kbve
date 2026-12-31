//! Slimes, the first hostile creature. The three kinds differ only in art and numbers, so they
//! are one [`Kind`] rather than three modules.
//!
//! The pack's eighteen sheets are stitched into one atlas per kind at startup, so every slime of
//! a kind is one draw call; shorter rows leave clear cells to the right of their last frame. One
//! atlas for all three was 4608 pixels tall, past the 4096 a WebGL2 phone may refuse to load.
//!
//! The pack's baked-shadow art is not used: a painted shadow ignores the day clock and lamps, so a
//! slime is a [`Caster`] lit by [`Lit`] like everything else.
//!
//! A slime that dies splits in two, and each of those in two again ([`SLIME_GENERATIONS`]).
//! Children spawn into their parent's chunk and go with it. Online the server splits them and
//! this draws what it sends; the rules are `rareicon_world::fauna`'s, so both ends split alike.

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::GameSet;
use crate::actor::fauna::art::Rig;
use crate::actor::fauna::{Afoot, Cells, Clip, Gone, Playing, Quarry, Roaming, graded};
use crate::actor::memao::Facing;
use crate::actor::player::Player;
use crate::actor::shadow::{self, Caster, Lit};
use crate::actor::solid::{Solids, Stands};
use crate::actor::stats::{Embody, Stats};
use crate::actor::vitals::{Dead, Hurt, Struck};
use crate::scenery::flora::sort_z_at;
use crate::world::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
use crate::world::reflect::Reflected;
use crate::world::ripple::Splash;
use crate::world::scatter::{Scatter, Spread, centred_on};
use crate::world::terrain::hash;
use crate::world::wade::Wading;
use crate::world::water::wet_at;
use rareicon_world::art::Motion;
use rareicon_world::fauna::{
    CREATURE_FEET, SLIME_GENERATIONS, SLIME_SPLIT_APART, SLIME_SPLIT_INTO, slime_size, slime_splits,
};

/// The layout every kind's atlas shares, read off the poison slime's row; a
/// kind whose row lays its sheets out otherwise is refused at stitching.
pub(crate) static LAID: rareicon_world::live::Made<Rig> =
    rareicon_world::live::Made::new(|| Kind::Poison.rig());

/// World units, off the art; for pointing at one (see [`Quarry`]).
pub(crate) const SLIME_TOP: f32 = 23.0;
const SLIME_HALF: f32 = rareicon_world::fauna::SLIME_GIRTH;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Poison,
    Demonic,
    Volcanic,
}

/// The order decides both the roll and which of [`Slimes::sheets`] is whose.
pub const KINDS: [Kind; 3] = [Kind::Poison, Kind::Demonic, Kind::Volcanic];

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Poison => "Poison Slime",
            Kind::Demonic => "Demonic Slime",
            Kind::Volcanic => "Volcanic Slime",
        }
    }

    fn index(self) -> u32 {
        match self {
            Kind::Poison => 0,
            Kind::Demonic => 1,
            Kind::Volcanic => 2,
        }
    }

    /// Its row's art.
    fn rig(self) -> Rig {
        Rig::of(self.slug())
    }

    fn cells(self) -> Cells {
        self.rig().cells()
    }

    fn frames(self, motion: Motion) -> u32 {
        self.rig().frames(motion)
    }

    /// Partway through, so the swing is visible before it costs anything and can be stepped out of,
    /// as with the worm's bite.
    fn lands_on(self) -> u32 {
        self.rig().lands(Motion::Attack)
    }

    /// How far its colours are pulled toward the field's green. Poison, a teal grass creature, is
    /// pulled hardest; Demonic barely, as it is meant to look foreign; Volcanic hardly at all, since
    /// its hues already sit beside the dirt's.
    fn kinship(self) -> f32 {
        match self {
            Kind::Poison => 0.40,
            Kind::Demonic => 0.12,
            Kind::Volcanic => 0.06,
        }
    }

    fn clip(self, motion: Motion, facing: Facing) -> Clip {
        self.rig().clip(motion, facing)
    }

    /// How it fights, off its row.
    pub fn fighter(self) -> rareicon_world::fight::Fighter {
        rareicon_world::sheet::NpcId::of(self.slug())
            .fighter()
            .expect("a slime that cannot hit")
    }

    pub(crate) fn slug(self) -> &'static str {
        match self {
            Kind::Poison => "poison-slime",
            Kind::Demonic => "demonic-slime",
            Kind::Volcanic => "volcanic-slime",
        }
    }

    /// Twinned with a `docs/npcdb` row; see [`crate::actor::stats`]. A ladder from nuisance to
    /// dangerous, but none out-lasts the player by enough to be a wall: the danger is the splitting.
    pub fn stats(self) -> Stats {
        match self {
            Kind::Poison | Kind::Demonic | Kind::Volcanic => rareicon_world::sheet::of(self.slug()),
        }
    }
}

/// How far a slime is nudged off the middle of its tile, in world units.
const JITTER: f32 = 5.0;

/// In chunks.
const SLIME_RADIUS: i32 = 1;

/// World units. Two distances for hysteresis, or a slime at the edge of its range starts and stops
/// every few frames.
/// The poison slime's, for the tests; a slime in the world reads its own
/// kind's row (`Kind::fighter`).
#[cfg(test)]
static NOTICE: rareicon_world::live::Made<f32> =
    rareicon_world::live::Made::new(|| Kind::Poison.fighter().aggro);
#[cfg(test)]
static FORGET: rareicon_world::live::Made<f32> =
    rareicon_world::live::Made::new(|| Kind::Poison.fighter().leash);

/// World units; a little more than the body is wide, so it need not overlap the player.
#[cfg(test)]
static REACH: rareicon_world::live::Made<f32> =
    rareicon_world::live::Made::new(|| Kind::Poison.fighter().reach);

/// Seconds; longer than the swing, so a player in front of one can react.
#[cfg(test)]
static BETWEEN_SWINGS: rareicon_world::live::Made<f32> =
    rareicon_world::live::Made::new(|| Kind::Poison.fighter().every);

/// World units a second. The chase is slower than the player's run on purpose (see
/// `player::Speeds`): a slime can be escaped.
const WANDER_SPEED: f32 = 14.0;
#[cfg(test)]
static CHASE_SPEED: rareicon_world::live::Made<f32> =
    rareicon_world::live::Made::new(|| Kind::Poison.fighter().chase.unwrap_or_default());

/// How far from home it wanders, and how long it rests between wanders.
const WANDER_REACH: f32 = 40.0;
const REST_SHORTEST: f32 = 1.4;
const REST_LONGEST: f32 = 4.5;

/// Seconds the last death frame is held while fading, so the pose is seen and there is no pop;
/// also the pause the children come out of.
const LINGER: f32 = 0.35;

/// Pixels in the shade image, so it can be scaled to the drawn body. See [`Ground`].
const SHADE_ART_WIDE: f32 = 18.0;

/// Out of 255. Twice a character's pool, because a character also gets a silhouette over it (see
/// `shadow::ALPHA`) and a slime has only this.
const SHADE_INK: u8 = 120;

const SHADE_SPREAD: f32 = 1.15;

/// Pixels of lift at which the shadow is smallest and faintest (the run's whole hop), and what it
/// shrinks and fades to.
const AIRBORNE: f32 = 5.0;
const AIRBORNE_SMALLEST: f32 = 0.7;
const AIRBORNE_FAINTEST: f32 = 0.55;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Doing {
    Resting,
    Wandering,
    Chasing,
    Swinging,
    Flinching,
    Dying,
}

#[derive(Component)]
pub struct Slime {
    kind: Kind,
    doing: Doing,
    facing: Facing,
    /// Zero is the tile's own; see [`SLIME_GENERATIONS`].
    generation: u8,
    /// Fraction of full-grown, for both drawing and fighting.
    size: f32,
    cooling: Timer,
    /// So a swing lands once however many frames it sits on the landing frame.
    landed: bool,
    /// Seconds on the last frame of its death; see [`LINGER`].
    settling: f32,
}

impl Slime {
    /// `None` while dying: a target already coming apart is a corpse.
    pub fn quarry(&self) -> Option<Quarry> {
        (self.doing != Doing::Dying).then_some(Quarry {
            top: SLIME_TOP * self.size,
            wide: SLIME_HALF * self.size,
            name: self.kind.name(),
        })
    }

    /// One down to zero over [`LINGER`]. Read by the drawing so the body and its shadow fade
    /// together.
    fn leaving(&self) -> f32 {
        match self.doing {
            Doing::Dying => 1.0 - (self.settling / LINGER).clamp(0.0, 1.0),
            _ => 1.0,
        }
    }

    fn clip(&self) -> Clip {
        let motion = match self.doing {
            Doing::Resting => Motion::Idle,
            Doing::Wandering => Motion::Walk,
            Doing::Chasing => Motion::Run,
            Doing::Swinging => Motion::Attack,
            Doing::Flinching => Motion::Hurt,
            Doing::Dying => Motion::Death,
        };
        self.kind.clip(motion, self.facing)
    }
}

/// A child, unlike the bird's shade: a slime never leaves the ground, and a child goes with it
/// even when it dies mid-chunk.
#[derive(Component)]
struct Shade;

/// Whose sheet a body wears, so its shade follows the body rather than the
/// brain: the museum's slimes have none.
#[derive(Component, Clone, Copy)]
struct Drawn(Kind);

#[derive(Component, Default)]
struct Slimed;

impl Scatter for Slimed {
    const RADIUS: i32 = SLIME_RADIUS;
}

/// Held until [`stitch_sheets`] has them; images load on their own thread.
#[derive(Resource)]
struct RawSlimes(Vec<Handle<Image>>);

#[derive(Resource)]
pub struct Slimes {
    /// In [`KINDS`] order; every kind shares the one layout.
    sheets: [Sheet; KINDS.len()],
    layout: Handle<TextureAtlasLayout>,
    shade: Handle<Image>,
}

impl Slimes {
    fn sheet(&self, kind: Kind) -> &Sheet {
        &self.sheets[kind.index() as usize]
    }
}

#[derive(Default)]
struct Sheet {
    image: Handle<Image>,
    /// One per atlas cell, in cell order.
    ground: Vec<Ground>,
}

/// Read off the art while stitching rather than tabled, so it cannot drift from a redrawn frame.
/// It drives the shadow: the walk squashes and stretches and the run hops, and a fixed blob under
/// that looks slid.
#[derive(Clone, Copy, Debug, Default)]
struct Ground {
    /// Pixels the lowest drawn pixel sits above the feet; zero when on the grass.
    lift: f32,
    /// How wide the body is drawn, in pixels.
    wide: f32,
}

pub struct SlimePlugin;

impl Plugin for SlimePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Spread<Slimed>>()
            .add_systems(Startup, load_sheets)
            .add_systems(Update, stitch_sheets.run_if(resource_exists::<RawSlimes>))
            .add_systems(
                Update,
                // `flinch` first, so a blow landed this frame interrupts
                // whatever `think` would otherwise have carried on with.
                (flinch, think, keep_out)
                    .chain()
                    .in_set(GameSet::Movement)
                    .run_if(not(resource_exists::<crate::net::Online>))
                    .run_if(not(crate::museum::open)),
            )
            .add_systems(
                Update,
                (draw, cast_shade, lands, split)
                    .chain()
                    // After the clips advance, so a finished death is cleared on the same frame.
                    .after(super::animate)
                    .in_set(GameSet::Simulate)
                    .run_if(resource_exists::<Slimes>),
            )
            .add_systems(
                Update,
                stream_slimes
                    .in_set(GameSet::Streaming)
                    .run_if(not(resource_exists::<crate::net::Online>))
                    .run_if(resource_exists::<Slimes>)
                    .run_if(not(crate::museum::open)),
            )
            // The other half of the pair above: what `think` decides alone,
            // the wire decides online.
            .add_systems(
                Update,
                super::follow_server::<Slime>
                    .in_set(GameSet::Movement)
                    .run_if(resource_exists::<crate::net::Online>)
                    .run_if(resource_exists::<Slimes>),
            )
            // Whoever decided the state draws it through one system, so a
            // state settled in one mode cannot go undrawn in the other.
            .add_systems(
                Update,
                super::draw_state::<Slime>
                    .in_set(GameSet::Present)
                    .run_if(resource_exists::<Slimes>),
            );

        // The blows the server throws, drawn; `think` throws them alone.
        #[cfg(feature = "net")]
        app.add_systems(
            Update,
            crate::actor::afoot::follow_strikes::<Slime>
                .in_set(GameSet::Movement)
                .after(super::follow_server::<Slime>)
                .run_if(resource_exists::<crate::net::Online>)
                .run_if(resource_exists::<Slimes>),
        );
    }
}

/// Pushed in stitch order, a kind's sheets in the order its row draws them.
fn load_sheets(mut commands: Commands, assets: Res<AssetServer>) {
    let sheets = KINDS
        .iter()
        .flat_map(|kind| kind.rig().sheets())
        .map(|path| assets.load(path))
        .collect();
    commands.insert_resource(RawSlimes(sheets));
}

/// Runs until all eighteen sheets load; removing [`RawSlimes`] stops it. Unlike the worm there is
/// no fallback: a wrongly stitched atlas draws three slimes at once, so none spawn instead.
fn stitch_sheets(
    mut commands: Commands,
    raw: Res<RawSlimes>,
    mut images: ResMut<Assets<Image>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
) {
    let mut sheets = Vec::with_capacity(raw.0.len());
    for handle in &raw.0 {
        let Some(sheet) = images.get(handle) else {
            return;
        };
        sheets.push(sheet);
    }

    let stitched: Option<Vec<(Image, Vec<Ground>)>> = KINDS
        .iter()
        .zip(sheets.chunks(LAID.motions().count()))
        .map(|(kind, motions)| stitch(*kind, motions))
        .collect();
    let Some(stitched) = stitched.filter(|all| all.len() == KINDS.len()) else {
        warn!("the slime sheets are not what was expected; there will be no slimes");
        commands.remove_resource::<RawSlimes>();
        return;
    };

    let motions = LAID.motions().count();
    let mut stitched = stitched
        .into_iter()
        .zip(KINDS.iter().zip(raw.0.chunks(motions)))
        .map(|((atlas, ground), (kind, from))| {
            let image = images.add(atlas);
            let kind = *kind;
            crate::dev::reload::remade(&mut commands, from, &image, move |sheets| {
                stitch(kind, sheets).map(|(atlas, _)| atlas)
            });
            Sheet { image, ground }
        })
        .collect::<Vec<_>>()
        .into_iter();
    commands.insert_resource(Slimes {
        sheets: std::array::from_fn(|_| stitched.next().expect("one per kind")),
        layout: layouts.add(LAID.grid()),
        shade: images.add(shade_art()),
    });
    commands.remove_resource::<RawSlimes>();
}

/// Lays one kind's sheets into a grid in its row's order, graded on the way in (see [`graded`]
/// and [`Kind::kinship`]). `None` if any is not 8-bit rgba in the rows of cells its row says, or
/// the kind's row lays its atlas out other than [`LAID`].
fn stitch(kind: Kind, sheets: &[&Image]) -> Option<(Image, Vec<Ground>)> {
    let rig = kind.rig();
    if !rig.laid_like(&LAID) || sheets.len() != rig.motions().count() {
        return None;
    }

    let frame = rig.frame();
    let width = rig.columns() * frame.x;
    let height = rig.rows() * frame.y;
    let mut data = vec![0u8; (width * height * 4) as usize];
    // Clear cells keep the default, so the table has no holes to mis-index.
    let mut ground = vec![Ground::default(); (rig.rows() * rig.columns()) as usize];

    for (motion, sheet) in rig.motions().zip(sheets) {
        let source = sheet.data.as_ref()?;
        let (from_width, from_height) = (sheet.width(), sheet.height());
        if source.len() != (from_width * from_height * 4) as usize {
            return None;
        }
        // Whole cells, as many rows as the row says, holding at least the
        // frames this kind claims to have drawn.
        let (depth, above) = rig.stacked(motion);
        if from_height != depth * frame.y
            || !from_width.is_multiple_of(frame.x)
            || from_width / frame.x < kind.frames(motion)
        {
            return None;
        }

        let into = (above * frame.y) as usize;
        for line in 0..from_height as usize {
            let from = (line * from_width as usize) * 4;
            let to = ((into + line) * width as usize) * 4;
            for pixel in 0..from_width as usize {
                let was: [u8; 4] = source[from + pixel * 4..from + pixel * 4 + 4]
                    .try_into()
                    .expect("four bytes to a pixel");
                data[to + pixel * 4..to + pixel * 4 + 4]
                    .copy_from_slice(&graded(was, kind.kinship()));
            }
        }
    }

    for (cell, sits) in ground.iter_mut().enumerate() {
        *sits = stands(&data, width, cell as u32);
    }

    Some((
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
        ),
        ground,
    ))
}

/// Measured off the pixels; an empty cell answers [`Ground::default`].
fn stands(atlas: &[u8], width: u32, cell: u32) -> Ground {
    let frame = LAID.frame();
    let across = width / frame.x;
    let left = (cell % across) * frame.x;
    let top = (cell / across) * frame.y;

    let mut lowest = None;
    let mut edges: Option<(u32, u32)> = None;
    for y in 0..frame.y {
        for x in 0..frame.x {
            let at = (((top + y) * width + left + x) * 4 + 3) as usize;
            if atlas[at] == 0 {
                continue;
            }
            lowest = Some(y);
            edges = Some(match edges {
                Some((first, last)) => (first.min(x), last.max(x)),
                None => (x, x),
            });
        }
    }

    let Some((lowest, (first, last))) = lowest.zip(edges) else {
        return Ground::default();
    };
    Ground {
        // The feet are a row of the cell, so a body whose lowest pixel is
        // above that row is a body in the air by the difference.
        lift: (LAID.ground_row() - 1.0 - lowest as f32).max(0.0),
        wide: (last - first + 1) as f32,
    }
}

/// One image stretched per slime, so a split's shadows cost nothing.
fn shade_art() -> Image {
    // The player's ellipse, bigger and darker: a slime has no silhouette over its pool (see
    // `shadow::ALPHA`).
    shadow::pool_art(SHADE_ART_WIDE / 2.0, SHADE_INK)
}

/// A pure function of the tile. Never on water.
pub fn slime_at(tile: IVec2) -> Option<Kind> {
    let roll = rareicon_world::fauna::slime_at(tile)?;
    Some(KINDS[roll as usize % KINDS.len()])
}

fn sits_at(tile: IVec2) -> Vec2 {
    let middle = tile.as_vec2() * TILE_SIZE as f32 + Vec2::splat(TILE_SIZE as f32 / 2.0);
    let roll = hash(tile + IVec2::new(2143, 6779));
    let off = Vec2::new(
        (roll % 1000) as f32 / 1000.0 - 0.5,
        ((roll / 1000) % 1000) as f32 / 1000.0 - 0.5,
    );
    middle + off * 2.0 * JITTER
}

fn slimes_in(coord: ChunkCoord, gone: &Gone) -> Vec<(Kind, Vec2)> {
    let origin = coord.origin_tile();
    (0..CHUNK_TILES as i32)
        .flat_map(|row| (0..CHUNK_TILES as i32).map(move |column| IVec2::new(column, row)))
        .map(|offset| origin + offset)
        .filter(|tile| !gone.0.contains(tile))
        .filter_map(|tile| slime_at(tile).map(|kind| (kind, sits_at(tile))))
        .collect()
}

fn stream_slimes(
    mut commands: Commands,
    gone: Res<Gone>,
    slimes: Res<Slimes>,
    mut spread: ResMut<Spread<Slimed>>,
    player: Query<&Transform, With<Player>>,
) {
    let Some(centre) = centred_on(&player) else {
        return;
    };

    spread.around(&mut commands, centre, |commands, coord, parent| {
        for (kind, at) in slimes_in(coord, &gone) {
            let mut roaming = Roaming::new(at, REST_SHORTEST);
            let wait = rest_for(&mut roaming);
            roaming.next = Timer::from_seconds(wait, TimerMode::Once);
            spawn(commands, &slimes, parent, kind, at, 0, 1.0, roaming);
        }
    });
}

/// Shared by streaming and [`split`], so a split's children are exactly what a tile would spawn,
/// only smaller.
#[allow(clippy::too_many_arguments, reason = "one spawn, all of its facts")]
/// Below this a slime is standing still; the server's amble is an order of
/// magnitude above it, so this only has to be clear of float noise.
const STIRRING: f32 = 1.0;

/// What a slime makes of the motion the server sent it.
///
/// Swinging, flinching and dying are left alone: they say what happened to the
/// slime rather than where it is headed, and each is played out by whatever
/// set it.
impl Afoot for Slime {
    fn slain(&mut self, playing: &mut Playing, _delta: f32) {
        if self.doing != Doing::Dying {
            self.doing = Doing::Dying;
            playing.restart(self.clip());
        }
    }

    fn afoot(&mut self, going: Vec2, _delta: f32) {
        if matches!(
            self.doing,
            Doing::Swinging | Doing::Flinching | Doing::Dying
        ) {
            return;
        }
        self.doing = match going.length_squared() > STIRRING * STIRRING {
            true => Doing::Wandering,
            false => Doing::Resting,
        };
        if let Some(facing) = Facing::of(going, self.facing) {
            self.facing = facing;
        }
    }

    /// `think` is what plays a clip alone and it is off online: without this
    /// the slime keeps the row it was spawned holding and crosses the screen
    /// idling south.
    fn clip(&self) -> Option<Clip> {
        Some(Slime::clip(self))
    }

    fn facing(&self) -> Facing {
        self.facing
    }

    fn strike(&mut self, facing: Facing, playing: &mut Playing) {
        self.facing = facing;
        self.doing = Doing::Swinging;
        // The server has already landed it; this only draws it.
        self.landed = true;
        playing.restart(Slime::clip(self));
    }

    fn settle(&mut self, playing: &Playing) {
        if matches!(self.doing, Doing::Swinging | Doing::Flinching) && playing.done() {
            self.doing = Doing::Resting;
        }
    }

    fn hurt(&mut self, playing: &mut Playing) {
        if self.doing == Doing::Dying {
            return;
        }
        self.doing = Doing::Flinching;
        self.landed = false;
        playing.restart(Slime::clip(self));
    }
}

pub fn spawn(
    commands: &mut Commands,
    slimes: &Slimes,
    parent: Entity,
    kind: Kind,
    at: Vec2,
    generation: u8,
    size: f32,
    roaming: Roaming,
) {
    let every = kind.fighter().every;
    let mut cooling = Timer::from_seconds(every, TimerMode::Once);
    // Born ready to swing, so a freshly arrived slime is not safe to walk into.
    cooling.tick(std::time::Duration::from_secs_f32(every));

    let slime = commands
        .spawn((
            ChildOf(parent),
            Slime {
                kind,
                doing: Doing::Resting,
                facing: Facing::Front,
                generation,
                size,
                cooling,
                landed: false,
                settling: 0.0,
            },
            roaming,
            kind.stats().shrunk(size).bundle(),
            crate::actor::blood::Veins(rareicon_world::sheet::NpcId::of(kind.slug()).blood()),
            body(slimes, kind, at, size),
            // Stood on the foot, so the shallowest water touches it there.
            (Reflected, Wading::touching(0.0)),
        ))
        .id();
    commands.spawn(shade(slimes, slime));
}

/// The pool under a slime's [`body`], spread and inked by [`cast_shade`].
pub(crate) fn shade(slimes: &Slimes, slime: Entity) -> impl Bundle {
    (
        ChildOf(slime),
        Shade,
        // Laid on the ground under it rather than stood up behind it.
        shadow::Pool,
        Sprite::from_image(slimes.shade.clone()),
        Transform::from_xyz(0.0, 0.0, shadow::POOL_Z),
    )
}

/// What is seen of a slime, without what it does: the museum stands this on a
/// plinth.
pub(crate) fn body(slimes: &Slimes, kind: Kind, at: Vec2, size: f32) -> impl Bundle {
    let cells = kind.cells();
    let clip = kind.clip(Motion::Idle, Facing::Front);
    (
        Drawn(kind),
        Playing::new(clip, cells),
        Sprite {
            image: slimes.sheet(kind).image.clone(),
            texture_atlas: Some(TextureAtlas {
                layout: slimes.layout.clone(),
                index: (cells.first + clip.row * cells.columns) as usize,
            }),
            ..default()
        },
        LAID.foot(),
        Transform::from_translation(at.extend(sort_z_at(at.y))).with_scale(Vec3::splat(size)),
        // The same lighting rule as the player and the birds.
        (Caster, Lit::default()),
    )
}

fn rest_for(roaming: &mut Roaming) -> f32 {
    REST_SHORTEST + roaming.roll() * (REST_LONGEST - REST_SHORTEST)
}

/// Off [`Struck`] rather than [`Hurt`]: a blow the guard turned aside was never felt. A dying
/// slime does not flinch.
fn flinch(mut landed: MessageReader<Struck>, mut slimes: Query<(&mut Slime, &mut Playing)>) {
    for blow in landed.read() {
        let Ok((mut slime, mut playing)) = slimes.get_mut(blow.who) else {
            continue;
        };
        if slime.doing == Doing::Dying {
            continue;
        }
        slime.doing = Doing::Flinching;
        slime.landed = false;
        playing.restart(slime.clip());
    }
}

type Thinking = (
    Entity,
    &'static mut Slime,
    &'static mut Roaming,
    &'static mut Playing,
    Option<&'static Dead>,
    Has<crate::actor::vitals::Hostile>,
);

#[allow(clippy::too_many_arguments)]
fn think(
    time: Res<Time>,
    clock: Res<crate::world::clock::Clock>,
    mut commands: Commands,
    // The router the server chases by too; see `Fighter::chase`.
    mut trails: ResMut<crate::world::route::Trails>,
    levels: Res<crate::world::levels::Levels>,
    mut blows: MessageWriter<Hurt>,
    mut slimes: Query<Thinking>,
    // Anyone on our side, so a golem in front of it is not ignored; see `actor::party::nearest`.
    ours: crate::actor::party::Standing,
) {
    let delta = time.delta_secs();

    for (who, mut slime, mut roaming, mut playing, dead, hostile) in &mut slimes {
        // Asked per slime: with a party, the nearest target differs.
        let hunted = crate::actor::party::nearest(roaming.at, &ours);
        // Death beats everything, including a swing already in the air.
        if dead.is_some() && slime.doing != Doing::Dying {
            roaming.goal = None;
            slime.slain(&mut playing, delta);
            continue;
        }

        slime.cooling.tick(time.delta());

        match slime.doing {
            Doing::Dying => continue,
            Doing::Flinching => {
                if playing.done() {
                    // Straight back to work: something just hit it.
                    slime.doing = Doing::Resting;
                    roaming.next = Timer::from_seconds(0.0, TimerMode::Once);
                }
                continue;
            }
            Doing::Swinging => {
                swing(&mut slime, &playing, who, roaming.at, hunted, &mut blows);
                if playing.done() {
                    slime.doing = Doing::Chasing;
                }
                continue;
            }
            _ => {}
        }

        let quarry = hunted.map(|(_, at)| at);
        let away = quarry.map(|at| at.distance(roaming.at));
        let chasing = slime.doing == Doing::Chasing;
        // Hysteresis; see `NOTICE`.
        let after = match away {
            Some(away) => match chasing {
                true => away <= slime.kind.fighter().leash,
                false => away <= slime.kind.fighter().aggro,
            },
            None => false,
        };

        let fighter = slime.kind.fighter();
        // A quarry further round a cliff than the server's chase walks is let go.
        let heading = match (after, quarry) {
            (true, Some(quarry)) => fighter.chase(roaming.at, quarry, &*levels, |tile, wants| {
                trails
                    .way(tile, wants, &levels, crate::world::route::Walker::Beast)
                    .map(|field| &**field)
            }),
            _ => None,
        };
        match (heading, quarry) {
            (Some(heading), Some(quarry)) => {
                let toward = quarry - roaming.at;
                slime.facing = Facing::toward(toward, slime.facing);

                // With height, as the server measures a bite: nothing on the
                // ground reaches a body up a tower.
                let away = rareicon_world::structures::apart(quarry, roaming.at, crate::iso::now());
                if fighter.reaches(away, slime.size) {
                    roaming.goal = None;
                    if slime.cooling.is_finished() {
                        slime.doing = Doing::Swinging;
                        slime.landed = false;
                        slime.cooling.reset();
                        playing.restart(slime.clip());
                        continue;
                    }
                    // In reach but cooling down: stand still rather than shuffle.
                    slime.doing = Doing::Resting;
                } else {
                    // Hostile from the moment it gives chase rather than when it lands a hit, which is too late for
                    // the party to answer. See `vitals::Hostile`.
                    slime.doing = Doing::Chasing;
                    if !hostile {
                        commands.entity(who).insert(crate::actor::vitals::Hostile);
                    }
                    roaming.goal = Some(quarry);
                    let speed = fighter.chase.unwrap_or_default();
                    let by = fighter.closing(heading, toward.length(), slime.size, speed, delta);
                    let next = crate::actor::solid::slide(roaming.at, by, clock.0);
                    let next =
                        rareicon_world::structures::keep_out(next, crate::actor::solid::FEET);
                    if !rareicon_world::fauna::founders(roaming.at, next) {
                        roaming.at = next;
                    }
                }
            }
            _ => wander(&mut slime, &mut roaming, time.delta(), delta, clock.0),
        }

        playing.play(slime.clip());
    }
}

/// Once per swing, however many ticks it holds the landing frame.
fn swing(
    slime: &mut Slime,
    playing: &Playing,
    who: Entity,
    from: Vec2,
    hunted: Option<(Entity, Vec2)>,
    blows: &mut MessageWriter<Hurt>,
) {
    if slime.landed || playing.frame() < slime.kind.lands_on() {
        return;
    }
    slime.landed = true;

    let Some((target, at)) = hunted else {
        return;
    };
    // Stepping out of reach mid-swing dodges it.
    if !slime
        .kind
        .fighter()
        .lands(rareicon_world::structures::apart(
            at,
            from,
            crate::iso::now(),
        ))
    {
        return;
    }
    blows.write(Hurt {
        target,
        amount: slime.kind.stats().shrunk(slime.size).hit(),
        from: Some(who),
        guarded: true,
        soaked: true,
    });
}

fn wander(
    slime: &mut Slime,
    roaming: &mut Roaming,
    tick: std::time::Duration,
    delta: f32,
    now: rareicon_world::WorldTime,
) {
    if roaming.goal.is_some() {
        if let Some(facing) = Facing::of(roaming.heading(), slime.facing) {
            slime.facing = facing;
        }
        slime.doing = Doing::Wandering;
        if roaming.step(WANDER_SPEED, delta, now) {
            let wait = rest_for(roaming);
            roaming.next = Timer::from_seconds(wait, TimerMode::Once);
            slime.doing = Doing::Resting;
        }
        return;
    }

    slime.doing = Doing::Resting;
    if roaming.next.tick(tick).is_finished() {
        let home = roaming.home;
        roaming.goal = Some(roaming.somewhere_afoot(home, WANDER_REACH, None));
    }
}

/// Uses `solid::settle` like the player, but corrects [`Roaming`] rather than the `Transform`,
/// which [`draw`] overwrites every frame. A wander pushed off a trunk is dropped, or the slime
/// presses into the wood for as long as its goal lies beyond it.
fn keep_out(
    solids: Res<Solids>,
    mut scratch: Local<Vec<Stands>>,
    mut slimes: Query<(&Slime, &mut Roaming)>,
) {
    for (slime, mut roaming) in &mut slimes {
        let was = roaming.at;
        let out = solids.settle(was, CREATURE_FEET * slime.size, &mut scratch);
        if out == was {
            continue;
        }
        roaming.at = out;
        // Only a wander is dropped; a chase that stopped at the first trunk could not be led around one.
        if slime.doing != Doing::Chasing {
            roaming.goal = None;
        }
    }
}

fn draw(
    online: Option<Res<crate::net::Online>>,
    mut slimes: Query<(&Slime, &Roaming, &mut Transform)>,
) {
    let online = online.is_some();
    for (slime, roaming, mut at) in &mut slimes {
        // Unchanged is left unwritten, so a resting slime is skipped by transform propagation.
        at.set_if_neq(Transform {
            translation: roaming
                .at
                .extend(super::art_z(online, sort_z_at(roaming.at.y))),
            scale: Vec3::splat(slime.size),
            ..*at
        });
    }
}

/// A contact pool: as wide as the drawn body, shrinking and fading with the hop, darkening with
/// the light. Not thrown from the light like the bird's, which opens a gap at dusk and makes the
/// slime hover; see `shadow::pool_bundle`.
fn cast_shade(
    slimes: Res<Slimes>,
    bodies: Query<(&Drawn, Option<&Slime>, &Lit, &Playing, &Children)>,
    mut shades: Query<(&mut Transform, &mut Sprite, &mut Visibility), With<Shade>>,
) {
    for (Drawn(kind), slime, lit, playing, children) in &bodies {
        let sits = slimes
            .sheet(*kind)
            .ground
            .get(playing.index())
            .copied()
            .unwrap_or_default();
        let (spread, left) = shade_of(sits);

        for child in children.iter() {
            let Ok((mut at, mut sprite, mut showing)) = shades.get_mut(child) else {
                continue;
            };
            // Hidden rather than zero alpha, which the renderer would still sort.
            if lit.strength <= 0.0 {
                showing.set_if_neq(Visibility::Hidden);
                continue;
            }
            showing.set_if_neq(Visibility::Inherited);
            at.set_if_neq(Transform {
                translation: Vec3::new(0.0, 0.0, shadow::POOL_Z),
                scale: Vec3::new(spread, spread, 1.0),
                ..*at
            });

            let mut ink = shadow::occlusion(lit.strength);
            // Fades with the hop and with a dying body.
            ink.set_alpha(ink.alpha() * left * slime.map_or(1.0, Slime::leaving));
            if sprite.color != ink {
                sprite.color = ink;
            }
        }
    }
}

/// Stretch and remaining opacity. The width follows the body; the hop is measured against the
/// whole run hop, so the top of a bound is the smallest and faintest.
fn shade_of(sits: Ground) -> (f32, f32) {
    let aloft = (sits.lift / AIRBORNE).clamp(0.0, 1.0);
    let small = 1.0 - (1.0 - AIRBORNE_SMALLEST) * aloft;
    (
        sits.wide / SHADE_ART_WIDE * SHADE_SPREAD * small,
        1.0 - (1.0 - AIRBORNE_FAINTEST) * aloft,
    )
}

/// Last frame's lift, so a bound coming down can be told from a frame that is merely low.
#[derive(Component, Default)]
struct Aloft(f32);

/// What a slime weighs against a body falling in, at full size; see [`Splash`].
const BOUND_FORCE: f32 = 0.7;

/// A slime crosses water by bounding over it, so the ring belongs to the frame it comes down on
/// rather than to every frame it spends standing in the shallows.
fn lands(
    mut commands: Commands,
    slimes: Res<Slimes>,
    mut bounding: Query<(Entity, &Slime, &Playing, &Transform, Option<&mut Aloft>)>,
    mut splashes: MessageWriter<Splash>,
) {
    for (who, slime, playing, at, aloft) in &mut bounding {
        let lift = slimes
            .sheet(slime.kind)
            .ground
            .get(playing.index())
            .copied()
            .unwrap_or_default()
            .lift;
        let Some(mut aloft) = aloft else {
            commands.entity(who).insert(Aloft(lift));
            continue;
        };
        let was = aloft.0;
        aloft.0 = lift;

        let down = at.translation.truncate();
        if was <= 0.0 || lift > 0.0 || !wet_at(down) {
            continue;
        }
        splashes.write(Splash {
            at: down,
            force: BOUND_FORCE * slime.size,
        });
    }
}

/// At the end of the death rather than when health runs out, so the children come out of the
/// body coming apart.
fn split(
    time: Res<Time>,
    mut commands: Commands,
    slimes: Res<Slimes>,
    online: Option<Res<crate::net::Online>>,
    mut dying: Query<(
        Entity,
        &mut Slime,
        &mut Roaming,
        &Playing,
        &mut Sprite,
        Option<&ChildOf>,
    )>,
) {
    for (who, mut slime, mut roaming, playing, mut sprite, parent) in &mut dying {
        if slime.doing != Doing::Dying || !playing.done() {
            continue;
        }
        // The last frame, held and fading. See [`LINGER`].
        slime.settling += time.delta_secs();
        sprite.color.set_alpha(slime.leaving());
        if slime.settling < LINGER {
            continue;
        }

        let next = slime.generation + 1;
        // Online the server puts the pair out and sends them; put out here as
        // well, they would be a second pair only this client could see.
        let splits = slime_splits(slime.generation) && online.is_none();
        if let (true, Some(parent)) = (splits, parent) {
            let size = slime_size(next);
            for born in 0..SLIME_SPLIT_INTO {
                // Side by side at one depth; one behind the other reads as one slime.
                let side = match born % 2 {
                    0 => -SLIME_SPLIT_APART,
                    _ => SLIME_SPLIT_APART,
                };
                let at = roaming.at + Vec2::new(side, 0.0);
                let mut wandering = Roaming::new(at, REST_SHORTEST);
                // Awake at once: something just killed their parent.
                wandering.next = Timer::from_seconds(0.0, TimerMode::Once);
                spawn(
                    &mut commands,
                    &slimes,
                    parent.parent(),
                    slime.kind,
                    at,
                    next,
                    size,
                    wandering,
                );
            }
        }

        // Marked done before the despawn, so this cannot split the body twice before the commands
        // apply.
        slime.generation = SLIME_GENERATIONS;
        roaming.goal = None;
        commands.entity(who).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> UVec2 {
        LAID.frame()
    }

    fn motions() -> Vec<Motion> {
        LAID.motions().collect()
    }

    fn hold(motion: Motion) -> f32 {
        LAID.hold(motion)
    }

    /// Online a slime's blow is the server's; this end only draws it, once
    /// per blow the server counts, turned at what the server says it struck.
    /// It was turned the way it last walked, which for a slime standing at
    /// somebody and biting is nowhere in particular.
    #[cfg(feature = "net")]
    #[test]
    fn a_blow_the_server_counts_is_drawn_once_turned_at_its_aim() {
        use mmorpg_net::dim2::Gnashed;

        let mut app = App::new();
        app.add_message::<crate::actor::combat::Swung>()
            .add_message::<Struck>()
            .add_systems(
                Update,
                (
                    crate::actor::afoot::follow_swings,
                    crate::actor::afoot::follow_strikes::<Slime>,
                )
                    .chain(),
            );
        let body = app.world_mut().spawn(Gnashed::default()).id();
        let art = app
            .world_mut()
            .spawn((
                Slime {
                    kind: Kind::Poison,
                    doing: Doing::Resting,
                    facing: Facing::Right,
                    generation: 0,
                    size: 1.0,
                    cooling: Timer::from_seconds(*BETWEEN_SWINGS, TimerMode::Once),
                    landed: false,
                    settling: 0.0,
                },
                Playing::new(
                    Kind::Poison.clip(Motion::Idle, Facing::Right),
                    Kind::Poison.cells(),
                ),
                ChildOf(body),
            ))
            .id();
        app.update();
        assert_ne!(
            app.world().get::<Slime>(art).unwrap().doing,
            Doing::Swinging
        );

        app.world_mut()
            .get_mut::<Gnashed>(body)
            .unwrap()
            .swing(crate::actor::camera::from_screen(Vec2::NEG_X));
        app.update();
        let slime = app.world().get::<Slime>(art).unwrap();
        assert_eq!(slime.doing, Doing::Swinging);
        assert_eq!(slime.facing, Facing::Left, "it bit away from its aim");
        let biting = Kind::Poison.clip(Motion::Attack, Facing::Left);
        assert_eq!(
            app.world().get::<Playing>(art).unwrap().index(),
            (Kind::Poison.cells().first + biting.row * LAID.columns() + biting.column) as usize,
            "it is drawn biting the way it last faced"
        );
    }

    /// Online `flinch` is off with the rest of the behaviour, and a slime cut
    /// down a bar at a time went on resting through every blow.
    #[cfg(feature = "net")]
    #[test]
    fn a_blow_the_server_lands_is_flinched_from_and_got_over() {
        let mut app = App::new();
        app.add_message::<crate::actor::combat::Swung>()
            .add_message::<Struck>()
            .add_systems(Update, crate::actor::afoot::follow_strikes::<Slime>);
        let body = app.world_mut().spawn_empty().id();
        let art = app
            .world_mut()
            .spawn((
                Slime {
                    kind: Kind::Poison,
                    doing: Doing::Resting,
                    facing: Facing::Right,
                    generation: 0,
                    size: 1.0,
                    cooling: Timer::from_seconds(*BETWEEN_SWINGS, TimerMode::Once),
                    landed: false,
                    settling: 0.0,
                },
                Playing::new(
                    Kind::Poison.clip(Motion::Idle, Facing::Right),
                    Kind::Poison.cells(),
                ),
                ChildOf(body),
            ))
            .id();

        app.world_mut().write_message(Struck {
            who: art,
            from: None,
            amount: 4,
        });
        app.update();
        assert_eq!(
            app.world().get::<Slime>(art).unwrap().doing,
            Doing::Flinching
        );
        let hurt = Kind::Poison.clip(Motion::Hurt, Facing::Right);
        assert_eq!(app.world().get::<Playing>(art).unwrap().clip(), hurt);

        app.world_mut().get_mut::<Playing>(art).unwrap().hold(hurt);
        app.update();
        assert_eq!(app.world().get::<Slime>(art).unwrap().doing, Doing::Resting);
    }

    /// The server picks a slime's sheet from the roll alone, so the shared
    /// table has to be in the order a roll picks a kind.
    #[test]
    fn the_shared_sheets_are_in_the_order_a_roll_picks() {
        for (nth, kind) in KINDS.iter().enumerate() {
            assert_eq!(
                kind.stats(),
                rareicon_world::sheet::slime(nth as u32),
                "{kind:?}"
            );
        }
    }
    use crate::actor::fauna::FLOOR;
    use rareicon_world::fauna::SLIME_COMES_APART;

    /// Online the server walks a slime and `think` is off, so if the facing is
    /// not taken off the wire nothing ever turns it and every slime in the
    /// world draws the row it was born holding.
    #[test]
    fn a_slime_the_server_walks_west_faces_west() {
        let mut app = App::new();
        // `follow_server` reads the clock the bird's wingbeat needs.
        app.init_resource::<Time>().add_systems(
            Update,
            (
                crate::actor::fauna::follow_server::<Slime>,
                crate::actor::fauna::draw_state::<Slime>,
            )
                .chain(),
        );
        let body = app
            .world_mut()
            .spawn(crate::actor::player::Velocity(Vec2::new(-30.0, 0.0)))
            .id();
        let slime = app
            .world_mut()
            .spawn((
                Slime {
                    kind: Kind::Poison,
                    doing: Doing::Resting,
                    facing: Facing::Front,
                    generation: 0,
                    size: 1.0,
                    cooling: Timer::from_seconds(*BETWEEN_SWINGS, TimerMode::Once),
                    landed: false,
                    settling: 0.0,
                },
                Playing::new(
                    Kind::Poison.clip(Motion::Idle, Facing::Front),
                    Kind::Poison.cells(),
                ),
                ChildOf(body),
            ))
            .id();
        app.update();

        let drawn = app.world().get::<Slime>(slime).unwrap();
        assert_eq!(
            drawn.facing,
            Facing::Left,
            "it is walking west facing south"
        );
        assert_eq!(drawn.doing, Doing::Wandering, "a walking slime drawn idle");
        // The state alone draws nothing: `think` is what plays a clip alone and it is off online.
        let walking = Kind::Poison.clip(Motion::Walk, Facing::Left);
        let cells = Kind::Poison.cells();
        assert_eq!(
            app.world().get::<Playing>(slime).unwrap().index(),
            (cells.first + walking.row * LAID.columns() + walking.column) as usize,
            "it is drawn idling south while it walks west"
        );

        // And standing still is standing still, rather than the last heading
        // held forever.
        *app.world_mut()
            .get_mut::<crate::actor::player::Velocity>(body)
            .unwrap() = crate::actor::player::Velocity(Vec2::ZERO);
        app.update();
        let drawn = app.world().get::<Slime>(slime).unwrap();
        assert_eq!(drawn.doing, Doing::Resting);
        assert_eq!(drawn.facing, Facing::Left, "a stopped slime spun round");
    }

    /// What happened to a slime outranks where it is going: a blow landing on
    /// one standing still must not be redrawn as resting on the same frame.
    #[test]
    fn a_swing_is_not_overwritten_by_standing_still() {
        let mut app = App::new();
        // `follow_server` reads the clock the bird's wingbeat needs.
        app.init_resource::<Time>().add_systems(
            Update,
            (
                crate::actor::fauna::follow_server::<Slime>,
                crate::actor::fauna::draw_state::<Slime>,
            )
                .chain(),
        );
        let body = app
            .world_mut()
            .spawn(crate::actor::player::Velocity(Vec2::ZERO))
            .id();
        let slime = app
            .world_mut()
            .spawn((
                Slime {
                    kind: Kind::Poison,
                    doing: Doing::Swinging,
                    facing: Facing::Back,
                    generation: 0,
                    size: 1.0,
                    cooling: Timer::from_seconds(*BETWEEN_SWINGS, TimerMode::Once),
                    landed: false,
                    settling: 0.0,
                },
                Playing::new(
                    Kind::Poison.clip(Motion::Attack, Facing::Back),
                    Kind::Poison.cells(),
                ),
                ChildOf(body),
            ))
            .id();
        app.update();
        assert_eq!(
            app.world().get::<Slime>(slime).unwrap().doing,
            Doing::Swinging
        );
    }

    /// A sheet of the size the pack ships, filled with one value so a test
    /// can tell which of the eighteen a stitched pixel came from.
    fn sheet(frames: u32, mark: u8) -> Image {
        let width = frames * frame().x;
        let height = LAID.stacked(Motion::Idle).0 * frame().y;
        Image::new(
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            vec![mark; (width * height * 4) as usize],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        )
    }

    fn pack() -> Vec<Image> {
        let mut sheets = Vec::new();
        for kind in KINDS {
            for motion in motions() {
                let mark = sheets.len() as u8 + 1;
                sheets.push(sheet(kind.frames(motion), mark));
            }
        }
        sheets
    }

    #[test]
    fn every_animation_has_its_own_row_of_its_kinds_atlas() {
        for kind in KINDS {
            let mut seen = std::collections::HashSet::new();
            for motion in motions() {
                for facing in [Facing::Front, Facing::Back, Facing::Left, Facing::Right] {
                    let clip = kind.clip(motion, facing);
                    let row = kind.cells().first / LAID.columns() + clip.row;
                    assert!(row < LAID.rows(), "{kind:?} {motion:?} is off the bottom");
                    assert!(seen.insert(row), "two animations share row {row}");
                }
            }
            assert_eq!(
                seen.len() as u32,
                LAID.rows(),
                "{kind:?}'s atlas has rows nothing draws"
            );
        }
    }

    /// WebGL2 promises 2048 and phones commonly stop at 4096; a larger texture fails to load
    /// there rather than drawing smaller.
    #[test]
    fn no_slime_texture_is_larger_than_a_phone_will_load() {
        const LARGEST: u32 = 4096;
        let sheets = pack();
        let borrowed: Vec<&Image> = sheets.iter().collect();
        for (kind, motions) in KINDS.iter().zip(borrowed.chunks(motions().len())) {
            let (atlas, _) = stitch(*kind, motions).expect("the pack stitches");
            assert!(
                atlas.width() <= LARGEST && atlas.height() <= LARGEST,
                "{kind:?}'s atlas is {}x{}",
                atlas.width(),
                atlas.height()
            );
        }
        let shade = shade_art();
        assert!(shade.width() <= LARGEST && shade.height() <= LARGEST);
    }

    #[test]
    fn no_animation_is_longer_than_the_atlas_is_wide() {
        // A clip runs straight on into the next row; see `fauna::Clip`.
        for kind in KINDS {
            for motion in motions() {
                assert!(
                    kind.frames(motion) <= LAID.columns(),
                    "{kind:?}'s {motion:?} runs off its row"
                );
            }
        }
    }

    #[test]
    fn the_blow_lands_partway_through_the_swing() {
        for kind in KINDS {
            let lands = kind.lands_on();
            assert!(lands > 0, "{kind:?} hits before it swings");
            assert!(
                lands < kind.frames(Motion::Attack) - 1,
                "{kind:?} hits as the swing ends"
            );
        }
    }

    #[test]
    fn the_sheets_are_laid_out_where_the_clips_look_for_them() {
        let sheets = pack();
        let borrowed: Vec<&Image> = sheets.iter().collect();
        let width = LAID.columns() * frame().x;

        for (kind_at, kind) in KINDS.iter().enumerate() {
            let sheets = &borrowed[kind_at * motions().len()..][..motions().len()];
            let (atlas, _) = stitch(*kind, sheets).expect("the pack stitches");
            let data = atlas.data.as_ref().expect("the atlas has pixels");
            let at = |row: u32, column: u32| -> u8 {
                // The middle of that cell, which is inside every source sheet.
                let x = column * frame().x + frame().x / 2;
                let y = row * frame().y + frame().y / 2;
                data[((y * width + x) * 4) as usize]
            };

            for (motion_at, motion) in motions().iter().enumerate() {
                // Graded on the way in.
                let mark = graded(
                    [(kind_at * motions().len() + motion_at) as u8 + 1; 4],
                    kind.kinship(),
                )[0];
                let clip = kind.clip(*motion, Facing::Left);
                let row = kind.cells().first / LAID.columns() + clip.row;
                assert_eq!(at(row, 0), mark, "{kind:?}'s {motion:?} is not in its row");
                assert_eq!(
                    at(row, clip.frames - 1),
                    mark,
                    "{kind:?}'s {motion:?} is cut short"
                );
            }
        }
    }

    #[test]
    fn a_short_animation_leaves_the_rest_of_its_row_clear() {
        let sheets = pack();
        let borrowed: Vec<&Image> = sheets.iter().collect();
        let (atlas, _) =
            stitch(Kind::Poison, &borrowed[..motions().len()]).expect("the pack stitches");
        let width = LAID.columns() * frame().x;
        let data = atlas.data.as_ref().expect("the atlas has pixels");

        // Idle is six frames of eleven, so the last cell of its row was never written.
        let clip = Kind::Poison.clip(Motion::Idle, Facing::Front);
        let row = Kind::Poison.cells().first / LAID.columns() + clip.row;
        let x = (LAID.columns() - 1) * frame().x + frame().x / 2;
        let y = row * frame().y + frame().y / 2;
        assert_eq!(data[((y * width + x) * 4) as usize], 0);
    }

    #[test]
    fn a_pack_that_is_not_the_pack_is_refused() {
        let mut sheets = pack();
        sheets[0] = sheet(2, 1);
        let borrowed: Vec<&Image> = sheets.iter().collect();
        assert!(
            stitch(Kind::Poison, &borrowed[..motions().len()]).is_none(),
            "a short sheet was accepted"
        );
        assert!(
            stitch(Kind::Poison, &[]).is_none(),
            "an empty pack was accepted"
        );
    }

    #[test]
    fn the_pack_is_toned_down_to_the_field_it_stands_in() {
        use crate::world::terrain::PALETTE;

        let brightest = |colour: [u8; 3]| *colour.iter().max().expect("three channels") as f32;
        let grass = PALETTE
            .iter()
            .map(|shade| brightest(*shade))
            .fold(0.0f32, f32::max);

        // The pack's white highlight, which is the loudest pixel in it.
        let toned = graded([255, 255, 255, 255], 0.0);
        assert!(
            brightest([toned[0], toned[1], toned[2]]) < grass * 1.25,
            "the highlight is still lit by a different sun"
        );

        for was in [
            [99, 201, 159, 255],
            [136, 198, 255, 255],
            [237, 170, 51, 255],
        ] {
            let now = graded(was, 0.0);
            let before = brightest([was[0], was[1], was[2]]);
            let after = brightest([now[0], now[1], now[2]]);
            assert!(after < before, "{was:?} came back no darker");
        }
    }

    #[test]
    fn grading_leaves_a_colour_the_colour_it_was() {
        // Toward its own grey, not grey: the hue and the direction of the shading survive.
        let green = graded([99, 201, 159, 255], 0.0);
        assert!(green[1] > green[2] && green[2] > green[0], "{green:?}");
        let blue = graded([86, 139, 181, 255], 0.0);
        assert!(blue[2] > blue[1] && blue[1] > blue[0], "{blue:?}");
        let fire = graded([237, 170, 51, 255], 0.0);
        assert!(fire[0] > fire[1] && fire[1] > fire[2], "{fire:?}");

        // Darker before is darker after, or the shading inverts somewhere.
        let lit = graded([152, 240, 191, 255], 0.0);
        let shade = graded([38, 69, 71, 255], 0.0);
        assert!(lit[1] > shade[1]);
    }

    #[test]
    fn grading_never_touches_an_edge() {
        // The pack draws hard edges; moving alpha would soften every outline.
        assert_eq!(graded([12, 34, 56, 0], 0.4)[3], 0);
        assert_eq!(graded([12, 34, 56, 255], 0.4)[3], 255);
        // A clear pixel stays exactly clear, or every frame gets a grey square behind it.
        assert_eq!(graded([0, 0, 0, 0], 0.4), [0, 0, 0, 0]);
    }

    /// Hue in degrees.
    fn hue_of(colour: [u8; 4]) -> f32 {
        let [r, g, b] = [colour[0] as f32, colour[1] as f32, colour[2] as f32];
        let most = r.max(g).max(b);
        let least = r.min(g).min(b);
        let span = most - least;
        if span == 0.0 {
            return 0.0;
        }
        let hue = if most == r {
            60.0 * (((g - b) / span) % 6.0)
        } else if most == g {
            60.0 * ((b - r) / span + 2.0)
        } else {
            60.0 * ((r - g) / span + 4.0)
        };
        (hue + 360.0) % 360.0
    }

    /// The three grasses and the dirt.
    const FIELD_HUES: (f32, f32) = (25.0, 125.0);

    #[test]
    fn the_poison_slime_comes_out_the_colour_of_the_field() {
        for was in [
            [81, 163, 138, 255],
            [99, 201, 159, 255],
            [152, 240, 191, 255],
        ] {
            let alone = hue_of(graded(was, 0.0));
            let pulled = hue_of(graded(was, Kind::Poison.kinship()));
            assert!(alone > FIELD_HUES.1, "{was:?} was already in the field");

            // Measured as progress toward the field rather than landing in it: an rgb mix is not a walk
            // along the hue circle, and a full pull would be camouflage.
            let was_off = alone - FIELD_HUES.1;
            let now_off = (pulled - FIELD_HUES.1).max(0.0);
            assert!(
                now_off < was_off * 0.65,
                "{was:?} went from {alone} to {pulled} degrees, which is barely a pull"
            );
            assert!(pulled > FIELD_HUES.0, "{was:?} came out brown");
        }
    }

    #[test]
    fn a_visitor_is_still_allowed_to_look_like_one() {
        // Nothing else in this world is blue but water; the pull must not make it green.
        let was = [86, 139, 181, 255];
        let pulled = graded(was, Kind::Demonic.kinship());
        assert!(pulled[2] > pulled[1], "the blue slime came out green");
        assert!(hue_of(pulled) > 170.0, "{pulled:?} is in the field's hues");

        let fire = graded([237, 170, 51, 255], Kind::Volcanic.kinship());
        assert!(fire[0] > fire[1] && fire[1] > fire[2], "{fire:?}");
    }

    #[test]
    fn each_kind_is_pulled_as_far_as_it_is_out_of_place() {
        assert!(Kind::Poison.kinship() > Kind::Demonic.kinship());
        assert!(Kind::Demonic.kinship() > Kind::Volcanic.kinship());
        assert!(Kind::Poison.kinship() < 1.0, "a slime made of grass");
    }

    #[test]
    fn no_slime_is_outlined_darker_than_the_field_is_drawn() {
        use crate::scenery::flora::STEM;

        // An outline darker than every nearby shadow is what gives a foreign sprite away.
        let ink = STEM.iter().map(|c| *c as f32).fold(0.0f32, f32::max) / 255.0;
        for was in [[38, 69, 71, 255], [23, 23, 48, 255], [0, 0, 0, 255]] {
            for kind in KINDS {
                let now = graded(was, kind.kinship());
                let darkest = now[..3].iter().map(|c| *c as f32).fold(0.0, f32::max) / 255.0;
                assert!(
                    darkest >= FLOOR - 0.01,
                    "{kind:?} draws {was:?} at {darkest}, under its own floor"
                );
                assert!(
                    darkest < ink,
                    "{kind:?} draws {was:?} at {darkest}, and the field's ink is {ink}"
                );
            }
        }
    }

    /// One cell of an atlas, with a blob `wide` pixels across whose lowest
    /// drawn row is `bottom`.
    fn cell_with(bottom: u32, wide: u32) -> Vec<u8> {
        let width = frame().x;
        let mut data = vec![0u8; (width * frame().y * 4) as usize];
        let left = (frame().x - wide) / 2;
        for y in (bottom.saturating_sub(4))..=bottom {
            for x in left..left + wide {
                data[((y * width + x) * 4 + 3) as usize] = 255;
            }
        }
        data
    }

    #[test]
    fn where_a_frame_meets_the_ground_is_read_off_the_frame() {
        let planted = stands(&cell_with(LAID.ground_row() as u32 - 1, 21), frame().x, 0);
        assert_eq!(planted.lift, 0.0);
        assert_eq!(planted.wide, 21.0);

        let squashed = stands(&cell_with(LAID.ground_row() as u32 - 1, 25), frame().x, 0);
        assert_eq!(squashed.lift, 0.0);
        assert!(squashed.wide > planted.wide);

        let hopping = stands(&cell_with(LAID.ground_row() as u32 - 4, 19), frame().x, 0);
        assert_eq!(hopping.lift, 3.0);

        // Art reaching below the line is still standing, not underground.
        let low = stands(&cell_with(LAID.ground_row() as u32 + 6, 19), frame().x, 0);
        assert_eq!(low.lift, 0.0);

        let empty = stands(
            &vec![0u8; (frame().x * frame().y * 4) as usize],
            frame().x,
            0,
        );
        assert_eq!(empty.wide, 0.0);
        assert_eq!(empty.lift, 0.0);
    }

    #[test]
    fn a_shadow_squashes_with_the_body_and_leaves_with_the_hop() {
        let planted = Ground {
            lift: 0.0,
            wide: 17.0,
        };
        let squashed = Ground {
            lift: 0.0,
            wide: 25.0,
        };
        let hopping = Ground {
            lift: AIRBORNE,
            wide: 19.0,
        };

        let (thin, whole) = shade_of(planted);
        let (fat, still_whole) = shade_of(squashed);
        assert!(fat > thin, "the shadow ignored the squash");
        assert_eq!(whole, 1.0);
        assert_eq!(still_whole, 1.0);

        let (small, faint) = shade_of(hopping);
        assert!(small < thin, "the shadow ignored the hop");
        assert!(faint < 1.0);
        assert!(faint >= AIRBORNE_FAINTEST);
        assert!(small > 0.0, "a slime in the air casts nothing at all");
    }

    #[test]
    fn a_slime_is_kept_out_of_a_trunk_the_way_the_player_is() {
        use crate::actor::solid::Blocking;

        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Hurt>()
            .add_message::<Struck>()
            .init_resource::<Solids>()
            .add_systems(PreUpdate, crate::actor::solid::index)
            .add_systems(Update, keep_out);

        let trunk = Blocking {
            half: Vec2::new(7.0, 4.0),
        };
        app.world_mut()
            .spawn((trunk, Transform::default(), GlobalTransform::default()));

        let mut roaming = Roaming::new(Vec2::new(1.0, 0.0), 1.0);
        roaming.goal = Some(Vec2::new(40.0, 0.0));
        let slime = app
            .world_mut()
            .spawn((
                Slime {
                    kind: Kind::Poison,
                    doing: Doing::Wandering,
                    facing: Facing::Front,
                    generation: 0,
                    size: 1.0,
                    cooling: Timer::from_seconds(*BETWEEN_SWINGS, TimerMode::Once),
                    landed: false,
                    settling: 0.0,
                },
                roaming,
            ))
            .id();

        app.update();
        let now = app.world().get::<Roaming>(slime).unwrap();
        let off = now.at / (trunk.half + Vec2::splat(CREATURE_FEET));
        assert!(
            off.length() >= 0.999,
            "the slime is still {:.2} inside the trunk",
            off.length()
        );
        assert!(
            now.goal.is_none(),
            "it is still pressing at the wood it just bounced off"
        );
    }

    #[test]
    fn a_slime_in_open_ground_is_left_where_it_stands() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Solids>()
            .add_systems(PreUpdate, crate::actor::solid::index)
            .add_systems(Update, keep_out);
        let mut roaming = Roaming::new(Vec2::new(500.0, -200.0), 1.0);
        roaming.goal = Some(Vec2::new(520.0, -200.0));
        let slime = app
            .world_mut()
            .spawn((
                Slime {
                    kind: Kind::Poison,
                    doing: Doing::Wandering,
                    facing: Facing::Front,
                    generation: 0,
                    size: 1.0,
                    cooling: Timer::from_seconds(*BETWEEN_SWINGS, TimerMode::Once),
                    landed: false,
                    settling: 0.0,
                },
                roaming,
            ))
            .id();
        app.update();
        let now = app.world().get::<Roaming>(slime).unwrap();
        assert_eq!(now.at, Vec2::new(500.0, -200.0));
        assert!(now.goal.is_some(), "it gave up on a walk nothing blocked");
    }

    #[test]
    fn a_chase_is_not_called_off_by_the_first_tree() {
        use crate::actor::solid::Blocking;

        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Solids>()
            .add_systems(PreUpdate, crate::actor::solid::index)
            .add_systems(Update, keep_out);
        app.world_mut().spawn((
            Blocking {
                half: Vec2::new(7.0, 4.0),
            },
            Transform::default(),
            GlobalTransform::default(),
        ));

        let mut roaming = Roaming::new(Vec2::new(1.0, 0.0), 1.0);
        roaming.goal = Some(Vec2::new(40.0, 0.0));
        let slime = app
            .world_mut()
            .spawn((
                Slime {
                    kind: Kind::Poison,
                    doing: Doing::Chasing,
                    facing: Facing::Front,
                    generation: 0,
                    size: 1.0,
                    cooling: Timer::from_seconds(*BETWEEN_SWINGS, TimerMode::Once),
                    landed: false,
                    settling: 0.0,
                },
                roaming,
            ))
            .id();
        app.update();
        let now = app.world().get::<Roaming>(slime).unwrap();
        assert_ne!(now.at, Vec2::new(1.0, 0.0), "it walked through the trunk");
        assert!(now.goal.is_some(), "it gave up the chase at a tree");
    }

    #[test]
    fn a_killed_slime_plays_its_whole_death_at_the_rate_it_was_drawn() {
        // `split` must run after `animate`, or a death is cleared a frame late.
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Hurt>()
            .add_message::<Struck>()
            .init_resource::<crate::world::route::Trails>()
            .init_resource::<crate::world::levels::Levels>()
            .init_resource::<crate::world::clock::Clock>()
            .add_systems(Update, (flinch, think, super::super::animate).chain());

        let cells = Kind::Poison.cells();
        let slime = app
            .world_mut()
            .spawn((
                Slime {
                    kind: Kind::Poison,
                    doing: Doing::Resting,
                    facing: Facing::Front,
                    generation: 0,
                    size: 1.0,
                    cooling: Timer::from_seconds(*BETWEEN_SWINGS, TimerMode::Once),
                    landed: false,
                    settling: 0.0,
                },
                Roaming::new(Vec2::ZERO, REST_SHORTEST),
                Playing::new(Kind::Poison.clip(Motion::Idle, Facing::Front), cells),
                Transform::default(),
                Sprite::default(),
                Dead,
            ))
            .id();

        let death = Kind::Poison.clip(Motion::Death, Facing::Front);
        let first = cells.first + death.row * LAID.columns();
        let mut seen = Vec::new();
        let mut elapsed = 0.0;
        while elapsed < 3.0 {
            tick(&mut app, 1.0 / 60.0);
            elapsed += 1.0 / 60.0;
            let index = app.world().get::<Playing>(slime).unwrap().index() as u32;
            if seen.last() != Some(&index) {
                seen.push(index);
            }
        }

        // A clip that ran off its row would show the next animation's cells.
        let wanted: Vec<u32> = (0..Kind::Poison.frames(Motion::Death))
            .map(|step| first + step)
            .collect();
        assert_eq!(seen, wanted, "the death did not play out frame by frame");

        let drawn = hold(Motion::Death) * Kind::Poison.frames(Motion::Death) as f32;
        assert!(drawn > 1.2, "a death is over in {drawn} seconds");
        assert!(drawn < 2.5, "a death drags on for {drawn} seconds");
        for motion in [Motion::Idle, Motion::Walk, Motion::Run] {
            assert!(
                hold(Motion::Death) > hold(motion),
                "the death is played at {motion:?}'s rate"
            );
        }
    }

    #[test]
    fn a_death_is_cleared_away_at_its_last_frame_and_not_before() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Hurt>()
            .add_message::<Struck>()
            .insert_resource(Slimes {
                sheets: Default::default(),
                layout: Handle::default(),
                shade: Handle::default(),
            })
            .init_resource::<crate::world::route::Trails>()
            .init_resource::<crate::world::levels::Levels>()
            .init_resource::<crate::world::clock::Clock>()
            .add_systems(
                Update,
                (flinch, think, super::super::animate, split).chain(),
            );

        let slime = app
            .world_mut()
            .spawn((
                Slime {
                    kind: Kind::Poison,
                    doing: Doing::Resting,
                    facing: Facing::Front,
                    generation: 0,
                    size: 1.0,
                    cooling: Timer::from_seconds(*BETWEEN_SWINGS, TimerMode::Once),
                    landed: false,
                    settling: 0.0,
                },
                Roaming::new(Vec2::ZERO, REST_SHORTEST),
                Playing::new(
                    Kind::Poison.clip(Motion::Idle, Facing::Front),
                    Kind::Poison.cells(),
                ),
                Transform::default(),
                Sprite::default(),
                Dead,
            ))
            .id();

        let death = hold(Motion::Death) * Kind::Poison.frames(Motion::Death) as f32 + LINGER;
        let mut elapsed = 0.0;
        while elapsed < death * 0.8 {
            tick(&mut app, 1.0 / 60.0);
            elapsed += 1.0 / 60.0;
        }
        assert!(
            app.world().get_entity(slime).is_ok(),
            "the body vanished {elapsed} seconds into a {death} second death"
        );

        while elapsed < death + 0.2 {
            tick(&mut app, 1.0 / 60.0);
            elapsed += 1.0 / 60.0;
        }
        assert!(
            app.world().get_entity(slime).is_err(),
            "the corpse is still standing after its death played out"
        );
    }

    /// Online the server puts a slime's pair out and sends them, so the
    /// death drawn here leaves nothing behind of its own: a second pair split
    /// off here would be slimes only this client could see.
    #[test]
    fn a_slime_the_server_killed_leaves_its_pair_to_the_server() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .insert_resource(crate::net::Online)
            .insert_resource(Slimes {
                sheets: Default::default(),
                layout: Handle::default(),
                shade: Handle::default(),
            })
            .add_systems(
                Update,
                (
                    crate::actor::fauna::follow_server::<Slime>,
                    super::super::animate,
                    split,
                )
                    .chain(),
            );

        let body = app
            .world_mut()
            .spawn(crate::actor::player::Velocity(Vec2::new(30.0, 0.0)))
            .id();
        let slime = app
            .world_mut()
            .spawn((
                ChildOf(body),
                Slime {
                    kind: Kind::Poison,
                    doing: Doing::Wandering,
                    facing: Facing::Front,
                    generation: 0,
                    size: 1.0,
                    cooling: Timer::from_seconds(*BETWEEN_SWINGS, TimerMode::Once),
                    landed: false,
                    settling: 0.0,
                },
                Roaming::new(Vec2::ZERO, REST_SHORTEST),
                Playing::new(
                    Kind::Poison.clip(Motion::Idle, Facing::Front),
                    Kind::Poison.cells(),
                ),
                Transform::default(),
                Sprite::default(),
                Dead,
            ))
            .id();

        let death = hold(Motion::Death) * Kind::Poison.frames(Motion::Death) as f32 + LINGER;
        let mut elapsed = 0.0;
        while elapsed < death + 0.2 {
            tick(&mut app, 1.0 / 60.0);
            elapsed += 1.0 / 60.0;
        }
        assert!(
            app.world().get_entity(slime).is_err(),
            "it never played its death out"
        );
        let left = app.world_mut().query::<&Slime>().iter(app.world()).count();
        assert_eq!(left, 0, "it put out a pair of its own beside the server's");
    }

    /// Online the server waits this long before putting out the pair, so a
    /// death drawn any longer has them standing beside a body still dying.
    #[test]
    fn a_death_is_drawn_through_in_the_time_the_server_waits() {
        for kind in KINDS {
            let death = hold(Motion::Death) * kind.frames(Motion::Death) as f32 + LINGER;
            assert!(
                (death - SLIME_COMES_APART).abs() < 1e-4,
                "{kind:?} takes {death}s to come apart, the server waits {SLIME_COMES_APART}s"
            );
        }
    }

    #[test]
    fn a_dead_slime_fades_out_rather_than_popping() {
        let mut slime = Slime {
            kind: Kind::Poison,
            doing: Doing::Dying,
            facing: Facing::Front,
            generation: 0,
            size: 1.0,
            cooling: Timer::from_seconds(*BETWEEN_SWINGS, TimerMode::Once),
            landed: false,
            settling: 0.0,
        };
        assert_eq!(slime.leaving(), 1.0, "it faded before it had finished");

        let mut last = 1.0;
        for step in 1..=8 {
            slime.settling = LINGER * step as f32 / 8.0;
            let left = slime.leaving();
            assert!(left < last, "it stopped fading at {}", slime.settling);
            last = left;
        }
        assert_eq!(last, 0.0, "it was still there when it was cleared away");

        // A flinching slime going translucent would read as dying.
        for doing in [
            Doing::Resting,
            Doing::Wandering,
            Doing::Chasing,
            Doing::Swinging,
            Doing::Flinching,
        ] {
            slime.doing = doing;
            slime.settling = LINGER;
            assert_eq!(slime.leaving(), 1.0, "{doing:?} faded");
        }
    }

    #[test]
    fn a_slime_notices_well_before_it_gives_up() {
        assert!(*NOTICE < *FORGET);
        assert!(*REACH < *NOTICE);
        // Something you can walk away from. See `player::Speeds`.
        assert!(*CHASE_SPEED < crate::actor::player::RUN_SPEED);
    }

    #[test]
    fn splitting_stops() {
        let mut alive = 1u32;
        let mut generation = 0u8;
        while slime_splits(generation) {
            alive *= SLIME_SPLIT_INTO as u32;
            generation += 1;
        }
        assert_eq!(alive, 4, "one slime leaves {alive} behind it");
        assert!(generation < 8, "the split never terminates");
    }

    #[test]
    fn a_slime_born_of_a_split_is_not_born_dead() {
        for kind in KINDS {
            for generation in 0..SLIME_GENERATIONS {
                let size = slime_size(generation);
                let stats = kind.stats().shrunk(size);
                assert!(stats.max_hp >= 1, "{kind:?} splits into nothing");
                assert!(stats.hit() >= 1, "{kind:?} splits into something harmless");
            }
        }
    }

    #[test]
    fn a_full_grown_slime_is_its_own_sheet() {
        for kind in KINDS {
            assert_eq!(kind.stats().shrunk(1.0), kind.stats());
        }
    }

    #[test]
    fn the_three_are_a_ladder_rather_than_three_of_the_same() {
        let health = |kind: Kind| kind.stats().max_hp;
        let hit = |kind: Kind| kind.stats().attack;
        assert!(health(Kind::Poison) < health(Kind::Demonic));
        assert!(health(Kind::Demonic) < health(Kind::Volcanic));
        assert!(hit(Kind::Poison) < hit(Kind::Demonic));
        assert!(hit(Kind::Demonic) < hit(Kind::Volcanic));
        for kind in KINDS {
            assert!(kind.stats().max_hp < crate::actor::player::PLAYER_STATS.max_hp);
        }
    }

    #[test]
    fn slimes_are_rarer_than_birds() {
        // Counted over the world rather than asserted on the constant, so a change in the scatter's
        // shape fails too.
        let mut found = 0;
        for y in 0..64 {
            for x in 0..64 {
                if slime_at(IVec2::new(x, y)).is_some() {
                    found += 1;
                }
            }
        }
        assert!(found < 12, "{found} slimes in four thousand tiles");
    }

    #[test]
    fn a_slime_can_be_pointed_at_until_it_comes_apart() {
        let mut slime = Slime {
            kind: Kind::Poison,
            doing: Doing::Resting,
            facing: Facing::Front,
            generation: 0,
            size: 1.0,
            cooling: Timer::from_seconds(*BETWEEN_SWINGS, TimerMode::Once),
            landed: false,
            settling: 0.0,
        };
        let quarry = slime.quarry().expect("a resting slime is a target");
        assert_eq!(quarry.name, "Poison Slime");
        assert!(quarry.top > 0.0 && quarry.wide > 0.0);

        // Or the cursor sticks to air where the parent used to be.
        slime.size = 0.5;
        let small = slime.quarry().expect("a small slime is still a target");
        assert!(small.top < quarry.top);
        assert!(small.wide < quarry.wide);

        slime.doing = Doing::Dying;
        assert!(slime.quarry().is_none(), "a corpse is offered as a target");
    }

    fn arena(away: Vec2) -> (App, Entity, Entity) {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Hurt>()
            .add_message::<Struck>()
            // The state machine waits on clips finishing, which needs `animate`.
            .init_resource::<crate::world::route::Trails>()
            .init_resource::<crate::world::levels::Levels>()
            .init_resource::<crate::world::clock::Clock>()
            .add_systems(Update, (flinch, think, super::super::animate).chain());

        let player = app
            .world_mut()
            .spawn((
                Player,
                // The world reacts to `Ours`, not `Player`; see `actor::party`.
                crate::actor::party::Ours,
                Transform::from_translation(away.extend(0.0)),
            ))
            .id();
        let mut cooling = Timer::from_seconds(*BETWEEN_SWINGS, TimerMode::Once);
        cooling.tick(std::time::Duration::from_secs_f32(*BETWEEN_SWINGS));
        let slime = app
            .world_mut()
            .spawn((
                Slime {
                    kind: Kind::Poison,
                    doing: Doing::Resting,
                    facing: Facing::Front,
                    generation: 0,
                    size: 1.0,
                    cooling,
                    landed: false,
                    settling: 0.0,
                },
                Roaming::new(Vec2::ZERO, REST_SHORTEST),
                Playing::new(
                    Kind::Poison.clip(Motion::Idle, Facing::Front),
                    Kind::Poison.cells(),
                ),
                Transform::default(),
                // `animate` writes the frame onto a sprite, so there has
                // to be one for it to write to.
                Sprite::default(),
            ))
            .id();
        (app, slime, player)
    }

    fn tick(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    fn doing(app: &App, slime: Entity) -> Doing {
        app.world().get::<Slime>(slime).unwrap().doing
    }

    /// Drained every tick: messages are double-buffered and cleared as the app runs.
    fn blows(app: &mut App) -> Vec<Hurt> {
        app.world_mut()
            .resource_mut::<bevy::ecs::message::Messages<Hurt>>()
            .drain()
            .collect()
    }

    fn swing_out(app: &mut App, frames: usize) -> Vec<Hurt> {
        let mut thrown = Vec::new();
        for _ in 0..frames {
            tick(app, hold(Motion::Attack));
            thrown.extend(blows(app));
        }
        thrown
    }

    #[test]
    fn a_slime_comes_for_a_player_who_walks_into_its_range() {
        let (mut app, slime, _) = arena(Vec2::new(*NOTICE - 10.0, 0.0));
        tick(&mut app, 0.05);
        assert_eq!(doing(&app, slime), Doing::Chasing);

        let was = app.world().get::<Roaming>(slime).unwrap().at;
        tick(&mut app, 0.1);
        let now = app.world().get::<Roaming>(slime).unwrap().at;
        assert!(now.x > was.x, "it noticed and stayed where it was");
        assert_eq!(
            app.world().get::<Slime>(slime).unwrap().facing,
            Facing::Right,
            "it is chasing backwards"
        );
    }

    #[test]
    fn a_player_out_of_range_is_left_alone() {
        let (mut app, slime, _) = arena(Vec2::new(*FORGET + 50.0, 0.0));
        tick(&mut app, 0.05);
        assert!(
            matches!(doing(&app, slime), Doing::Resting | Doing::Wandering),
            "it is chasing something it cannot see"
        );
    }

    /// The server holds a slime's blow for the windup the row gives; the art
    /// has to land it on the same beat.
    #[test]
    fn the_swing_lands_on_the_beat_the_server_keeps() {
        for kind in [Kind::Poison, Kind::Demonic, Kind::Volcanic] {
            let drawn = kind.lands_on() as f32 * hold(Motion::Attack);
            assert!((drawn - kind.fighter().windup).abs() < 1e-5, "{kind:?}");
        }
    }

    #[test]
    fn a_slime_in_reach_swings_and_the_blow_lands_once() {
        let (mut app, slime, player) = arena(Vec2::new(*REACH - 4.0, 0.0));
        tick(&mut app, 0.05);
        assert_eq!(doing(&app, slime), Doing::Swinging);

        // One swing's frames only, so the next swing is not counted as a second landing.
        let thrown = swing_out(&mut app, Kind::Poison.frames(Motion::Attack) as usize + 2);
        let landed: Vec<&Hurt> = thrown.iter().filter(|blow| blow.target == player).collect();
        assert_eq!(landed.len(), 1, "one swing landed {} times", landed.len());
        assert_eq!(landed[0].amount, Kind::Poison.stats().hit());
        assert_eq!(landed[0].from, Some(slime));
        assert!(landed[0].guarded, "its blow ignores the recovery window");
    }

    #[test]
    fn stepping_out_of_a_swing_is_a_swing_that_misses() {
        let (mut app, slime, player) = arena(Vec2::new(*REACH - 4.0, 0.0));
        tick(&mut app, 0.05);
        assert_eq!(doing(&app, slime), Doing::Swinging);

        app.world_mut()
            .entity_mut(player)
            .insert(Transform::from_xyz(*NOTICE, 0.0, 0.0));
        let thrown = swing_out(&mut app, Kind::Poison.frames(Motion::Attack) as usize + 2);
        assert!(
            !thrown.iter().any(|blow| blow.target == player),
            "a swing followed the player across the field"
        );
    }

    #[test]
    fn a_blow_that_got_through_interrupts_whatever_it_was_doing() {
        let (mut app, slime, player) = arena(Vec2::new(*REACH - 4.0, 0.0));
        tick(&mut app, 0.05);
        assert_eq!(doing(&app, slime), Doing::Swinging);

        app.world_mut().write_message(Struck {
            who: slime,
            from: Some(player),
            amount: 3,
        });
        tick(&mut app, 0.02);
        assert_eq!(doing(&app, slime), Doing::Flinching);

        for _ in 0..12 {
            tick(&mut app, hold(Motion::Hurt));
        }
        assert_ne!(doing(&app, slime), Doing::Flinching);
    }

    #[test]
    fn a_dead_slime_stops_what_it_was_doing_and_dies() {
        let (mut app, slime, _) = arena(Vec2::new(*REACH - 4.0, 0.0));
        tick(&mut app, 0.05);
        assert_eq!(doing(&app, slime), Doing::Swinging);

        app.world_mut().entity_mut(slime).insert(Dead);
        tick(&mut app, 0.02);
        assert_eq!(doing(&app, slime), Doing::Dying);

        app.world_mut().write_message(Struck {
            who: slime,
            from: None,
            amount: 2,
        });
        tick(&mut app, 0.02);
        assert_eq!(doing(&app, slime), Doing::Dying);
    }

    #[test]
    fn a_dying_slime_swings_at_nobody() {
        let (mut app, slime, player) = arena(Vec2::new(*REACH - 4.0, 0.0));
        app.world_mut().entity_mut(slime).insert(Dead);
        let mut thrown = Vec::new();
        for _ in 0..24 {
            tick(&mut app, hold(Motion::Death));
            thrown.extend(blows(&mut app));
        }
        assert!(!thrown.iter().any(|blow| blow.target == player));
    }
}
