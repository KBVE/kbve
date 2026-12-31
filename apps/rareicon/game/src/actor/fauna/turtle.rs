//! Box turtles: they wander, shut their shell when someone comes near, and snap
//! only once hit (see `RILED`). The shell's armour is lent only while shut
//! (see [`plate`]). There is no row for coming out, so an opening turtle just
//! stands up. After dark they sleep in the shell, which `actor::dozing` draws
//! the z's over: alone off the clock, online off what the server says (see
//! [`follow_sleep`]).

use crate::iso::Sprite;
use bevy::prelude::*;

use crate::GameSet;
use crate::actor::dozing::Dozing;
use crate::actor::fauna::art::Rig;
use crate::actor::fauna::{Afoot, Clip, Gone, Playing, Quarry, Roaming, graded};
use crate::actor::memao::Facing;
use crate::actor::player::Player;
use crate::actor::shadow::{self, Caster, Lit, ShadowArt, ShadowMaterial, Silhouette};
use crate::actor::solid::{Solids, Stands};
use crate::actor::stats::Embody;
use crate::actor::vitals::{Armor, Dead, Hurt, Struck};
use crate::input::{Action, Bindings};
use crate::scenery::flora::sort_z_at;
use crate::scenery::harvest::{Focus, What};
use crate::world::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
use crate::world::daylight::TimeOfDay;
use crate::world::scatter::{Scatter, Spread, centred_on};
use crate::world::terrain::hash;
use rareicon_world::art::Motion;
use rareicon_world::clock::is_night;
use rareicon_world::fauna::CREATURE_FEET;

pub(crate) static ART: rareicon_world::live::Made<Rig> =
    rareicon_world::live::Made::new(|| Rig::of("box-turtle"));

/// Measured off the shell rather than the widest frame, whose splayed legs span
/// 27 pixels and would claim ground nobody would call turtle.
pub(crate) const TURTLE_TOP: f32 = 17.0;

/// And how tall it is once it is actually in the shell, read off the hide
/// row's last frame.
///
/// Four pixels under [`TURTLE_TOP`], which is the standing height the target
/// marker wants. Hanging the sleep bubble off that one left its trail
/// floating over the shell rather than rising off it.
const TUCKED_TOP: f32 = 13.0;
const TURTLE_HALF: f32 = 9.0;

/// The shared contact pool is cut to the player's 11-pixel boots; a shell is 17.
const POOL_SPREAD: f32 = 1.5;

fn clip(motion: Motion, facing: Facing) -> Clip {
    ART.clip(motion, facing)
}

/// There is no idle row: its row stands it on the walk's first frame.
fn standing(facing: Facing) -> Clip {
    ART.clip(Motion::Idle, facing)
}

pub use rareicon_world::sheet::TURTLE as TURTLE_STATS;

pub use rareicon_world::fight::SHELL_ARMOR;

/// Taken from [`TURTLE_STATS`], as the worm's bite is.
pub static SNAP_HURTS: rareicon_world::live::Made<u32> =
    rareicon_world::live::Made::new(|| TURTLE_STATS.hit());

/// How far from the middle of its tile a turtle may sit, in world units.
const JITTER: f32 = 5.0;

/// How many chunks out from the player turtles are kept.
const TURTLE_RADIUS: i32 = 1;

static FIGHTER: rareicon_world::live::Made<rareicon_world::fight::Fighter> =
    rareicon_world::live::Made::new(|| {
        rareicon_world::sheet::NpcId::of("box-turtle")
            .fighter()
            .expect("a turtle that cannot snap")
    });

/// Hysteresis, as with the worm and the slime: a single range walked on its
/// edge would open and shut the shell several times a second.
static NOTICE: rareicon_world::live::Made<f32> = rareicon_world::live::Made::new(|| {
    rareicon_world::sheet::NpcId::of("box-turtle")
        .fighter()
        .expect("a turtle that cannot snap")
        .aggro
});
static FORGET: rareicon_world::live::Made<f32> = rareicon_world::live::Made::new(|| {
    rareicon_world::sheet::NpcId::of("box-turtle")
        .fighter()
        .expect("a turtle that cannot snap")
        .leash
});

/// About the shell's width; a turtle does not lunge.
static SNAP_RANGE: rareicon_world::live::Made<f32> = rareicon_world::live::Made::new(|| {
    rareicon_world::sheet::NpcId::of("box-turtle")
        .fighter()
        .expect("a turtle that cannot snap")
        .reach
});

/// Seconds a turtle stays willing to snap after being hit.
static RILED: rareicon_world::live::Made<f32> = rareicon_world::live::Made::new(|| {
    rareicon_world::sheet::NpcId::of("box-turtle")
        .fighter()
        .expect("a turtle that cannot snap")
        .riled_for
        .unwrap_or_default()
});

/// Seconds between snaps.
static BETWEEN_SNAPS: rareicon_world::live::Made<f32> = rareicon_world::live::Made::new(|| {
    rareicon_world::sheet::NpcId::of("box-turtle")
        .fighter()
        .expect("a turtle that cannot snap")
        .every
});

/// Eat-row frame the snap lands on, where the head is furthest out.
fn snap_lands() -> u32 {
    ART.lands(Motion::Eat)
}

/// How fast it wanders, in world units a second.
const WANDER_SPEED: f32 = 8.0;

/// Rolled per turtle so a patch does not graze in unison.
const GRAZE_SHORTEST: f32 = 4.0;
const GRAZE_LONGEST: f32 = 11.0;

const WANDER_REACH: f32 = 26.0;
const REST_SHORTEST: f32 = 2.5;
const REST_LONGEST: f32 = 7.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Doing {
    Standing,
    Walking,
    /// The hide row, parked on its last frame; whether it has finished is
    /// [`Playing::done`].
    Hiding,
    Grazing,
    /// The eat row again: a snap is the same jaw doing the same thing.
    Snapping,
    /// Dead: the hide row held on its last frame, which is the death pose.
    Shut,
    /// Night: the same shell as [`Doing::Hiding`], held until dawn or until
    /// something comes close enough to be worth waking up for.
    Sleeping,
}

#[derive(Component)]
pub struct Turtle {
    doing: Doing,
    facing: Facing,
    cooling: Timer,
    /// Only ever started by a blow; finished means calm. See `RILED`.
    riled: Timer,
    grazing: Timer,
    /// So one snap lands once however many ticks sit on the landing frame.
    landed: bool,
    /// Tracked so the lent armour is taken back exactly once.
    plated: bool,
}

impl Turtle {
    /// Any live turtle, shut included, or a defending turtle could never be killed.
    pub fn quarry(&self, dead: bool) -> Option<Quarry> {
        (!dead).then_some(Quarry {
            top: TURTLE_TOP,
            wide: TURTLE_HALF,
            name: "Box Turtle",
        })
    }

    /// Only once the hide row has run out, so the marker does not rename it
    /// mid-animation.
    pub fn shell(&self, dead: bool, shut: bool) -> Option<Quarry> {
        (dead && shut).then_some(Quarry {
            top: TURTLE_TOP,
            wide: TURTLE_HALF,
            name: "Turtle Shell",
        })
    }
}

/// A message rather than a bag write: `scenery::spoils` decides the worth, and
/// later a server confirms it.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Carved {
    #[allow(dead_code, reason = "carried for a server to check; nothing does yet")]
    pub at: Vec2,
    /// The tile the world generated it on, which is what the server names it
    /// by. See `bird::Collected::born`.
    #[cfg_attr(not(feature = "net"), allow(dead_code, reason = "offline nobody asks"))]
    pub born: IVec2,
}

