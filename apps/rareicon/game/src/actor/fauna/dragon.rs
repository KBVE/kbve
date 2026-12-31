//! Dragons: they walk, run and fly about a roost, open their wings now and
//! then, and breathe fire at whoever strikes them. The first creature turned
//! on a turntable rather than drawn, so the first that faces eight ways --
//! its art is asked for a [`Compass`] point, never a [`Facing`].
//!
//! How far and how fast it goes is [`Gait`]'s, which the server and this end
//! both read, and what it is drawn doing comes off the speed it moves at
//! (see [`Dragon::step`]), so it is drawn the same whoever moved it.
//!
//! It is drawn live from its model (see [`live`]); the npcdb row's clips
//! still say how long each thing it does takes, and where its mouth is.

use crate::iso::Sprite;
use bevy::prelude::*;
use bevy::sprite::Anchor;

use crate::GameSet;
use crate::actor::fauna::art::{Rig, bearing, compass, turned};
use crate::actor::fauna::{Afoot, Clip, Gone, Playing, Roaming};
use crate::actor::memao::Facing;
use crate::actor::player::Player;
use crate::actor::shadow::{self, Caster, Lit, ShadowArt, ShadowMaterial, Silhouette};
use crate::actor::solid::{Solids, Stands};
use crate::scenery::flora::sort_z_at;
use crate::world::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
use crate::world::scatter::{Scatter, Spread, centred_on};
pub use live::Dragons;
pub(crate) use live::MODEL;
use rareicon_world::art::{Compass, Motion};
use rareicon_world::fauna::{CREATURE_FEET, Gait, Patrol, dragon_at, roams};

mod live;

pub(crate) static ART: rareicon_world::live::Made<Rig> =
    rareicon_world::live::Made::new(|| Rig::of("dragon"));

/// How tall its cell stands over its feet: a dragon is no pointer target,
/// so it has no tighter measure.
#[cfg(feature = "net")]
pub(crate) fn top() -> f32 {
    ART.ground_row()
}

const REST_SHORTEST: f32 = 3.0;
const REST_LONGEST: f32 = 8.0;

/// Seconds standing before it thinks about opening its wings, and one rest
/// in this many it does.
const SHOWS_AFTER: f32 = 8.0;
const SHOWS_ONE_IN: u32 = 3;

/// How many chunks out from the player dragons are kept.
const DRAGON_RADIUS: i32 = 2;

/// How far its colour is pulled toward the field's green; as the turtle's,
/// its skin being already dark.
const KINSHIP: f32 = 0.10;

/// The contact pool is cut to the player's boots; a dragon's body is about
/// twelve of those across.
const POOL_SPREAD: f32 = 12.0;

/// The flame: the pack's flipbook, five by five cells of a hundred pixels.
const FIRE: &str = "dragon/fire.png";
const FIRE_CELL: u32 = 100;
const FIRE_FRAMES: u32 = 25;

/// Puffs a breath is drawn with, the seconds between them leaving the mouth,
/// how long each lives, how fast it goes and how big it grows, in pixels.
const PUFFS: u32 = 6;
const PUFF_EVERY: f32 = 0.05;
const PUFF_LIVES: f32 = 0.55;
const PUFF_SPEED: f32 = 190.0;
const PUFF_FIRST: f32 = 28.0;
const PUFF_LAST: f32 = 110.0;

/// With `RAREICON_DRAGON_BREATHES` set, a dragon alone stays at its roost and
/// breathes this often, a turn round the compass each time, so the fire can
/// be seen at every facing without a fight.
const SHOW_BREATH_EVERY: f32 = 3.0;

/// With `RAREICON_DRAGON_FLIES` set, a dragon alone flies every leg, out to
/// the first roof near its roost (or the edge of its range, with none) and
/// back, after a rest this long: a take-off, a perch and a landing to watch
/// without waiting for one.
const SHOW_FLIGHT_AFTER: f32 = 1.5;

/// Seconds a sixteenth of a turn takes: it comes round through the points
/// between rather than snapping from one to another.
const TURN_EVERY: f32 = 0.05;

/// How high a take-off hops it, in art pixels, how high a flight climbs it
/// and how fast, and the rise and fall of each wingbeat up there. High enough
/// that only its shadow is left on the ground under it.
const HOPS: f32 = 60.0;
const ALOFT: f32 = 220.0;
const CLIMB: f32 = 120.0;
const BOB: f32 = 3.0;
const BEAT: f32 = 0.75;

/// How far through the landing its hind feet touch the ground, measured off
/// the model's toes (`Fly_New` frame 139 of 121-157); the front follow.
const TOUCHES_DOWN: f32 = 0.5;

/// How fast a dragon killed in the air falls, art pixels a second a second.
const FALLS: f32 = 600.0;

/// With `RAREICON_DRAGON_DIES=S`, a dragon alone dies S seconds in, to watch
/// it fall without a fight.
fn dies_after() -> Option<f32> {
    crate::dev::asked("dragon_dies").and_then(|after| after.trim().parse().ok())
}

/// How much nearer the camera than its height a dragon on a roof is drawn,
/// in art pixels of height: past the near half of the roof and its parapet.
const ON_A_ROOF: f32 = 160.0;