/// The contact half of the shadow; the other half is a [`Silhouette`].
#[derive(Component)]
struct Shade;

/// What is seen of a turtle, brain or none, so its shadows follow the body:
/// the museum's turtle has no [`Turtle`].
#[derive(Component)]
struct Shell;

#[derive(Component, Default)]
struct Turtled;

impl Scatter for Turtled {
    const RADIUS: i32 = TURTLE_RADIUS;
}

#[derive(Resource)]
#[cfg_attr(test, derive(Default))]
pub struct Turtles {
    image: Handle<Image>,
    layout: Handle<TextureAtlasLayout>,
    /// One cell of this sheet, from the shared [`shadow::ShadowQuads`] store.
    quad: Handle<Mesh>,
}

/// Held until [`grade_sheet`] has had it; images load off-thread.
#[derive(Resource)]
struct RawTurtles(Handle<Image>);

/// A tenth, the smallest any creature takes: a turtle is already the earth's
/// browns and only needs the loudness taken off.
const KINSHIP: f32 = 0.10;

pub struct TurtlePlugin;

impl Plugin for TurtlePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Spread<Turtled>>()
            .add_message::<Carved>()
            .add_systems(Startup, load_sheet)
            .add_systems(Update, grade_sheet.run_if(resource_exists::<RawTurtles>))
            .add_systems(
                Update,
                // `shut` first, so a blow landed this frame closes the shell before `think` runs.
                (shut, think, plate, keep_out)
                    .chain()
                    .in_set(GameSet::Movement)
                    .run_if(not(resource_exists::<crate::net::Online>))
                    .run_if(not(crate::museum::open)),
            )
            // With the other key presses, so the focus it reads is this frame's.
            .add_systems(Update, collect.in_set(GameSet::Input))
            .add_systems(
                Update,
                (draw, lay_shadows)
                    .chain()
                    .in_set(GameSet::Present)
                    .run_if(resource_exists::<Turtles>),
            )
            .add_systems(
                Update,
                stream_turtles
                    .in_set(GameSet::Streaming)
                    .run_if(not(resource_exists::<crate::net::Online>))
                    .run_if(resource_exists::<Turtles>)
                    .run_if(not(crate::museum::open)),
            )
            // The other half of the pair above: what `think` decides alone,
            // the wire decides online.
            .add_systems(
                Update,
                super::follow_server::<Turtle>
                    .in_set(GameSet::Movement)
                    .run_if(resource_exists::<crate::net::Online>)
                    .run_if(resource_exists::<Turtles>),
            )
            // Whoever decided the sleep, this is what draws the z's over it.
            .add_systems(Update, dream.in_set(GameSet::Present))
            // Whoever decided the state, this draws it. Registered for both,
            // which is the point: a state decided in one mode and drawn in the
            // other is a turtle in the pose it spawned holding.
            .add_systems(
                Update,
                super::draw_state::<Turtle>
                    .in_set(GameSet::Present)
                    .before(draw)
                    .run_if(resource_exists::<Turtles>),
            );

        // The wire's half of the pair `think` is the other half of. Its own
        // registration rather than a link in the chain above, because without
        // the `net` feature there is no `Asleep` to read.
        #[cfg(feature = "net")]
        app.add_systems(
            Update,
            follow_shell
                .in_set(GameSet::Movement)
                .before(super::follow_server::<Turtle>)
                .run_if(resource_exists::<crate::net::Online>)
                .run_if(resource_exists::<Turtles>),
        );

        // The snaps the server throws, drawn; `think` throws them alone.
        #[cfg(feature = "net")]
        app.add_systems(
            Update,
            crate::actor::afoot::follow_strikes::<Turtle>
                .in_set(GameSet::Movement)
                .after(super::follow_server::<Turtle>)
                .run_if(resource_exists::<crate::net::Online>)
                .run_if(resource_exists::<Turtles>),
        );
    }
}

fn load_sheet(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(RawTurtles(assets.load(ART.sheet())));
}

/// Runs until the image loads; without the file no `Turtles` is ever inserted.
/// Grades a new image, since repainting the loaded asset would change it for
/// every user and be undone on reload.
fn grade_sheet(
    mut commands: Commands,
    raw: Res<RawTurtles>,
    mut images: ResMut<Assets<Image>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut quads: ResMut<shadow::ShadowQuads>,
) {
    let Some(sheet) = images.get(&raw.0) else {
        return;
    };
    let Some(made) = graded_sheet(sheet) else {
        warn!("the turtle sheet has no pixels to read; there will be no turtles");
        commands.remove_resource::<RawTurtles>();
        return;
    };
    let image = images.add(made);
    crate::dev::reload::remade(
        &mut commands,
        std::slice::from_ref(&raw.0),
        &image,
        |sheets| graded_sheet(sheets[0]),
    );

    commands.insert_resource(Turtles {
        image,
        layout: layouts.add(ART.grid()),
        // No foot correction, unlike the player's: the ground row was measured off this sheet.
        quad: quads.of(&mut meshes, ART.frame().y, ART.ground_row() as u32),
    });
    commands.remove_resource::<RawTurtles>();
}

fn graded_sheet(sheet: &Image) -> Option<Image> {
    let mut made = sheet.clone();
    for pixel in made.data.as_mut()?.as_chunks_mut::<4>().0 {
        *pixel = graded(*pixel, KINSHIP);
    }
    Some(made)
}

/// A cell's texture coordinates (origin `xy`, size `zw`), for the shadow
/// shader, which samples the texture rather than the atlas.
fn cell_uv(index: usize) -> Vec4 {
    let columns = ART.columns() as f32;
    let rows = ART.rows() as f32;
    Vec4::new(
        (index % ART.columns() as usize) as f32 / columns,
        (index / ART.columns() as usize) as f32 / rows,
        1.0 / columns,
        1.0 / rows,
    )
}

/// A pure function of the tile so server and client agree. Never on water.
pub use rareicon_world::fauna::turtle_at;

fn sits_at(tile: IVec2) -> Vec2 {
    let middle = tile.as_vec2() * TILE_SIZE as f32 + Vec2::splat(TILE_SIZE as f32 / 2.0);
    let roll = hash(tile + IVec2::new(1229, 8663));
    let off = Vec2::new(
        (roll % 1000) as f32 / 1000.0 - 0.5,
        ((roll / 1000) % 1000) as f32 / 1000.0 - 0.5,
    );
    middle + off * 2.0 * JITTER
}

fn turtles_in(coord: ChunkCoord, gone: &Gone) -> Vec<Vec2> {
    let origin = coord.origin_tile();
    (0..CHUNK_TILES as i32)
        .flat_map(|row| (0..CHUNK_TILES as i32).map(move |column| IVec2::new(column, row)))
        .map(|offset| origin + offset)
        .filter(|tile| !gone.0.contains(tile))
        .filter(|tile| turtle_at(*tile))
        .map(sits_at)
        .collect()
}

fn rest_for(roaming: &mut Roaming) -> f32 {
    REST_SHORTEST + roaming.roll() * (REST_LONGEST - REST_SHORTEST)
}

fn stream_turtles(
    mut commands: Commands,
    gone: Res<Gone>,
    turtles: Res<Turtles>,
    art: Option<Res<ShadowArt>>,
    mut inks: ResMut<Assets<ShadowMaterial>>,
    mut spread: ResMut<Spread<Turtled>>,
    player: Query<&Transform, With<Player>>,
) {
    let Some(centre) = centred_on(&player) else {
        return;
    };

    spread.around(&mut commands, centre, |commands, coord, parent| {
        for at in turtles_in(coord, &gone) {
            let mut roaming = Roaming::new(at, REST_SHORTEST);
            let wait = rest_for(&mut roaming);
            roaming.next = Timer::from_seconds(wait, TimerMode::Once);
            spawn(
                commands,
                &turtles,
                art.as_deref(),
                &mut inks,
                parent,
                at,
                roaming,
            );
        }
    });
}

/// Plays what the turtle's state says, where that state owns a clip.
///
/// `wander` decides the state and plays it in one breath; everything else goes
/// through `fauna::draw_state`, which asks the same question of the same
/// answer.
fn play_state(turtle: &Turtle, playing: &mut Playing) {
    if let Some(clip) = turtle.clip() {
        playing.play(clip);
    }
}

/// Below this a turtle is standing still; well under the server's amble.
const STIRRING: f32 = 1.0;

/// Which way a turtle points and whether it is walking, read off the velocity
/// the server sent -- and the clip that follows from it.
///
/// Hiding, snapping and being shut are left alone, for the reason the slime's
/// gives: they say what happened to the turtle rather than where it is headed,
/// and each is played through a transition that cares whether the clip
/// restarts or holds its last frame.
impl Afoot for Turtle {
    fn slain(&mut self, playing: &mut Playing, _delta: f32) {
        if self.doing == Doing::Shut {
            return;
        }
        let already = matches!(self.doing, Doing::Hiding | Doing::Sleeping);
        self.doing = Doing::Shut;
        let hide = clip(Motion::Hide, self.facing);
        match already {
            // Carried on rather than restarted, or a turtle killed in its shell pops
            // open to shut again.
            true => playing.enter(hide, 0),
            false => playing.play(hide),
        }
    }

    fn afoot(&mut self, going: Vec2, _delta: f32) {
        if matches!(
            self.doing,
            Doing::Hiding | Doing::Snapping | Doing::Shut | Doing::Sleeping
        ) {
            return;
        }
        self.doing = match going.length_squared() > STIRRING * STIRRING {
            true => Doing::Walking,
            false => Doing::Standing,
        };
        if let Some(facing) = Facing::of(going, self.facing) {
            self.facing = facing;
        }
    }

    fn clip(&self) -> Option<Clip> {
        match self.doing {
            Doing::Walking => Some(clip(Motion::Walk, self.facing)),
            Doing::Standing => Some(standing(self.facing)),
            // Owned by the transition that set them.
            _ => None,
        }
    }

    fn facing(&self) -> Facing {
        self.facing
    }

    fn strike(&mut self, facing: Facing, playing: &mut Playing) {
        self.facing = facing;
        self.doing = Doing::Snapping;
        // The server has already landed it; this only draws it.
        self.landed = true;
        playing.restart(clip(Motion::Eat, self.facing));
    }

    fn settle(&mut self, playing: &Playing) {
        if self.doing == Doing::Snapping && playing.done() {
            self.doing = Doing::Standing;
        }
    }
}

pub fn spawn(
    commands: &mut Commands,
    turtles: &Turtles,
    art: Option<&ShadowArt>,
    inks: &mut Assets<ShadowMaterial>,
    parent: Entity,
    at: Vec2,
    roaming: Roaming,
) {
    let mut cooling = Timer::from_seconds(*BETWEEN_SNAPS, TimerMode::Once);
    // Born ready, so a turtle hit on its first frame does not owe its attacker a wait.
    cooling.tick(std::time::Duration::from_secs_f32(*BETWEEN_SNAPS));

    // Born calm: only a blow riles it.
    let mut riled = Timer::from_seconds(*RILED, TimerMode::Once);
    riled.tick(std::time::Duration::from_secs_f32(*RILED));

    let turtle = commands
        .spawn((
            ChildOf(parent),
            Turtle {
                doing: Doing::Standing,
                facing: Facing::Front,
                cooling,
                riled,
                grazing: Timer::from_seconds(GRAZE_SHORTEST, TimerMode::Once),
                landed: false,
                plated: false,
            },
            roaming,
            rareicon_world::sheet::NpcId::of("box-turtle").bundle(),
            body(turtles, at),
        ))
        .id();
    shade(commands, turtles, art, inks, turtle);
}

/// The pool and the silhouette under a turtle's [`body`], laid by
/// [`lay_shadows`].
pub(crate) fn shade(
    commands: &mut Commands,
    turtles: &Turtles,
    art: Option<&ShadowArt>,
    inks: &mut Assets<ShadowMaterial>,
    turtle: Entity,
) {
    let clip = standing(Facing::Front);
    if let Some(art) = art {
        let pool = commands
            .spawn((ChildOf(turtle), Shade, shadow::pool_bundle(art, Vec2::ZERO)))
            .id();
        // Scaled after spawning: `pool_bundle` already has a `Transform`, and a bundle
        // with two of one component panics at spawn.
        commands.entity(pool).insert(
            Transform::from_xyz(0.0, 0.0, shadow::POOL_Z).with_scale(Vec3::new(
                POOL_SPREAD,
                POOL_SPREAD,
                1.0,
            )),
        );
    }

    // The lean is in the shader; this transform only places the feet.
    commands.spawn((
        ChildOf(turtle),
        Silhouette,
        shadow::Shape(turtles.quad.clone()),
        shadow::Ink(inks.add(ShadowMaterial {
            ink: shadow::ink(),
            cell: cell_uv((ART.cells().first + clip.row * ART.columns()) as usize),
            throw: Lit::default().throw.extend(0.0).extend(0.0),
            sheet: turtles.image.clone(),
        })),
        Transform::from_xyz(0.0, 0.0, shadow::SILHOUETTE_Z),
        // `iso::shadow` draws only a silhouette that can be seen.
        Visibility::Inherited,
    ));
}

/// What is seen of a turtle, without what it does: the museum stands this on
/// a plinth.
pub(crate) fn body(turtles: &Turtles, at: Vec2) -> impl Bundle {
    let clip = standing(Facing::Front);
    (
        Shell,
        Playing::new(clip, ART.cells()),
        Sprite {
            image: turtles.image.clone(),
            texture_atlas: Some(TextureAtlas {
                layout: turtles.layout.clone(),
                index: (ART.cells().first + clip.row * ART.columns()) as usize,
            }),
            ..default()
        },
        ART.foot(),
        Transform::from_translation(at.extend(sort_z_at(at.y))),
        // Lit by the same rule as the player and the slimes.
        (Caster, Lit::default()),
    )
}

/// Off [`Struck`] rather than [`Hurt`], so a guarded blow is not felt. This is
/// the flinch; the sheet has no hurt row.
fn shut(mut landed: MessageReader<Struck>, mut turtles: Query<(&mut Turtle, &mut Playing)>) {
    for blow in landed.read() {
        let Ok((mut turtle, mut playing)) = turtles.get_mut(blow.who) else {
            continue;
        };
        if turtle.doing == Doing::Shut {
            continue;
        }
        // The only thing that makes a turtle willing to snap.
        turtle.riled.reset();
        // Already shutting: restarting the retraction on every blow makes the shell flap.
        if turtle.doing == Doing::Hiding {
            continue;
        }
        // Woken by the blow, but it is in the shell already; replaying the
        // retraction would pop it out to pull it back in.
        if turtle.doing == Doing::Sleeping {
            turtle.doing = Doing::Hiding;
            continue;
        }
        turtle.doing = Doing::Hiding;
        turtle.landed = false;
        playing.play(clip(Motion::Hide, turtle.facing));
    }
}