/// How much of its pool a dragon at the top of a flight leaves on the ground.
const POOL_ALOFT: f32 = 0.35;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Doing {
    Standing,
    Walking,
    Running,
    /// Taking off: played once, then [`Doing::Flying`].
    Rising,
    Flying,
    /// Landing: played once, then whatever its feet are doing.
    Sinking,
    /// Wings opened, standing.
    Showing,
    /// A breath of fire, played once.
    Breathing,
    /// Dead: down, and over on its side.
    Fallen,
}

#[derive(Component)]
pub struct Dragon {
    doing: Doing,
    turn: Compass,
    /// Seconds in what it is doing.
    since: f32,
    /// Rests it has stood through, for whether this one is a show.
    rests: u32,
    seed: IVec2,
    /// The gait of the leg it is on, alone; online the server's.
    leg: Gait,
    /// A breath begun and not yet drawn.
    breath: bool,
    /// Where the leg it is on set out from, alone.
    from: Vec2,
    /// Seconds put toward the next sixteenth of a turn.
    turning: f32,
    /// Pixels above its art it is carried, eased up over a take-off and down
    /// over a landing.
    lift: f32,
    /// Which way it is going, unrounded: the model is turned any way at all,
    /// where `turn` is the nearest point of the sixteen.
    bearing: f32,
    /// How fast it is going, world pixels a second, and which way.
    speed: f32,
    going: Vec2,
    /// How high the roof it stands over is, in art pixels: nought on the
    /// ground, a tower's height on its top (see `fauna::perch_at`).
    floor: f32,
    /// The patrol it is flying alone, if it is on one.
    patrol: Option<Patrol>,
}

impl Dragon {
    fn new(seed: IVec2) -> Self {
        Dragon {
            doing: Doing::Standing,
            turn: Compass::South,
            since: 0.0,
            rests: 0,
            seed,
            leg: Gait::Walk,
            breath: false,
            from: Vec2::ZERO,
            turning: 0.0,
            lift: 0.0,
            bearing: 0.0,
            speed: 0.0,
            going: Vec2::ZERO,
            floor: 0.0,
            patrol: None,
        }
    }

    fn motion(&self) -> Motion {
        match self.doing {
            Doing::Standing => Motion::Idle,
            Doing::Walking => Motion::Walk,
            Doing::Running => Motion::Run,
            Doing::Rising => Motion::Rise,
            Doing::Flying => Motion::Fly,
            Doing::Sinking => Motion::Sink,
            Doing::Showing => Motion::Special,
            Doing::Breathing => Motion::Attack,
            // The landing's crouch, which it goes down into as it falls.
            Doing::Fallen => Motion::Sink,
        }
    }

    fn clip(&self) -> Clip {
        ART.toward(self.motion(), self.turn)
    }

    /// One frame of what it is doing, moving `going` at `gait` (`None`
    /// standing). The one place both ends decide what it is drawn doing.
    fn step(&mut self, gait: Option<Gait>, going: Vec2, delta: f32) {
        self.since += delta;
        self.speed = going.length();
        self.going = going;
        if let Some(turn) = turned(going) {
            self.face(turn, delta);
        }
        if let Some(bearing) = bearing(going) {
            self.bearing = bearing;
        }
        let lasts = |motion: Motion| ART.frames(motion) as f32 * ART.hold(motion);
        let aloft = gait == Some(Gait::Fly);
        let next = match (self.doing, aloft) {
            (Doing::Breathing, _) if self.since < lasts(Motion::Attack) => Doing::Breathing,
            (Doing::Rising, true) if self.since < lasts(Motion::Rise) => Doing::Rising,
            (Doing::Rising | Doing::Flying, true) => Doing::Flying,
            (_, true) => Doing::Rising,
            (Doing::Rising | Doing::Flying, false) => Doing::Sinking,
            (Doing::Sinking, false) if self.since < lasts(Motion::Sink) => Doing::Sinking,
            (Doing::Showing, false) if gait.is_none() && self.since < lasts(Motion::Special) => {
                Doing::Showing
            }
            (_, false) => match gait {
                Some(Gait::Run) => Doing::Running,
                Some(_) => Doing::Walking,
                None => Doing::Standing,
            },
        };
        let next = match next == Doing::Standing && self.doing == Doing::Standing {
            true if self.since > SHOWS_AFTER => {
                self.rests += 1;
                self.since = 0.0;
                let roll =
                    rareicon_world::noise::hash(self.seed + IVec2::new(self.rests as i32, 17));
                match roll % SHOWS_ONE_IN {
                    0 => Doing::Showing,
                    _ => Doing::Standing,
                }
            }
            _ => next,
        };
        if next != self.doing {
            self.doing = next;
            self.since = 0.0;
        }
        // Measured from the roof it stands over, where it stands over one:
        // a flight climbs above it, and a landing comes down onto it.
        // Off a roof it comes down to the height of a flight over the ground
        // as it went up, rather than dropping there.
        let floor = self.floor;
        let top = ALOFT.max(floor + HOPS);
        let climb = |lift: f32, up: f32| match lift > top {
            true => (lift - CLIMB * delta).max(top),
            false => (lift + up * delta).min(top),
        };
        self.lift = match self.doing {
            Doing::Rising => climb(self.lift, HOPS / lasts(Motion::Rise)),
            Doing::Flying => climb(self.lift, CLIMB),
            // Down to the ground by the moment the landing's hind feet touch
            // it, or it lands in the air and slides down with its feet set.
            Doing::Sinking => {
                let left = (TOUCHES_DOWN * lasts(Motion::Sink) - self.since).max(delta);
                floor + (self.lift - floor) * (1.0 - delta / left).max(0.0)
            }
            _ if self.lift > floor => (self.lift - ALOFT * delta / lasts(Motion::Sink)).max(floor),
            _ => floor,
        };
    }

    /// Comes round toward `toward` a sixteenth at a time, the short way.
    fn face(&mut self, toward: Compass, delta: f32) {
        if self.turn == toward {
            self.turning = TURN_EVERY;
            return;
        }
        self.turning += delta;
        while self.turn != toward && self.turning >= TURN_EVERY {
            self.turning -= TURN_EVERY;
            let left = (toward.degrees() - self.turn.degrees()).rem_euclid(360.0);
            let by = if left > 180.0 { -22.5 } else { 22.5 };
            self.turn = Compass::toward(self.turn.degrees() + by);
        }
    }

    /// Drawn doing `motion` turned `turn` with nothing walking it, for the
    /// museum: `since` is how far into it, which a breath begun again reads.
    pub(crate) fn shown_as(&mut self, motion: Motion, turn: Compass, since: f32) {
        let doing = match motion {
            Motion::Walk => Doing::Walking,
            Motion::Run => Doing::Running,
            Motion::Rise => Doing::Rising,
            Motion::Fly => Doing::Flying,
            Motion::Sink => Doing::Sinking,
            Motion::Special => Doing::Showing,
            Motion::Attack => Doing::Breathing,
            _ => Doing::Standing,
        };
        self.breath =
            doing == Doing::Breathing && (self.doing != Doing::Breathing || since < self.since);
        self.doing = doing;
        self.since = since;
        self.turn_to(turn);
        self.speed = match doing {
            Doing::Walking => Gait::Walk.speed(),
            Doing::Running => Gait::Run.speed(),
            _ => 0.0,
        };
    }

    /// Turned to face `turn` at once, as a breath is aimed.
    fn turn_to(&mut self, turn: Compass) {
        self.turn = turn;
        self.bearing = turn.degrees();
    }

    /// Pixels above its feet it is drawn, the wingbeat in it.
    fn height(&self) -> f32 {
        let beat = match self.doing {
            Doing::Flying => (std::f32::consts::TAU * self.since / BEAT).sin(),
            _ => 0.0,
        };
        self.lift + BOB * beat * self.lift / ALOFT
    }

    fn aloft(&self) -> bool {
        matches!(self.doing, Doing::Rising | Doing::Flying)
    }

    fn breathe(&mut self, playing: &mut Playing) {
        self.doing = Doing::Breathing;
        self.since = 0.0;
        self.breath = true;
        playing.restart(Dragon::clip(self));
    }
}

/// One puff of a breath, hung off the dragon at its feet and pushed out to the
/// mouth and beyond by its anchor: a card reads its anchor as where it is
/// drawn from the feet, and a child strayed further than a body's parts would
/// be dealt as a card of its own, standing on the ground.
#[derive(Component)]
struct Puff {
    age: f32,
    delay: f32,
    /// The mouth, in pixels up and across from the feet.
    from: Vec2,
    /// Where the breath goes on screen.
    toward: Vec2,
}

#[derive(Resource)]
struct Fire {
    image: Handle<Image>,
    layout: Handle<TextureAtlasLayout>,
}

/// Which way a point faces on screen, the pitch's squash put back.
fn on_screen(turn: Compass) -> Vec2 {
    let seen = Vec2::from_angle((-90.0 - turn.degrees()).to_radians());
    Vec2::new(seen.x, seen.y * crate::iso::squash()).normalize_or_zero()
}

impl Afoot for Dragon {
    fn afoot(&mut self, going: Vec2, delta: f32) {
        self.step(Gait::of(going.length()), going, delta);
    }

    /// Down, out of the air if it was up there, and over onto its side; the
    /// model has no death to play, so [`live::pose`] keels it over.
    fn slain(&mut self, _playing: &mut Playing, delta: f32) {
        if self.doing != Doing::Fallen {
            self.doing = Doing::Fallen;
            self.since = 0.0;
            self.breath = false;
        }
        self.since += delta;
        self.lift = (self.lift - FALLS * self.since * delta).max(self.floor);
    }

    fn clip(&self) -> Option<Clip> {
        Some(Dragon::clip(self))
    }

    fn facing(&self) -> Facing {
        match self.turn.degrees() {
            d if !(45.0..315.0).contains(&d) => Facing::Front,
            d if d < 135.0 => Facing::Left,
            d if d < 225.0 => Facing::Back,
            _ => Facing::Right,
        }
    }

    fn strike(&mut self, facing: Facing, playing: &mut Playing) {
        self.turn_to(compass(facing));
        self.breathe(playing);
    }
}

/// The contact half of the shadow; the other half is a [`Silhouette`].
#[derive(Component)]
struct Shade;

#[derive(Component, Default)]
struct Dragoned;

impl Scatter for Dragoned {
    const RADIUS: i32 = DRAGON_RADIUS;
}

pub struct DragonPlugin;