type Thinking = (
    Entity,
    &'static mut Turtle,
    &'static mut Roaming,
    &'static mut Playing,
    Option<&'static Dead>,
);

fn think(
    time: Res<Time>,
    clock: Res<TimeOfDay>,
    world: Res<crate::world::clock::Clock>,
    mut blows: MessageWriter<Hurt>,
    mut turtles: Query<Thinking>,
    // Anybody on our side, not just the player; see `actor::party::nearest`.
    ours: crate::actor::party::Standing,
) {
    let delta = time.delta_secs();

    for (who, mut turtle, mut roaming, mut playing, dead) in &mut turtles {
        let hunted = crate::actor::party::nearest(roaming.at, &ours);
        let quarry = hunted.map(|(_, at)| at);
        // Death beats everything, including a snap under way.
        if dead.is_some() {
            roaming.goal = None;
            turtle.slain(&mut playing, delta);
            continue;
        }

        turtle.cooling.tick(time.delta());
        turtle.riled.tick(time.delta());

        let away = quarry.map(|at| at.distance(roaming.at));

        if turtle.doing == Doing::Snapping {
            snap(&mut turtle, &playing, who, roaming.at, hunted, &mut blows);
            if playing.done() {
                // Held on the hide's last frame: it is already tucked in, and replaying
                // the retraction would pop it out first.
                turtle.doing = Doing::Hiding;
                playing.hold(clip(Motion::Hide, turtle.facing));
            }
            continue;
        }

        let hiding = matches!(turtle.doing, Doing::Hiding | Doing::Sleeping);
        // Hysteresis; see `NOTICE`.
        let threatened = match away {
            Some(away) => match hiding {
                true => away <= *FORGET,
                false => away <= *NOTICE,
            },
            None => false,
        };

        match (threatened, quarry) {
            (true, Some(quarry)) => {
                roaming.goal = None;
                // Awake now, whatever the hour; it is in the shell either way.
                if turtle.doing == Doing::Sleeping {
                    turtle.doing = Doing::Hiding;
                }
                if !hiding {
                    // Facing is set only as it shuts; turning later would replay the retraction.
                    turtle.facing = Facing::toward(quarry - roaming.at, turtle.facing);
                    turtle.doing = Doing::Hiding;
                    playing.play(clip(Motion::Hide, turtle.facing));
                    continue;
                }

                // Shut, it still turns to keep the player in front, by parking the new
                // facing's row on its last frame rather than replaying the retraction.
                let facing = Facing::toward(quarry - roaming.at, turtle.facing);
                if playing.done() && facing != turtle.facing {
                    turtle.facing = facing;
                    playing.hold(clip(Motion::Hide, facing));
                }

                // Snaps only if riled, which only a blow does, and only once fully shut.
                let close = away.is_some_and(|away| away <= *SNAP_RANGE);
                if close
                    && !turtle.riled.is_finished()
                    && playing.done()
                    && turtle.cooling.is_finished()
                {
                    turtle.doing = Doing::Snapping;
                    turtle.landed = false;
                    turtle.cooling.reset();
                    playing.restart(clip(Motion::Eat, turtle.facing));
                }
            }
            _ => match is_night(clock.clock) {
                true => doze(&mut turtle, &mut roaming, &mut playing),
                // There is no row for coming out, so it just stands up.
                false => {
                    if turtle.doing == Doing::Sleeping {
                        turtle.doing = Doing::Standing;
                    }
                    wander(
                        &mut turtle,
                        &mut roaming,
                        &mut playing,
                        time.delta(),
                        delta,
                        world.0,
                    )
                }
            },
        }
    }
}

/// Once per snap, however many ticks hold the landing frame.
fn snap(
    turtle: &mut Turtle,
    playing: &Playing,
    who: Entity,
    from: Vec2,
    hunted: Option<(Entity, Vec2)>,
    blows: &mut MessageWriter<Hurt>,
) {
    if turtle.landed || playing.frame() < snap_lands() {
        return;
    }
    turtle.landed = true;

    let Some((target, at)) = hunted else {
        return;
    };
    // Stepping out of a snap already under way makes it miss.
    if !FIGHTER.lands(rareicon_world::structures::apart(
        at,
        from,
        crate::iso::now(),
    )) {
        return;
    }
    blows.write(Hurt {
        target,
        amount: *SNAP_HURTS,
        from: Some(who),
        guarded: true,
        soaked: true,
    });
}

/// Into the shell and left there. A turtle that was already shutting carries
/// on: [`Playing::play`] of the clip already running is a no-op.
fn doze(turtle: &mut Turtle, roaming: &mut Roaming, playing: &mut Playing) {
    roaming.goal = None;
    if turtle.doing == Doing::Sleeping {
        return;
    }
    turtle.doing = Doing::Sleeping;
    playing.play(clip(Motion::Hide, turtle.facing));
}

/// What the server says about a turtle's shell, online, where neither the hour
/// nor who is near is ours to rule on: two clients each deciding for
/// themselves would be two clients that can disagree, which is the whole
/// reason creatures are replicated. Hiding from somebody wins over sleeping,
/// as `think` wakes a sleeper that is threatened.
///
/// Before `follow_server`, which leaves [`Doing::Sleeping`] and
/// [`Doing::Hiding`] alone once they are set.
#[cfg(feature = "net")]
fn follow_shell(
    shells: Query<
        (Has<mmorpg_net::dim2::Asleep>, Has<mmorpg_net::dim2::Tucked>),
        With<mmorpg_net::dim2::Beast>,
    >,
    mut turtles: Query<(&mut Turtle, &mut Playing, &ChildOf)>,
) {
    for (mut turtle, mut playing, hung_from) in &mut turtles {
        let Ok((asleep, tucked)) = shells.get(hung_from.parent()) else {
            continue;
        };
        match (tucked, asleep, turtle.doing) {
            // A corpse is already on the hide row's last frame and stays there.
            (_, _, Doing::Shut) => {}
            // Woken in the shell it is already in.
            (true, _, Doing::Sleeping) => turtle.doing = Doing::Hiding,
            (true, _, Doing::Standing | Doing::Walking | Doing::Grazing) => {
                turtle.doing = Doing::Hiding;
                playing.play(clip(Motion::Hide, turtle.facing));
            }
            (true, ..) => {}
            (false, true, doing) if doing != Doing::Sleeping => {
                turtle.doing = Doing::Sleeping;
                playing.play(clip(Motion::Hide, turtle.facing));
            }
            // There is no row for coming out, so it just stands up.
            (false, false, Doing::Sleeping | Doing::Hiding) => turtle.doing = Doing::Standing,
            _ => {}
        }
    }
}

/// [`Dozing`] follows the state rather than every transition remembering to
/// set it, the same shape as [`plate`].
fn dream(mut commands: Commands, turtles: Query<(Entity, &Turtle, Has<Dozing>)>) {
    for (who, turtle, dozing) in &turtles {
        match (turtle.doing == Doing::Sleeping, dozing) {
            (true, false) => {
                commands.entity(who).insert(Dozing::over(TUCKED_TOP));
            }
            (false, true) => {
                commands.entity(who).remove::<Dozing>();
            }
            _ => {}
        }
    }
}