impl Plugin for DragonPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(live::LivePlugin)
            .init_resource::<Spread<Dragoned>>()
            .add_systems(Startup, load_fire)
            .add_systems(
                Update,
                (show_landing, think, keep_out, open_doors)
                    .chain()
                    .in_set(GameSet::Movement)
                    .run_if(not(resource_exists::<crate::net::Online>))
                    .run_if(not(crate::museum::open)),
            )
            .add_systems(
                Update,
                (
                    live::paint,
                    live::pose,
                    hover,
                    draw,
                    lay_shadows,
                    breathe,
                    burn,
                )
                    .chain()
                    .in_set(GameSet::Present)
                    .run_if(resource_exists::<Dragons>),
            )
            .add_systems(
                Update,
                stream_dragons
                    .in_set(GameSet::Streaming)
                    .run_if(not(resource_exists::<crate::net::Online>))
                    .run_if(resource_exists::<Dragons>)
                    .run_if(not(crate::museum::open)),
            )
            .add_systems(
                Update,
                super::follow_server::<Dragon>
                    .in_set(GameSet::Movement)
                    .run_if(resource_exists::<crate::net::Online>)
                    .run_if(resource_exists::<Dragons>),
            )
            .add_systems(
                Update,
                super::draw_state::<Dragon>
                    .in_set(GameSet::Present)
                    .before(live::pose)
                    .run_if(resource_exists::<Dragons>),
            );

        // The breaths the server throws, drawn.
        #[cfg(feature = "net")]
        app.add_systems(
            Update,
            crate::actor::afoot::follow_strikes::<Dragon>
                .in_set(GameSet::Movement)
                .after(super::follow_server::<Dragon>)
                .run_if(resource_exists::<crate::net::Online>)
                .run_if(resource_exists::<Dragons>),
        );
    }
}

fn load_fire(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
) {
    commands.insert_resource(Fire {
        image: assets.load(FIRE),
        layout: layouts.add(TextureAtlasLayout::from_grid(
            UVec2::splat(FIRE_CELL),
            5,
            5,
            None,
            None,
        )),
    });
}

fn dragons_in(coord: ChunkCoord, gone: &Gone) -> Vec<(IVec2, Vec2)> {
    let origin = coord.origin_tile();
    (0..CHUNK_TILES as i32)
        .flat_map(|row| (0..CHUNK_TILES as i32).map(move |column| IVec2::new(column, row)))
        .map(|offset| origin + offset)
        .filter(|tile| !gone.0.contains(tile))
        .filter(|tile| dragon_at(*tile))
        .map(|tile| (tile, (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32))
        .collect()
}

fn rest_for(roaming: &mut Roaming) -> f32 {
    let (least, most) = rareicon_world::fauna::rests(roaming.home, roaming.at)
        .unwrap_or((REST_SHORTEST, REST_LONGEST));
    least + roaming.roll() * (most - least)
}

fn stream_dragons(
    mut commands: Commands,
    gone: Res<Gone>,
    art: Option<Res<ShadowArt>>,
    mut spread: ResMut<Spread<Dragoned>>,
    player: Query<&Transform, With<Player>>,
) {
    let Some(centre) = centred_on(&player) else {
        return;
    };
    spread.around(&mut commands, centre, |commands, coord, parent| {
        for (tile, at) in dragons_in(coord, &gone) {
            let mut roaming = Roaming::new(at, REST_SHORTEST).born_on(tile);
            let wait = rest_for(&mut roaming);
            roaming.next = Timer::from_seconds(wait, TimerMode::Once);
            spawn(commands, art.as_deref(), parent, at, roaming);
        }
    });
}

/// The body, its pool and its brain; [`live::paint`] gives it its picture
/// on the frame after.
pub fn spawn(
    commands: &mut Commands,
    art: Option<&ShadowArt>,
    parent: Entity,
    at: Vec2,
    roaming: Roaming,
) {
    let seed = roaming.born();
    let body = commands
        .spawn((ChildOf(parent), body(seed, at), roaming))
        .id();
    if let Some(art) = art {
        shade(commands, art, body);
    }
}

/// The pool under a dragon's [`body`], spread with its lift by [`hover`]; its
/// silhouette comes with the picture [`live::paint`] gives it.
pub(crate) fn shade(commands: &mut Commands, art: &ShadowArt, body: Entity) {
    let pool = commands
        .spawn((ChildOf(body), Shade, shadow::pool_bundle(art, Vec2::ZERO)))
        .id();
    commands.entity(pool).insert(
        Transform::from_xyz(0.0, 0.0, shadow::POOL_Z).with_scale(Vec3::new(
            POOL_SPREAD,
            POOL_SPREAD,
            1.0,
        )),
    );
}

/// The body without its pool or the roaming that walks it: what
/// [`live::paint`] paints. The museum stands this on a plinth.
pub(crate) fn body(seed: IVec2, at: Vec2) -> impl Bundle {
    let dragon = Dragon::new(seed);
    let playing = Playing::new(dragon.clip(), ART.own_cells(Motion::Idle));
    (
        dragon,
        playing,
        live::Unpainted,
        crate::iso::Overhangs,
        crate::iso::Aloft::default(),
        crate::iso::Broad,
        Transform::from_translation(at.extend(sort_z_at(at.y))),
        (Caster, Lit::default()),
    )
}

/// With `RAREICON_DRAGON_LANDS` set, a dragon alone starts in the air coming
/// in to its roost, as if at the end of a long flight, and lands at once: a
/// landing to watch without waiting out a flight for one.
fn show_landing(
    mut new: Query<(&mut Dragon, &mut Roaming), Added<Dragon>>,
    asked: Local<std::sync::OnceLock<bool>>,
) {
    if !*asked.get_or_init(|| crate::dev::asked("dragon_lands").is_some()) {
        return;
    }
    for (mut dragon, mut roaming) in &mut new {
        let home = roaming.home;
        let from = Vec2::new(-1.0, -1.0).normalize();
        roaming.at = home + from * SHOW_LANDING_FROM;
        roaming.goal = Some(home);
        dragon.from = home + from * roams(true);
        dragon.leg = Gait::Fly;
        dragon.doing = Doing::Flying;
        dragon.lift = ALOFT;
        dragon.turn_to(turned(-from).unwrap_or(Compass::South));
    }
}

/// How far out from its roost a landing to watch starts.
const SHOW_LANDING_FROM: f32 = 200.0;

/// Alone: rests, picks somewhere about its roost, and goes there at the gait
/// the leg calls for -- on the wing over whatever is in the way.
fn think(
    time: Res<Time>,
    clock: Res<crate::world::clock::Clock>,
    mut commands: Commands,
    mut dragons: Query<(
        Entity,
        &mut Dragon,
        &mut Roaming,
        &mut Playing,
        Has<crate::actor::vitals::Dead>,
    )>,
    shows: Local<std::sync::OnceLock<(bool, bool, bool, Option<f32>)>>,
) {
    let tick = time.delta();
    let delta = time.delta_secs();
    let (show_breath, show_flight, show_patrol, dies_after) = *shows.get_or_init(|| {
        (
            crate::dev::asked("dragon_breathes").is_some(),
            crate::dev::asked("dragon_flies").is_some(),
            crate::dev::asked("dragon_patrols").is_some(),
            dies_after(),
        )
    });
    for (body, mut dragon, mut roaming, mut playing, dead) in &mut dragons {
        if dead {
            roaming.goal = None;
            dragon.patrol = None;
            dragon.slain(&mut playing, delta);
            continue;
        }
        if dies_after.is_some_and(|after| time.elapsed_secs() > after) {
            commands.entity(body).insert(crate::actor::vitals::Dead);
        }
        if let Some(patrol) = dragon.patrol {
            let patrol = patrol.passing(roaming.home, roaming.at);
            dragon.patrol = Some(patrol);
            roaming.goal = Some(patrol.goal(roaming.home));
        }
        let Some(goal) = roaming.goal else {
            dragon.step(None, Vec2::ZERO, delta);
            if show_breath {
                if dragon.doing == Doing::Standing && dragon.since > SHOW_BREATH_EVERY {
                    let next = Compass::toward(dragon.turn.degrees() + 45.0);
                    dragon.turn_to(next);
                    dragon.breathe(&mut playing);
                }
                continue;
            }
            // With `RAREICON_DRAGON_PATROLS`, every flight from home a patrol.
            if show_patrol
                && dragon.doing == Doing::Standing
                && dragon.since > SHOW_FLIGHT_AFTER
                && let Some(patrol) = Patrol::from(roaming.home, roaming.at, 1)
            {
                dragon.from = roaming.at;
                dragon.leg = Gait::Fly;
                dragon.patrol = Some(patrol);
                roaming.goal = Some(patrol.goal(roaming.home));
                continue;
            }
            if show_flight && dragon.doing == Doing::Standing && dragon.since > SHOW_FLIGHT_AFTER {
                let home = roaming.home;
                let out = (roaming.at - home).length() < 1.0;
                dragon.from = roaming.at;
                dragon.leg = Gait::Fly;
                // Out to the roof nearest home, where there is one, and home
                // again from it.
                let nearest = rareicon_world::fauna::perches()
                    .iter()
                    .map(|perch| perch.spot)
                    .min_by(|a, b| a.distance(home).total_cmp(&b.distance(home)));
                roaming.goal = Some(match out {
                    true => nearest.unwrap_or_else(|| {
                        home + Vec2::from_angle(roaming.roll() * std::f32::consts::TAU)
                            * roams(true)
                    }),
                    false => home,
                });
                continue;
            }
            if roaming.next.tick(tick).is_finished() {
                let home = roaming.home;
                dragon.from = roaming.at;
                // To a roof now and then, and always home from one.
                let roll = (roaming.roll() * u32::MAX as f32) as u32;
                if let Some(patrol) = Patrol::from(home, roaming.at, roll) {
                    dragon.leg = Gait::Fly;
                    dragon.patrol = Some(patrol);
                    roaming.goal = Some(patrol.goal(home));
                    continue;
                }
                if let Some(goal) = rareicon_world::fauna::flight_goal(home, roaming.at, roll) {
                    dragon.leg = Gait::Fly;
                    roaming.goal = Some(goal);
                    continue;
                }
                let goal = match rareicon_world::fauna::kept_to(home) {
                    Some(pen) => {
                        rareicon_world::fauna::somewhere_in(pen, roaming.roll(), roaming.roll())
                    }
                    None => {
                        let goal = roaming.somewhere(home, roams(true), None);
                        match Gait::for_leg(true, goal.distance(roaming.at)) {
                            Gait::Fly => goal,
                            _ => roaming.somewhere_afoot(home, roams(true), None),
                        }
                    }
                };
                dragon.leg = Gait::for_leg(true, goal.distance(roaming.at));
                roaming.goal = Some(goal);
            }
            continue;
        };
        let heading = roaming.heading();
        let pace = match dragon.patrol {
            Some(patrol) => patrol.pace(roaming.home, dragon.from, roaming.at),
            None => rareicon_world::fauna::leg_pace(dragon.leg, dragon.from, roaming.at, goal),
        };
        let arrived = match dragon.leg {
            Gait::Fly => fly(&mut roaming, goal, pace * delta),
            _ => roaming.step(pace, delta, clock.0),
        };
        dragon.step(Gait::of(pace), heading * pace, delta);
        if arrived {
            dragon.patrol = None;
            let wait = rest_for(&mut roaming);
            roaming.next = Timer::from_seconds(wait, TimerMode::Once);
        }
    }
}

/// Straight there, over anything: says whether it has arrived.
fn fly(roaming: &mut Roaming, goal: Vec2, stride: f32) -> bool {
    let left = goal - roaming.at;
    if left.length() <= stride.max(0.5) {
        roaming.at = goal;
        roaming.goal = None;
        return true;
    }
    roaming.at += left.normalize() * stride;
    false
}

/// Carries the body up off its feet in flight, its pool shrinking beneath it.
/// By the anchor, so its card still stands where its feet are, and brought
/// as near the camera as that height is, so it flies over what it passes.
fn hover(
    mut bodies: Query<(
        &mut Dragon,
        &GlobalTransform,
        &mut Anchor,
        &mut crate::iso::Aloft,
        &Children,
    )>,
    mut pools: Query<&mut Transform, With<Shade>>,
) {
    // A tile of height rises this many art pixels up the screen.
    let rise = crate::iso::K * (1.0 - crate::iso::squash().powi(2)).sqrt();
    for (mut dragon, at, mut anchor, mut aloft, children) in &mut bodies {
        // Coming in, the roof it will stand on is the one where it stops, and
        // it is above that one before it is over it; going over a roof on the
        // wing, it stays above the one beneath it until past it.
        let here = at.translation().truncate();
        let stops = rareicon_world::fauna::stops_at(here, dragon.going);
        let roof = |at: Vec2| rareicon_world::fauna::perch_at(at).unwrap_or(0.0);
        let floor = rise
            * match dragon.doing {
                Doing::Sinking => roof(stops),
                Doing::Rising | Doing::Flying => roof(here).max(roof(stops)),
                _ => roof(here),
            };
        if dragon.floor != floor {
            dragon.floor = floor;
        }
        let up = dragon.height();
        anchor.set_if_neq(live::anchor(up));
        // A card is flat: one standing at a roof's height above the middle of
        // the roof is no nearer than the roof itself, and its parapet in front
        // is nearer still. On a roof it is brought in front of the one it
        // stands on.
        let nearer = up + if dragon.floor > 0.0 { ON_A_ROOF } else { 0.0 };
        if aloft.0 != nearer {
            aloft.0 = nearer;
        }
        let spread = POOL_SPREAD * (1.0 - (1.0 - POOL_ALOFT) * dragon.lift / ALOFT);
        for child in children.iter() {
            if let Ok(mut pool) = pools.get_mut(child) {
                pool.scale = Vec3::new(spread, spread, 1.0);
            }
        }
    }
}

/// Alone the great doors are this end's to swing: each opened for the
/// dragons near it it is hung for, a portcullis for the player and their
/// party near it too, and drawn up all day, as the server does online for
/// every beast and player.
fn open_doors(
    mut doors: Query<&mut rareicon_world::great_doors::DoorOpen>,
    dragons: Query<&Roaming, With<Dragon>>,
    party: Option<Res<crate::actor::party::Party>>,
    player: Query<Entity, With<Player>>,
    bodies: Query<&Transform>,
    clock: Res<crate::world::clock::Clock>,
    let_in: Res<crate::world::doors::LetInHere>,
) {
    let npc = rareicon_world::sheet::NpcId::of("dragon");
    let near: Vec<_> = dragons.iter().map(|roaming| (roaming.at, npc)).collect();
    let members = party
        .iter()
        .flat_map(|party| party.members().iter().map(|member| member.who));
    // The party walks in as the realm's own do; the player is let in at
    // their hail, by `world::doors::hail_here`, as a server's warden does.
    let players: Vec<Vec2> = members
        .filter_map(|who| bodies.get(who).ok())
        .map(|at| at.translation.truncate())
        .collect();
    let me: Vec<Vec2> = player
        .iter()
        .filter_map(|who| bodies.get(who).ok())
        .map(|at| at.translation.truncate())
        .collect();
    let hailed: Vec<(u16, Vec2)> = let_in
        .0
        .iter()
        .flat_map(|door| me.iter().map(move |at| (*door, *at)))
        .collect();
    let standing: Vec<Vec2> = players.iter().chain(&me).copied().collect();
    let about = rareicon_world::great_doors::About {
        bodies: &near,
        players: &players,
        standing: &standing,
        carts: &[],
        hailed: &hailed,
    };
    rareicon_world::great_doors::decide(&mut doors, &about, clock.0);
}

/// Applied to [`Roaming`], not the `Transform`, which [`draw`] overwrites from
/// it every frame. Nothing stops a dragon on the wing, nor on the run-up to it.
fn keep_out(
    solids: Res<Solids>,
    mut scratch: Local<Vec<Stands>>,
    mut dragons: Query<(&Dragon, &mut Roaming)>,
) {
    for (dragon, mut roaming) in &mut dragons {
        if dragon.aloft()
            || dragon.floor > 0.0
            || (dragon.leg == Gait::Fly && roaming.goal.is_some())
        {
            continue;
        }
        let was = roaming.at;
        let out = solids.settle(was, CREATURE_FEET, &mut scratch);
        if out == was {
            continue;
        }
        roaming.at = out;
        roaming.goal = None;
    }
}

fn draw(
    online: Option<Res<crate::net::Online>>,
    mut dragons: Query<(&Roaming, &mut Transform), With<Dragon>>,
) {
    let online = online.is_some();
    for (roaming, mut at) in &mut dragons {
        at.set_if_neq(Transform {
            translation: roaming
                .at
                .extend(super::art_z(online, sort_z_at(roaming.at.y))),
            ..*at
        });
    }
}

/// As the turtle's: the silhouette is hidden when unlit, and the pool is
/// occlusion, so never fades out entirely. The silhouette samples the picture
/// the body is wearing.
fn lay_shadows(
    bodies: Query<(&live::Painter, &Lit, &Children)>,
    mut pools: Query<&mut Sprite, With<Shade>>,
    mut casts: Query<(&shadow::Ink, &mut Visibility), With<Silhouette>>,
    mut inks: ResMut<Assets<ShadowMaterial>>,
) {
    for (painter, lit, children) in &bodies {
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
            let sheet = painter.image();
            let cell = live::WHOLE;
            let throw = lit.throw.extend(0.0).extend(0.0);
            let colour = shadow::ink() * Vec4::new(1.0, 1.0, 1.0, lit.strength);
            if ink.cell != cell || ink.throw != throw || ink.ink != colour || ink.sheet != *sheet {
                ink.cell = cell;
                ink.throw = throw;
                ink.ink = colour;
                ink.sheet = sheet.clone();
            }
        }
    }
}