fn wander(
    turtle: &mut Turtle,
    roaming: &mut Roaming,
    playing: &mut Playing,
    tick: std::time::Duration,
    delta: f32,
    now: rareicon_world::WorldTime,
) {
    // Nothing else happens until the mouthful is finished, so it reads as a pause.
    if turtle.doing == Doing::Grazing {
        if !playing.done() {
            return;
        }
        turtle.doing = Doing::Standing;
        let next = GRAZE_SHORTEST + roaming.roll() * (GRAZE_LONGEST - GRAZE_SHORTEST);
        turtle.grazing = Timer::from_seconds(next, TimerMode::Once);
    }

    if roaming.goal.is_some() {
        if let Some(facing) = Facing::of(roaming.heading(), turtle.facing) {
            turtle.facing = facing;
        }
        turtle.doing = Doing::Walking;
        play_state(turtle, playing);
        if roaming.step(WANDER_SPEED, delta, now) {
            let wait = rest_for(roaming);
            roaming.next = Timer::from_seconds(wait, TimerMode::Once);
            turtle.doing = Doing::Standing;
        }
        return;
    }

    turtle.doing = Doing::Standing;
    play_state(turtle, playing);

    // Eating wins when both clocks are up; doing both in one frame shows neither.
    if turtle.grazing.tick(tick).is_finished() {
        turtle.doing = Doing::Grazing;
        playing.restart(clip(Motion::Eat, turtle.facing));
        return;
    }

    if roaming.next.tick(tick).is_finished() {
        let home = roaming.home;
        roaming.goal = Some(roaming.somewhere_afoot(home, WANDER_REACH, None));
    }
}

/// Applied to [`Roaming`], not the `Transform`, which [`draw`] overwrites from
/// it every frame.
fn keep_out(
    solids: Res<Solids>,
    mut scratch: Local<Vec<Stands>>,
    mut turtles: Query<&mut Roaming, With<Turtle>>,
) {
    for mut roaming in &mut turtles {
        let was = roaming.at;
        let out = solids.settle(was, CREATURE_FEET, &mut scratch);
        if out == was {
            continue;
        }
        roaming.at = out;
        // Walked into something: drop the goal rather than press against it.
        roaming.goal = None;
    }
}

fn draw(
    online: Option<Res<crate::net::Online>>,
    mut turtles: Query<(&Roaming, &mut Transform), With<Turtle>>,
) {
    let online = online.is_some();
    for (roaming, mut at) in &mut turtles {
        // Unchanged is left unwritten, so a resting turtle is skipped by transform propagation.
        at.set_if_neq(Transform {
            translation: roaming
                .at
                .extend(super::art_z(online, sort_z_at(roaming.at.y))),
            ..*at
        });
    }
}

/// The silhouette is hidden when unlit. The pool is occlusion, so it is not
/// thrown and never fades out entirely (see [`shadow::occlusion`]).
fn lay_shadows(
    bodies: Query<(&Lit, &Playing, &Children), With<Shell>>,
    mut pools: Query<&mut Sprite, With<Shade>>,
    mut casts: Query<(&shadow::Ink, &mut Visibility), With<Silhouette>>,
    mut inks: ResMut<Assets<ShadowMaterial>>,
) {
    for (lit, playing, children) in &bodies {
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
            let Some(mut ink) = inks.get_mut(&handle.0) else {
                continue;
            };
            let cell = cell_uv(playing.index());
            let throw = lit.throw.extend(0.0).extend(0.0);
            let colour = shadow::ink() * Vec4::new(1.0, 1.0, 1.0, lit.strength);
            // A written material is re-uploaded to the GPU, so a still turtle's is left alone.
            if ink.cell != cell || ink.throw != throw || ink.ink != colour {
                ink.cell = cell;
                ink.throw = throw;
                ink.ink = colour;
            }
        }
    }
}

/// Same key as `fauna::bird::collect`; the focus names one entity, so both
/// cannot fire on one press.
fn collect(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    bound: Res<Bindings>,
    mut focus: ResMut<Focus>,
    mut carved: MessageWriter<Carved>,
    turtles: Query<&Roaming, With<Turtle>>,
) {
    if !bound.just_pressed(Action::Work, &keys) {
        return;
    }
    let Some(found) = focus.0 else {
        return;
    };
    if !found.in_reach || !matches!(found.what, What::Shell(_)) {
        return;
    }
    // The focus may be a frame old, so its entity may be gone with its chunk.
    let Ok(roaming) = turtles.get(found.entity) else {
        return;
    };
    focus.0 = None;

    carved.write(Carved {
        at: roaming.at,
        born: roaming.born(),
    });
    commands.entity(found.entity).despawn();
}

/// Read by `scenery::harvest`, so nothing outside knows which row a death is
/// drawn on.
pub fn tucked_in(turtle: &Turtle, playing: &Playing) -> bool {
    turtle.doing == Doing::Shut && playing.done()
}

/// Deliberately not the moment it decides to shut: the frames it takes to pull
/// in are soft, and a watching player gets to use them.
fn shelled(turtle: &Turtle, playing: &Playing) -> bool {
    matches!(turtle.doing, Doing::Hiding | Doing::Shut | Doing::Sleeping) && playing.done()
}

/// [`Turtle::plated`] makes each half happen once. A dead turtle keeps its
/// shell: it matches the picture, and nothing hits a corpse.
fn plate(mut turtles: Query<(&mut Turtle, &Playing, &mut Armor)>) {
    for (mut turtle, playing, mut armor) in &mut turtles {
        let want = shelled(&turtle, playing);
        if want == turtle.plated {
            continue;
        }
        match want {
            true => armor.lend(SHELL_ARMOR),
            false => armor.take_back(SHELL_ARMOR),
        }
        turtle.plated = want;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every colour the sheet is drawn in, read off the art.
    fn inks() -> Vec<[u8; 4]> {
        let sheet =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/turtle/turtle.png");
        let Ok(file) = std::fs::read(&sheet) else {
            return Vec::new();
        };
        let Ok(image) = image::load_from_memory(&file) else {
            return Vec::new();
        };
        let mut seen: Vec<[u8; 4]> = Vec::new();
        for pixel in image.to_rgba8().pixels() {
            if pixel.0[3] > 0 && !seen.contains(&pixel.0) {
                seen.push(pixel.0);
            }
        }
        seen
    }

    /// Rec. 601, as the grade measures, from nought to one.
    fn brightness(ink: [u8; 4]) -> f32 {
        (0.299 * ink[0] as f32 + 0.587 * ink[1] as f32 + 0.114 * ink[2] as f32) / 255.0
    }

    fn colourfulness(ink: [u8; 4]) -> f32 {
        let (high, low) = (
            ink[0].max(ink[1]).max(ink[2]) as f32,
            ink[0].min(ink[1]).min(ink[2]) as f32,
        );
        match high {
            0.0 => 0.0,
            _ => (high - low) / high,
        }
    }

    #[test]
    fn the_grade_brings_the_pack_inside_this_world() {
        // The art is not in the tree, so this passes vacuously without it.
        let inks = inks();
        if inks.is_empty() {
            return;
        }

        let loudest = |of: &[[u8; 4]], how: fn([u8; 4]) -> f32| {
            of.iter().copied().map(how).fold(0.0_f32, f32::max)
        };
        let after: Vec<[u8; 4]> = inks
            .iter()
            .copied()
            .map(|ink| graded(ink, KINSHIP))
            .collect();

        // Against the world's own art rather than the grade's ceiling, which would
        // move with the thing under test.
        let ground = crate::world::terrain::DIRT_PALETTE
            .iter()
            .chain(crate::world::terrain::PALETTE.iter())
            .map(|shade| brightness([shade[0], shade[1], shade[2], 255]))
            .fold(0.0_f32, f32::max);
        let lit = loudest(&after, brightness);
        assert!(
            lit <= ground,
            "a turtle is lit at {lit} against ground that tops out at {ground}"
        );
        assert!(
            loudest(&after, colourfulness) < loudest(&inks, colourfulness),
            "the grade took no loudness off"
        );
        assert!(
            loudest(&after, brightness) - after.iter().copied().map(brightness).fold(1.0, f32::min)
                > 0.2,
            "the grade flattened the drawing"
        );
    }

    /// Through [`spawn`] rather than by hand: a bundle with two of one component
    /// panics at spawn, not at compile time, and once shipped that way unnoticed.
    fn spawned() -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<TextureAtlasLayout>>()
            .init_resource::<Assets<ShadowMaterial>>();

        let turtles = Turtles {
            image: Handle::default(),
            layout: Handle::default(),
            quad: Handle::default(),
        };
        let art = ShadowArt(Handle::default());
        let chunk = app.world_mut().spawn(Transform::default()).id();

        let world = app.world_mut();
        world.resource_scope(|world, mut inks: Mut<Assets<ShadowMaterial>>| {
            let mut commands = world.commands();
            spawn(
                &mut commands,
                &turtles,
                Some(&art),
                &mut inks,
                chunk,
                Vec2::ZERO,
                Roaming::new(Vec2::ZERO, REST_SHORTEST),
            );
        });
        app.update();
        (app, chunk)
    }

    #[test]
    fn a_turtle_can_actually_be_put_in_the_world() {
        let (app, chunk) = spawned();
        let turtles: Vec<Entity> = app
            .world()
            .iter_entities()
            .filter(|entity| entity.contains::<Turtle>())
            .map(|entity| entity.id())
            .collect();
        assert_eq!(turtles.len(), 1, "the chunk did not get its turtle");

        let children = app
            .world()
            .entity(turtles[0])
            .get::<Children>()
            .expect("a turtle with no shadow at all");
        let parts = children.iter().collect::<Vec<_>>();
        assert!(
            parts
                .iter()
                .any(|part| app.world().entity(*part).contains::<Shade>()),
            "no pool under it"
        );
        assert!(
            parts
                .iter()
                .any(|part| app.world().entity(*part).contains::<Silhouette>()),
            "nothing laid along the ground"
        );
        assert_eq!(
            app.world()
                .entity(turtles[0])
                .get::<ChildOf>()
                .map(ChildOf::parent),
            Some(chunk),
            "it does not go when its chunk does"
        );
    }

    #[test]
    fn a_silhouette_follows_its_turtle_and_its_light() {
        use bevy::ecs::system::RunSystemOnce;

        let (mut app, _) = spawned();
        let world = app.world_mut();
        let turtle = world
            .query_filtered::<Entity, With<Turtle>>()
            .single(world)
            .unwrap();
        let silhouette = |world: &mut World| {
            let handle = world
                .query_filtered::<&shadow::Ink, With<Silhouette>>()
                .single(world)
                .unwrap()
                .0
                .clone();
            let ink = world
                .resource::<Assets<ShadowMaterial>>()
                .get(&handle)
                .unwrap();
            (ink.cell, ink.throw, ink.ink)
        };

        // The render plugins, absent here, are what give a mesh its visibility.
        let cast = world
            .query_filtered::<Entity, With<Silhouette>>()
            .single(world)
            .unwrap();
        world.entity_mut(cast).insert(Visibility::default());
        for strength in [1.0, 1.0, 0.4] {
            world.get_mut::<Lit>(turtle).unwrap().strength = strength;
            world.run_system_once(lay_shadows).unwrap();
            let index = world.get::<Playing>(turtle).unwrap().index();
            let (cell, throw, ink) = silhouette(world);
            assert_eq!(cell, cell_uv(index));
            assert_eq!(throw, Lit::default().throw.extend(0.0).extend(0.0));
            assert_eq!(ink, shadow::ink() * Vec4::new(1.0, 1.0, 1.0, strength));
        }
    }

    #[test]
    fn a_clear_pixel_stays_exactly_clear() {
        assert_eq!(graded([0, 0, 0, 0], KINSHIP), [0, 0, 0, 0]);
        assert_eq!(graded([255, 255, 255, 0], KINSHIP)[3], 0);
    }

    #[test]
    fn every_animation_of_every_facing_has_its_own_row() {
        let mut seen = std::collections::HashSet::new();
        for motion in [Motion::Walk, Motion::Hide, Motion::Eat] {
            for facing in [Facing::Front, Facing::Left, Facing::Right, Facing::Back] {
                let row = clip(motion, facing).row;
                assert!(row < ART.rows(), "{motion:?} {facing:?} is off the bottom");
                assert!(seen.insert(row), "two animations share row {row}");
            }
        }
        assert_eq!(
            seen.len() as u32,
            ART.rows(),
            "the sheet has rows nothing draws"
        );
    }

    #[test]
    fn the_sheet_is_read_the_way_the_artist_laid_it_out() {
        // Down, left, right, up: the pack's order, not the slimes'.
        assert_eq!(clip(Motion::Walk, Facing::Front).row, 0);
        assert_eq!(clip(Motion::Walk, Facing::Left).row, 1);
        assert_eq!(clip(Motion::Walk, Facing::Right).row, 2);
        assert_eq!(clip(Motion::Walk, Facing::Back).row, 3);
        assert_eq!(clip(Motion::Hide, Facing::Front).row, 4);
        assert_eq!(clip(Motion::Eat, Facing::Front).row, 8);
    }

    #[test]
    fn a_death_is_the_last_frame_of_the_hide() {
        let hide = clip(Motion::Hide, Facing::Front);
        let mut playing = Playing::new(hide, ART.cells());
        for _ in 0..ART.frames(Motion::Hide) * 3 {
            playing.advance(std::time::Duration::from_secs_f32(hide.hold));
        }
        assert!(playing.done(), "the shell came open again");
        assert_eq!(
            playing.index(),
            (hide.row * ART.columns() + ART.frames(Motion::Hide) - 1) as usize
        );
    }

    #[test]
    fn standing_still_is_one_frame_that_never_ticks() {
        let idle = standing(Facing::Back);
        let mut playing = Playing::new(idle, ART.cells());
        let was = playing.index();
        for _ in 0..10 {
            playing.advance(std::time::Duration::from_secs_f32(idle.hold));
        }
        assert_eq!(playing.index(), was, "a standing turtle twitched");
        assert_eq!(
            was,
            (clip(Motion::Walk, Facing::Back).row * ART.columns()) as usize
        );
    }

    #[test]
    fn a_snap_lands_where_the_head_is_furthest_out() {
        assert!(
            snap_lands() > 0 && snap_lands() < ART.frames(Motion::Eat),
            "the snap lands on a frame the eat row does not have"
        );
    }

    /// The server holds a snap for the windup the row gives; the art has to
    /// land it on the same beat.
    #[test]
    fn the_snap_lands_on_the_beat_the_server_keeps() {
        let drawn = snap_lands() as f32 * ART.hold(Motion::Eat);
        assert!((drawn - FIGHTER.windup).abs() < 1e-5);
    }

    /// The server lends the shell from the moment the hide row reaches its
    /// last frame, and takes it back for the whole of a snap.
    #[test]
    fn the_shell_shuts_and_opens_on_the_beats_the_server_keeps() {
        let hide = (ART.frames(Motion::Hide) - 1) as f32 * ART.hold(Motion::Hide);
        assert!((hide - rareicon_world::fight::SHELL_SHUTS_IN).abs() < 1e-5);
        let snap = (ART.frames(Motion::Hide) - 1) as f32 * ART.hold(Motion::Eat);
        assert!((snap - rareicon_world::fight::SNAP_OPENS_FOR).abs() < 1e-5);
    }

    #[test]
    fn it_shuts_nearer_than_it_opens() {
        assert!(*NOTICE < *FORGET, "it forgets nearer than it notices");
        assert!(*SNAP_RANGE < *NOTICE, "it snaps past what makes it shut");
    }

    #[test]
    fn the_turtles_a_tile_holds_are_the_same_every_time() {
        for step in 0..500 {
            let tile = IVec2::new(step % 37, step / 37);
            assert_eq!(turtle_at(tile), turtle_at(tile));
            assert_eq!(sits_at(tile), sits_at(tile));
        }
    }

    #[test]
    fn a_turtle_sits_within_a_jitter_of_its_own_tile() {
        for step in 0..200 {
            let tile = IVec2::new(step % 23 - 11, step / 23 - 4);
            let middle = tile.as_vec2() * TILE_SIZE as f32 + Vec2::splat(TILE_SIZE as f32 / 2.0);
            let off = sits_at(tile) - middle;
            assert!(
                off.x.abs() <= JITTER && off.y.abs() <= JITTER,
                "a turtle wandered {off} off its tile before it ever moved"
            );
        }
    }

    /// A turtle in `doing` with its hide clip run out, and armour to lend to.
    fn tucked(doing: Doing) -> (App, Entity) {
        let mut app = App::new();
        app.add_systems(Update, plate);
        let hide = clip(Motion::Hide, Facing::Front);
        let mut playing = Playing::new(hide, ART.cells());
        for _ in 0..ART.frames(Motion::Hide) {
            playing.advance(std::time::Duration::from_secs_f32(hide.hold));
        }
        assert!(playing.done(), "the shell is still shutting");
        let who = app
            .world_mut()
            .spawn((
                Turtle {
                    doing,
                    facing: Facing::Front,
                    cooling: Timer::from_seconds(*BETWEEN_SNAPS, TimerMode::Once),
                    riled: Timer::from_seconds(*RILED, TimerMode::Once),
                    grazing: Timer::from_seconds(GRAZE_SHORTEST, TimerMode::Once),
                    landed: false,
                    plated: false,
                },
                playing,
                Armor::new(TURTLE_STATS.armor.max(0) as u32),
            ))
            .id();
        (app, who)
    }

    fn worn(app: &App, who: Entity) -> u32 {
        app.world()
            .get::<Armor>(who)
            .expect("it has armour")
            .total()
    }

    #[test]
    fn the_shell_is_lent_while_it_is_shut_and_taken_back_when_it_opens() {
        let (mut app, who) = tucked(Doing::Hiding);
        app.update();
        assert_eq!(worn(&app, who), SHELL_ARMOR, "the shell turned nothing");

        for _ in 0..30 {
            app.update();
        }
        assert_eq!(worn(&app, who), SHELL_ARMOR, "the shell stacked on itself");

        app.world_mut().get_mut::<Turtle>(who).unwrap().doing = Doing::Snapping;
        app.update();
        assert_eq!(worn(&app, who), 0, "it snapped with its shell still on");

        app.world_mut().get_mut::<Turtle>(who).unwrap().doing = Doing::Hiding;
        app.update();
        assert_eq!(worn(&app, who), SHELL_ARMOR);
    }

    #[test]
    fn a_turtle_walking_about_wears_nothing() {
        let (mut app, who) = tucked(Doing::Walking);
        app.update();
        assert_eq!(worn(&app, who), 0);
    }

    fn meadow(away: Vec2) -> (App, Entity, Entity) {
        let mut app = App::new();
        app.init_resource::<Time>()
            // Mid-morning by default, so a test that says nothing about the
            // hour gets a turtle that is awake.
            .init_resource::<TimeOfDay>()
            .init_resource::<crate::world::clock::Clock>()
            .add_message::<Hurt>()
            .add_message::<Struck>()
            // `animate` advances clips, and the state machine runs on clips ending.
            .add_systems(
                Update,
                (shut, think, plate, dream, super::super::animate).chain(),
            );

        let player = app
            .world_mut()
            .spawn((
                Player,
                // The world reacts to `Ours`, not to `Player`.
                crate::actor::party::Ours,
                Transform::from_translation(away.extend(0.0)),
            ))
            .id();
        let mut cooling = Timer::from_seconds(*BETWEEN_SNAPS, TimerMode::Once);
        cooling.tick(std::time::Duration::from_secs_f32(*BETWEEN_SNAPS));
        let mut riled = Timer::from_seconds(*RILED, TimerMode::Once);
        riled.tick(std::time::Duration::from_secs_f32(*RILED));
        let turtle = app
            .world_mut()
            .spawn((
                Turtle {
                    doing: Doing::Standing,
                    facing: Facing::Front,
                    cooling,
                    riled,
                    grazing: Timer::from_seconds(GRAZE_SHORTEST, TimerMode::Once),
                    landed: false,
                    plated: false,
                },
                Roaming::new(Vec2::ZERO, REST_SHORTEST),
                Playing::new(standing(Facing::Front), ART.cells()),
                Armor::new(TURTLE_STATS.armor.max(0) as u32),
                Transform::default(),
                // `animate` needs a sprite to write to.
                Sprite::default(),
            ))
            .id();
        (app, turtle, player)
    }

    fn tick(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    /// Drained each tick, because messages are cleared as the app runs.
    fn blows(app: &mut App) -> Vec<Hurt> {
        app.world_mut()
            .resource_mut::<bevy::ecs::message::Messages<Hurt>>()
            .drain()
            .collect()
    }

    fn strike(app: &mut App, who: Entity) {
        app.world_mut()
            .resource_mut::<bevy::ecs::message::Messages<Struck>>()
            .write(Struck {
                who,
                amount: 1,
                from: None,
            });
    }

    #[test]
    fn standing_on_a_turtle_that_has_not_been_hit_costs_nothing() {
        let (mut app, turtle, _) = meadow(Vec2::new(*SNAP_RANGE / 2.0, 0.0));
        let mut thrown = Vec::new();
        for _ in 0..200 {
            tick(&mut app, 0.05);
            thrown.extend(blows(&mut app));
        }
        assert!(thrown.is_empty(), "a turtle bit somebody who walked up");
        assert_eq!(
            app.world().get::<Turtle>(turtle).unwrap().doing,
            Doing::Hiding,
            "it did not shut"
        );
    }

    #[test]
    fn a_turtle_that_has_been_hit_snaps_at_whoever_is_standing_there() {
        let (mut app, turtle, player) = meadow(Vec2::new(*SNAP_RANGE / 2.0, 0.0));
        // Shut first, as a second swing would find it.
        for _ in 0..20 {
            tick(&mut app, 0.05);
        }
        blows(&mut app);

        strike(&mut app, turtle);
        let mut thrown = Vec::new();
        for _ in 0..40 {
            tick(&mut app, 0.05);
            thrown.extend(blows(&mut app));
        }
        assert!(!thrown.is_empty(), "it took a blow and did nothing back");
        assert!(thrown.iter().all(|blow| blow.target == player));
        assert_eq!(thrown[0].amount, *SNAP_HURTS);
    }

    #[test]
    fn a_riled_turtle_calms_back_down() {
        let (mut app, turtle, _) = meadow(Vec2::new(*SNAP_RANGE / 2.0, 0.0));
        for _ in 0..20 {
            tick(&mut app, 0.05);
        }
        strike(&mut app, turtle);
        tick(&mut app, 0.05);

        for _ in 0..20 {
            tick(&mut app, *RILED / 10.0);
        }
        blows(&mut app);

        let mut thrown = Vec::new();
        for _ in 0..60 {
            tick(&mut app, 0.05);
            thrown.extend(blows(&mut app));
        }
        assert!(thrown.is_empty(), "it is still holding a grudge");
    }

    /// `wander` decides this alone and `follow_server` decides it from the
    /// wire, and for a while only the first of them played a clip -- so a
    /// turtle the server was walking crossed the screen in the pose it
    /// spawned holding.
    #[test]
    fn a_turtle_the_server_walks_is_drawn_walking() {
        let still = Timer::from_seconds(1.0, TimerMode::Once);
        let mut turtle = Turtle {
            doing: Doing::Walking,
            facing: Facing::Left,
            cooling: still.clone(),
            riled: still.clone(),
            grazing: still,
            landed: false,
            plated: false,
        };
        let mut playing = Playing::new(standing(Facing::Front), ART.cells());

        play_state(&turtle, &mut playing);
        assert_eq!(
            playing.clip,
            clip(Motion::Walk, Facing::Left),
            "a walking turtle was left in its standing frame"
        );

        turtle.doing = Doing::Standing;
        play_state(&turtle, &mut playing);
        assert_eq!(playing.clip, standing(Facing::Left));

        // A shell is played through its own transitions, which care whether
        // the clip restarts or holds; this must not stand one up.
        turtle.doing = Doing::Shut;
        let shut = clip(Motion::Hide, Facing::Left);
        playing.play(shut);
        play_state(&turtle, &mut playing);
        assert_eq!(playing.clip, shut, "a shut turtle was stood up");
    }

    fn at_hour(app: &mut App, clock: f32) {
        app.world_mut().resource_mut::<TimeOfDay>().clock = clock;
    }

    fn doing(app: &App, turtle: Entity) -> Doing {
        app.world().get::<Turtle>(turtle).unwrap().doing
    }

    /// The bubble hangs off the pose it is drawn over, not off the standing
    /// height; the art is where both numbers come from.
    #[test]
    fn a_shell_is_shorter_than_a_turtle_standing_up() {
        const { assert!(TUCKED_TOP < TURTLE_TOP, "a tucked turtle got taller") };
    }

    #[test]
    fn a_turtle_turns_in_after_dark_and_gets_up_again() {
        let (mut app, turtle, _) = meadow(Vec2::new(*FORGET * 3.0, 0.0));
        at_hour(&mut app, 0.9);
        for _ in 0..20 {
            tick(&mut app, 0.05);
        }
        assert_eq!(doing(&app, turtle), Doing::Sleeping, "it stayed up");
        assert!(
            app.world().entity(turtle).contains::<Dozing>(),
            "nothing is drawn over a sleeping turtle"
        );
        assert_eq!(worn(&app, turtle), SHELL_ARMOR, "it sleeps out in the open");

        at_hour(&mut app, 0.5);
        tick(&mut app, 0.05);
        assert_ne!(
            doing(&app, turtle),
            Doing::Sleeping,
            "it slept through noon"
        );
        assert!(
            !app.world().entity(turtle).contains::<Dozing>(),
            "it is awake and still snoring"
        );
    }

    #[test]
    fn a_sleeping_turtle_wakes_for_whoever_walks_up_to_it() {
        let (mut app, turtle, _) = meadow(Vec2::new(*SNAP_RANGE / 2.0, 0.0));
        at_hour(&mut app, 0.9);
        for _ in 0..20 {
            tick(&mut app, 0.05);
        }
        assert_eq!(doing(&app, turtle), Doing::Hiding, "it slept on regardless");
        assert!(!app.world().entity(turtle).contains::<Dozing>());
    }

    #[test]
    fn a_turtle_hit_in_its_sleep_still_bites_back() {
        let (mut app, turtle, player) = meadow(Vec2::new(*FORGET * 3.0, 0.0));
        at_hour(&mut app, 0.9);
        for _ in 0..20 {
            tick(&mut app, 0.05);
        }
        assert_eq!(doing(&app, turtle), Doing::Sleeping);

        // Moved on top of it only now, so it fell asleep undisturbed.
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation = Vec3::new(*SNAP_RANGE / 2.0, 0.0, 0.0);
        strike(&mut app, turtle);
        let mut thrown = Vec::new();
        for _ in 0..40 {
            tick(&mut app, 0.05);
            thrown.extend(blows(&mut app));
        }
        assert!(!thrown.is_empty(), "it was hit in its sleep and slept on");
    }

    #[test]
    fn a_turtle_left_alone_stops_to_eat() {
        let (mut app, turtle, _) = meadow(Vec2::new(*FORGET * 3.0, 0.0));
        let mut grazed = false;
        let mut thrown = Vec::new();
        for _ in 0..600 {
            tick(&mut app, 0.05);
            thrown.extend(blows(&mut app));
            grazed |= app.world().get::<Turtle>(turtle).unwrap().doing == Doing::Grazing;
        }
        assert!(grazed, "it never put its head down");
        assert!(thrown.is_empty(), "eating hurt somebody two screens away");
    }

    #[test]
    fn the_shell_never_swallows_a_swing_whole() {
        // Past an armed swing every weapon is identical against it (see `vitals::through`).
        let armed = crate::actor::player::PLAYER_STATS.hit();
        let shut = SHELL_ARMOR + TURTLE_STATS.toughness();
        assert!(
            shut < armed,
            "a shut turtle turns aside the whole of an armed swing"
        );
    }

    #[test]
    fn a_shell_is_only_offered_once_the_turtle_has_finished_shutting() {
        let turtle = Turtle {
            doing: Doing::Shut,
            facing: Facing::Front,
            cooling: Timer::from_seconds(*BETWEEN_SNAPS, TimerMode::Once),
            riled: Timer::from_seconds(*RILED, TimerMode::Once),
            grazing: Timer::from_seconds(GRAZE_SHORTEST, TimerMode::Once),
            landed: false,
            plated: false,
        };
        assert!(turtle.quarry(true).is_none(), "a corpse can still be hit");
        assert!(
            turtle.shell(true, false).is_none(),
            "it was called a shell halfway through dying"
        );
        assert!(turtle.shell(true, true).is_some());
        assert!(
            turtle.shell(false, true).is_none(),
            "a live turtle in its shell was offered as meat"
        );
    }
}