/// Lights a breath begun: a stream of puffs from the mouth, the way it faces.
fn breathe(mut commands: Commands, fire: Res<Fire>, mut dragons: Query<(Entity, &mut Dragon)>) {
    for (body, mut dragon) in &mut dragons {
        if !dragon.breath {
            continue;
        }
        dragon.breath = false;
        let from = ART
            .aim_of(Motion::Attack, dragon.turn)
            .unwrap_or(Vec2::ZERO)
            + Vec2::Y * dragon.height();
        let toward = on_screen(dragon.turn);
        let lands = ART.lands(Motion::Attack) as f32 * ART.hold(Motion::Attack);
        for n in 0..PUFFS {
            commands.spawn((
                ChildOf(body),
                Puff {
                    age: 0.0,
                    delay: lands + n as f32 * PUFF_EVERY,
                    from,
                    toward,
                },
                Sprite {
                    image: fire.image.clone(),
                    texture_atlas: Some(TextureAtlas {
                        layout: fire.layout.clone(),
                        index: 0,
                    }),
                    custom_size: Some(Vec2::splat(PUFF_FIRST)),
                    ..default()
                },
                Anchor(-from / PUFF_FIRST),
                crate::iso::Overhangs,
                Transform::from_xyz(0.0, 0.0, 0.5),
                Visibility::Hidden,
            ));
        }
    }
}

/// Carries each puff out from the mouth, growing, burning through its
/// flipbook and fading, and puts it out at the end.
fn burn(
    mut commands: Commands,
    time: Res<Time>,
    mut puffs: Query<(Entity, &mut Puff, &mut Sprite, &mut Anchor, &mut Visibility)>,
) {
    for (puff, mut at, mut sprite, mut anchor, mut seen) in &mut puffs {
        at.age += time.delta_secs();
        let t = (at.age - at.delay) / PUFF_LIVES;
        if t < 0.0 {
            continue;
        }
        if t >= 1.0 {
            commands.entity(puff).despawn();
            continue;
        }
        seen.set_if_neq(Visibility::Inherited);
        let size = PUFF_FIRST + (PUFF_LAST - PUFF_FIRST) * t;
        let middle = at.from + at.toward * PUFF_SPEED * PUFF_LIVES * t;
        sprite.custom_size = Some(Vec2::splat(size));
        sprite.color = Color::srgba(1.0, 1.0, 1.0, 1.0 - t * t);
        if let Some(atlas) = sprite.texture_atlas.as_mut() {
            atlas.index = ((t * FIRE_FRAMES as f32) as usize).min(FIRE_FRAMES as usize - 1);
        }
        *anchor = Anchor(-middle / size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dragon() -> Dragon {
        Dragon::new(IVec2::new(-36, -37))
    }

    #[test]
    fn it_takes_off_before_it_flies_and_lands_before_it_walks() {
        let mut d = dragon();
        let east = Vec2::X;
        d.step(Some(Gait::Fly), east, 0.01);
        assert_eq!(d.doing, Doing::Rising);
        d.step(Some(Gait::Fly), east, 10.0);
        d.step(Some(Gait::Fly), east, 0.01);
        assert_eq!(d.doing, Doing::Flying);
        d.step(Some(Gait::Walk), east, 0.01);
        assert_eq!(d.doing, Doing::Sinking, "it lands first");
        d.step(Some(Gait::Walk), east, 10.0);
        d.step(Some(Gait::Walk), east, 0.01);
        assert_eq!(d.doing, Doing::Walking);
    }

    #[test]
    fn it_comes_round_through_the_points_between() {
        let mut d = dragon();
        let going = Vec2::Y;
        let toward = turned(going).expect("a way");
        assert_ne!(toward, d.turn);
        d.step(None, going, TURN_EVERY);
        assert!(
            [22.5, 337.5].contains(&d.turn.degrees()),
            "a sixteenth at a time"
        );
        for _ in 0..16 {
            d.step(None, going, TURN_EVERY);
        }
        assert_eq!(d.turn, toward);
    }

    #[test]
    fn a_flight_carries_it_up_and_a_landing_brings_it_down() {
        let mut d = dragon();
        for _ in 0..200 {
            d.step(Some(Gait::Fly), Vec2::X, 0.05);
        }
        assert_eq!(d.lift, ALOFT);
        for _ in 0..200 {
            d.step(None, Vec2::ZERO, 0.05);
        }
        assert_eq!((d.lift, d.height()), (0.0, 0.0));
    }

    /// Off a tower's top it went up from the roof and comes down to a
    /// flight's height out past it, rather than dropping there in a frame.
    #[test]
    fn off_a_roof_it_eases_down_to_a_flight() {
        let mut d = dragon();
        d.floor = ALOFT + 20.0;
        for _ in 0..100 {
            d.step(None, Vec2::ZERO, 0.05);
        }
        assert_eq!(d.lift, d.floor, "stood on the roof");
        for _ in 0..30 {
            d.step(Some(Gait::Fly), Vec2::X * rareicon_world::fauna::SOAR, 0.05);
        }
        assert_eq!(d.lift, d.floor + HOPS, "above the roof it left");
        d.floor = 0.0;
        let mut was = d.lift;
        while d.lift > ALOFT {
            d.step(Some(Gait::Fly), Vec2::X * rareicon_world::fauna::SOAR, 0.05);
            assert!(was - d.lift <= CLIMB * 0.05 + 0.01, "dropped");
            was = d.lift;
        }
        assert_eq!(d.lift, ALOFT);
    }

    #[test]
    fn a_landing_is_on_the_ground_by_the_time_its_hind_feet_touch() {
        let mut d = dragon();
        for _ in 0..200 {
            d.step(Some(Gait::Fly), Vec2::X, 0.05);
        }
        d.step(Some(Gait::Walk), Vec2::X, 0.01);
        assert_eq!(d.doing, Doing::Sinking);
        let touches = TOUCHES_DOWN * ART.frames(Motion::Sink) as f32 * ART.hold(Motion::Sink);
        let mut since = 0.01;
        while since < touches - 0.02 {
            assert!(d.lift > 0.0, "down before its feet reach the ground");
            d.step(Some(Gait::Walk), Vec2::X, 0.01);
            since += 0.01;
        }
        d.step(Some(Gait::Walk), Vec2::X, 0.03);
        assert_eq!(d.lift, 0.0, "still in the air with its feet down");
    }

    #[test]
    fn killed_in_the_air_it_falls_and_stays_down() {
        let mut d = dragon();
        for _ in 0..200 {
            d.step(Some(Gait::Fly), Vec2::X, 0.05);
        }
        let mut playing = Playing::new(d.clip(), ART.own_cells(Motion::Idle));
        for _ in 0..40 {
            d.slain(&mut playing, 0.05);
        }
        assert_eq!((d.doing, d.lift), (Doing::Fallen, 0.0));
        assert_eq!(d.motion(), Motion::Sink);
    }

    #[test]
    fn its_gait_is_read_off_the_speed_it_is_moved_at() {
        let mut d = dragon();
        d.afoot(Vec2::X * Gait::Run.speed(), 0.01);
        assert_eq!(d.doing, Doing::Running);
        d.afoot(Vec2::ZERO, 0.01);
        assert_eq!(d.doing, Doing::Standing);
    }

    #[test]
    fn standing_long_enough_it_sometimes_opens_its_wings() {
        let mut d = dragon();
        let shows = (0..SHOWS_ONE_IN * 8)
            .filter(|_| {
                d.step(None, Vec2::ZERO, SHOWS_AFTER + 0.1);
                let shown = d.doing == Doing::Showing;
                d.doing = Doing::Standing;
                shown
            })
            .count();
        assert!(shows > 0, "never");
        assert!(shows < (SHOWS_ONE_IN * 8) as usize, "every time");
    }

    #[test]
    fn a_breath_leaves_the_way_the_dragon_faces_on_screen() {
        assert!((on_screen(Compass::South) - Vec2::NEG_Y).length() < 1e-5);
        assert!((on_screen(Compass::West) - Vec2::NEG_X).length() < 1e-5);
        assert!((on_screen(Compass::East) - Vec2::X).length() < 1e-5);
        let south_west = on_screen(Compass::SouthWest);
        assert!(south_west.x < 0.0 && south_west.y < 0.0);
        // Squashed: a diagonal leans toward the horizon.
        assert!(south_west.x.abs() > south_west.y.abs());
    }

    #[test]
    fn the_breath_aims_from_the_mouth_at_every_point() {
        for point in Compass::EVERY {
            let from = ART.aim_of(Motion::Attack, point).expect("a mouth");
            assert!(from.y > 0.0, "{point:?} breathes from under its feet");
        }
    }

    #[test]
    fn a_breath_is_played_out_before_it_does_anything_else() {
        let mut d = dragon();
        let mut playing = Playing::new(d.clip(), ART.own_cells(Motion::Idle));
        d.strike(Facing::Left, &mut playing);
        assert_eq!((d.doing, d.turn), (Doing::Breathing, Compass::West));
        d.step(Some(Gait::Walk), Vec2::X, 0.01);
        assert_eq!(d.doing, Doing::Breathing);
        d.step(Some(Gait::Walk), Vec2::X, 10.0);
        d.step(Some(Gait::Walk), Vec2::X, 0.01);
        assert_eq!(d.doing, Doing::Walking);
    }
}
