//! What every animal shares: sprite-sheet clips, roaming, and the grade that
//! pulls bought art into this world's palette.

pub mod art;
pub mod bird;
pub mod dragon;
pub mod slime;
pub mod turtle;
pub mod worm;

use std::time::Duration;

use crate::iso::Sprite;
use bevy::prelude::*;

use crate::GameSet;
use crate::world::terrain::hash;

/// Grade for bought packs, measured against the field's art: hue 31-116
/// degrees, darkest ink about 0.28, saturation 0.19-0.28. The floor matters
/// most, since a pack's outlines are about twice as dark as anything in a
/// meadow. Applied per channel: scaling toward the floor by luminance instead
/// turns every black pixel white.
pub const SATURATION: f32 = 0.82;
pub const FLOOR: f32 = 0.12;
pub const CEILING: f32 = 0.72;

/// The middle grass of [`crate::world::terrain::PALETTE`], applied at each
/// pixel's own brightness so a creature's shading survives the pull.
pub const KINSHIP: [f32; 3] = [118.0, 143.0, 93.0];

/// `kinship` is per creature: how far toward the field's green it is pulled
/// (see `slime::Kind::kinship`, `turtle::KINSHIP`). A clear pixel stays exactly
/// clear, or the floor would raise a grey square behind every frame.
pub fn graded(was: [u8; 4], kinship: f32) -> [u8; 4] {
    if was[3] == 0 {
        return was;
    }
    // Rec. 601 luma; a flat average pulls greens down too far.
    let luma = |c: [f32; 3]| 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
    let mut colour = [was[0] as f32, was[1] as f32, was[2] as f32];

    let grey = luma(colour);
    for channel in &mut colour {
        *channel = grey + (*channel - grey) * SATURATION;
    }

    // Rescaled to this pixel's brightness so only the field's hue is mixed in.
    let anchor = grey / luma(KINSHIP);
    for (channel, toward) in colour.iter_mut().zip(KINSHIP) {
        *channel = *channel * (1.0 - kinship) + toward * anchor * kinship;
    }

    let pull = |channel: f32| (FLOOR * 255.0 + channel * (CEILING - FLOOR)).clamp(0.0, 255.0) as u8;
    [pull(colour[0]), pull(colour[1]), pull(colour[2]), was[3]]
}

pub use rareicon_world::art::Play;

/// A run of cells on a grid sheet. Cells are numbered straight through, so a
/// run may carry on past the end of its row (the worm's idle does).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Clip {
    pub row: u32,
    pub column: u32,
    pub frames: u32,
    /// Seconds per frame.
    pub hold: f32,
    pub play: Play,
}

/// Where one animal's block sits on a sheet shared between species; clip rows
/// are relative to it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cells {
    pub columns: u32,
    pub first: u32,
}

#[derive(Component)]
pub struct Playing {
    clip: Clip,
    cells: Cells,
    /// Steps into the clip, not the frame shown: a bounce counts on past the end.
    frame: u32,
    timer: Timer,
}

impl Playing {
    pub fn new(clip: Clip, cells: Cells) -> Self {
        Self::from(clip, cells, 0)
    }

    fn from(clip: Clip, cells: Cells, at: u32) -> Self {
        Self {
            clip,
            cells,
            frame: at,
            timer: Timer::from_seconds(clip.hold, TimerMode::Repeating),
        }
    }

    /// Switches to `clip` starting `at` frames in, unless it is already playing.
    /// Lets the worm's idle pick up from the pose its rise ends on.
    pub fn enter(&mut self, clip: Clip, at: u32) {
        if clip == self.clip {
            return;
        }
        *self = Self::from(clip, self.cells, at);
    }

    /// Plays `clip` from its first frame even if it is already playing: a finished
    /// play-once clip asked for again (a second bite) must start over, and `play`
    /// cannot tell that apart from the every-frame asking it ignores.
    pub fn restart(&mut self, clip: Clip) {
        self.clip = clip;
        self.frame = 0;
        self.timer = Timer::from_seconds(clip.hold, TimerMode::Repeating);
    }

    /// For a body whose steps are counted by the ground it covers.
    pub fn seek(&mut self, frame: u32) {
        self.frame = frame;
    }

    /// Steps into the clip, not the atlas cell (see [`Playing::index`]).
    pub fn frame(&self) -> u32 {
        self.shown()
    }

    pub fn cells(&self) -> Cells {
        self.cells
    }

    pub fn clip(&self) -> Clip {
        self.clip
    }

    /// Moves to another copy of the same sheet without disturbing clip or frame.
    pub fn shift(&mut self, cells: Cells) {
        self.cells = cells;
    }

    /// Parks on the last frame of a play-once `clip` without playing it; `play`
    /// would replay the whole rise after a bite.
    pub fn hold(&mut self, clip: Clip) {
        debug_assert!(
            clip.play == Play::Once,
            "only a clip that stops has a last frame to hold"
        );
        if self.clip == clip && self.done() {
            return;
        }
        self.clip = clip;
        self.frame = clip.frames.saturating_sub(1);
        self.timer = Timer::from_seconds(clip.hold, TimerMode::Repeating);
    }

    /// Switches to `clip` unless it is already playing. Behaviour systems ask every
    /// frame, and restarting would pin the walk on frame zero.
    pub fn play(&mut self, clip: Clip) {
        if clip == self.clip {
            return;
        }
        self.restart(clip);
    }

    pub fn index(&self) -> usize {
        let Cells { columns, first } = self.cells;
        (first + self.clip.row * columns + self.clip.column + self.shown()) as usize
    }

    /// Whether a play-once clip has reached its last frame; never for a loop or bounce.
    pub fn done(&self) -> bool {
        self.clip.play == Play::Once && self.frame + 1 >= self.clip.frames
    }

    fn shown(&self) -> u32 {
        let frames = self.clip.frames.max(1);
        match self.clip.play {
            Play::Once => self.frame.min(frames - 1),
            Play::Loop => self.frame % frames,
            Play::Bounce => {
                let out = self.frame % Self::cycle(self.clip);
                // Neither end is played twice, or the sway visibly pauses.
                match out < frames {
                    true => out,
                    false => Self::cycle(self.clip) - out,
                }
            }
        }
    }

    fn cycle(clip: Clip) -> u32 {
        match clip.play {
            Play::Bounce => (clip.frames * 2).saturating_sub(2).max(1),
            _ => clip.frames.max(1),
        }
    }

    fn advance(&mut self, delta: Duration) {
        if self.done() {
            return;
        }
        if self.timer.tick(delta).just_finished() {
            self.frame = (self.frame + 1) % Self::cycle(self.clip);
        }
    }
}

/// What the pointer needs to target an animal. One that cannot be aimed at (a
/// buried worm, a departed bird) answers `None`, decided afresh each frame.
#[derive(Clone, Copy)]
pub struct Quarry {
    /// How far its topmost pixel stands above the ground it is sorted on.
    /// Height of the topmost pixel above the ground it is sorted on, flight lift included.
    pub top: f32,
    /// Half the drawn body's width. Hit-tested as a region like a tree: as a point,
    /// a bird perched against a trunk could never win the cursor.
    pub wide: f32,
    pub name: &'static str,
}

/// `at` is the ground position, which decides draw order; a flying bird is drawn
/// above it.
#[derive(Component)]
pub struct Roaming {
    pub at: Vec2,
    /// Moved when it settles somewhere new.
    pub home: Vec2,
    pub goal: Option<Vec2>,
    pub next: Timer,
    /// Per animal so birds spawned together do not move as one; drawn from the
    /// world hash so rolling needs no resource.
    seed: IVec2,
    rolls: i32,
}

impl Roaming {
    /// `at` is also its home; `wait` is seconds until its first decision.
    pub fn new(at: Vec2, wait: f32) -> Self {
        Self {
            at,
            home: at,
            goal: None,
            next: Timer::from_seconds(wait, TimerMode::Once),
            seed: at.floor().as_ivec2(),
            rolls: 0,
        }
    }

    /// The tile the world put it on.
    ///
    /// Taken from where it was born rather than where it is: [`Roaming::at`]
    /// moves and this does not, and a creature is named by the tile that
    /// generated it.
    pub fn born(&self) -> IVec2 {
        crate::world::chunk::world_to_tile(self.seed.as_vec2())
    }

    /// Named by `tile` rather than by where it was put down.
    ///
    /// Online the art is put down at its body's origin, so without this every
    /// creature the server sent was born on the tile at the world's origin,
    /// and picking one up told the server about a creature that was not there.
    pub fn born_on(mut self, tile: IVec2) -> Self {
        self.seed = (tile.as_vec2() * crate::world::chunk::TILE_SIZE as f32).as_ivec2();
        self
    }

    /// The next number in this animal's own stream, in `0.0..1.0`.
    pub fn roll(&mut self) -> f32 {
        self.rolls += 1;
        hash(self.seed + IVec2::new(self.rolls * 7919, self.rolls)) as f32 / u32::MAX as f32
    }

    /// A point up to `reach` from `from`, biased toward `toward` with enough wobble
    /// that a flock does not flee in formation.
    pub fn somewhere(&mut self, from: Vec2, reach: f32, toward: Option<Vec2>) -> Vec2 {
        let spread = match toward {
            Some(_) => std::f32::consts::FRAC_PI_2,
            None => std::f32::consts::PI,
        };
        let middle = toward.filter(|want| *want != Vec2::ZERO).map_or_else(
            || self.roll() * std::f32::consts::TAU,
            |want| want.to_angle(),
        );
        let turn = middle + (self.roll() - 0.5) * 2.0 * spread;
        // Not the full reach every time, or everything ends up on one ring.
        let far = reach * (0.4 + 0.6 * self.roll());
        from + Vec2::from_angle(turn) * far
    }

    /// [`Roaming::somewhere`], but only somewhere the walk can actually reach.
    ///
    /// Nothing that wanders is routed: it points itself at the goal and slides off whatever it
    /// meets, so a goal past a cliff is a walk spent grinding along the rock until the clock runs
    /// out. Flight is under no such rule, which is why this is not `somewhere` itself.
    pub fn somewhere_afoot(&mut self, from: Vec2, reach: f32, toward: Option<Vec2>) -> Vec2 {
        let at = self.at;
        (0..AFOOT_TRIES)
            .map(|_| self.somewhere(from, reach, toward))
            .find(|goal| {
                walk_is_clear(at, *goal)
                    && rareicon_world::fauna::wild(*goal)
                    && !rareicon_world::fauna::out_of_its_depth(*goal)
            })
            .unwrap_or(at)
    }

    /// Walks toward the goal and says whether it arrived; no goal counts as arrived.
    ///
    /// Rock counts as arrival too: an animal that cannot get any closer has to pick somewhere else
    /// to be, or it grinds into the cliff for as long as it lives.
    pub fn step(&mut self, speed: f32, delta: f32, now: rareicon_world::WorldTime) -> bool {
        let Some(goal) = self.goal else {
            return true;
        };
        let left = goal - self.at;
        let stride = speed * delta;
        if left.length() <= stride.max(0.5) && crate::actor::solid::off_rock(goal).is_none() {
            self.at = goal;
            self.goal = None;
            return true;
        }
        let next = crate::actor::solid::slide(self.at, left.normalize() * stride, now);
        let next = rareicon_world::structures::keep_out(next, crate::actor::solid::FEET);
        if next == self.at
            || rareicon_world::fauna::strays(self.at, next)
            || rareicon_world::fauna::founders(self.at, next)
        {
            self.goal = None;
            return true;
        }
        self.at = next;
        false
    }

    pub fn heading(&self) -> Vec2 {
        self.goal
            .map(|goal| goal - self.at)
            .filter(|left| *left != Vec2::ZERO)
            .map_or(Vec2::ZERO, Vec2::normalize)
    }
}

/// Tries a wanderer gets at a goal it can walk to before it settles for standing still.
const AFOOT_TRIES: u32 = 6;

/// Whether the straight walk between two points stays out of rock, sampled a tile at a time.
fn walk_is_clear(from: Vec2, goal: Vec2) -> bool {
    let size = crate::world::chunk::TILE_SIZE as f32;
    let steps = (from.distance(goal) / size).ceil() as i32;
    (1..=steps).all(|step| {
        let along = crate::world::chunk::world_to_tile(from.lerp(goal, step as f32 / steps as f32));
        rareicon_world::height::walkable(along)
    })
}

/// Creatures the world generated and somebody has taken away.
///
/// By the tile generation put them on, which is the only name a creature has:
/// it wanders off that tile the moment it is spawned, so where it died says
/// nothing about which one it was. Kept apart from the terrain for the same
/// reason `flora::Harvested` is -- it is a set a server can own, and online
/// `net::ground` fills it from the server's copy rather than the other way
/// round.
#[derive(Resource, Default)]
pub struct Gone(pub bevy::platform::collections::HashSet<IVec2>);

/// The `z` a creature's art is drawn at.
///
/// Online the art hangs off a child of the replicated body and that body carries
/// the depth -- see `net::beasts`. So the art must contribute none: a
/// `sort_z_at` of a `Roaming` fixed at the parent's origin put a creature a
/// whole row in front of the scenery, which drew a turtle over the leaves of the
/// tree it was standing under.
///
/// Answered here rather than by not drawing at all online. Each `draw` owns its
/// creature's clip and its visibility as well as its depth -- the worm's owns
/// nothing else -- so a mode that skips it is a worm that never surfaces and a
/// bird that never beats a wing.
pub fn art_z(online: bool, depth: f32) -> f32 {
    match online {
        true => 0.0,
        false => depth,
    }
}

pub struct FaunaPlugin;

impl Plugin for FaunaPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Gone>()
            .add_systems(Update, animate.in_set(GameSet::Simulate));
    }
}

/// Public so `actor::minion`, which shares `Playing`, can order itself after this.
pub use crate::actor::afoot::{Afoot, draw_state, follow_server};

pub fn animate(
    time: Res<Time>,
    mut animals: Query<(&mut Playing, &mut Sprite, Option<Mut<crate::museum::Shown>>)>,
) {
    for (mut playing, mut sprite, shown) in &mut animals {
        let delta = match shown {
            Some(mut shown) => crate::museum::paced(&mut shown, time.delta(), playing.clip.hold),
            None => time.delta(),
        };
        playing.advance(delta);
        // A written `Sprite` recomputes its bounds, so a held frame is left alone.
        let index = playing.index();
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

#[cfg(test)]
mod tests {
    /// Online the replicated body carries the depth and the art must add none;
    /// alone the art is the only thing that has one.
    #[test]
    fn the_art_sorts_for_itself_only_when_nothing_else_does() {
        assert_eq!(art_z(true, 7.25), 0.0);
        assert_eq!(art_z(false, 7.25), 7.25);
    }

    use super::*;

    const WALK: Clip = Clip {
        row: 3,
        column: 0,
        frames: 4,
        hold: 0.1,
        play: Play::Loop,
    };
    const FLY: Clip = Clip {
        row: 0,
        column: 0,
        frames: 4,
        hold: 0.05,
        play: Play::Loop,
    };
    const SETTLE: Clip = Clip {
        row: 2,
        column: 0,
        frames: 4,
        hold: 0.1,
        play: Play::Once,
    };
    /// A sway that straddles the join between two rows, as the worm's does.
    const SWAY: Clip = Clip {
        row: 0,
        column: 2,
        frames: 4,
        hold: 0.1,
        play: Play::Bounce,
    };

    const ALONE: Cells = Cells {
        columns: 4,
        first: 0,
    };

    #[test]
    fn a_held_frame_leaves_the_sprite_unwritten() {
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        let animal = world
            .spawn((
                Playing::new(WALK, ALONE),
                Sprite {
                    texture_atlas: Some(TextureAtlas::default()),
                    ..default()
                },
            ))
            .id();

        world.run_system_once(animate).unwrap();
        let index = |world: &World| {
            world
                .get::<Sprite>(animal)
                .unwrap()
                .texture_atlas
                .as_ref()
                .unwrap()
                .index
        };
        assert_eq!(index(&world), 12, "the first frame was never shown");

        world.clear_trackers();
        world.run_system_once(animate).unwrap();
        assert!(
            !world
                .entity(animal)
                .get_ref::<Sprite>()
                .unwrap()
                .is_changed()
        );
        assert_eq!(index(&world), 12);
    }

    #[test]
    fn a_clip_loops_within_its_own_row() {
        let mut playing = Playing::new(WALK, ALONE);
        let mut seen = Vec::new();
        for _ in 0..9 {
            seen.push(playing.index());
            playing.advance(Duration::from_secs_f32(WALK.hold));
        }
        assert_eq!(seen, vec![12, 13, 14, 15, 12, 13, 14, 15, 12]);
    }

    #[test]
    fn asking_for_the_clip_already_playing_does_not_restart_it() {
        let mut playing = Playing::new(WALK, ALONE);
        playing.advance(Duration::from_secs_f32(WALK.hold));
        playing.play(WALK);
        assert_eq!(playing.index(), 13, "the walk started over");

        playing.play(FLY);
        assert_eq!(playing.index(), 0, "a new clip starts at its first frame");
    }

    #[test]
    fn a_bounce_walks_out_and_back_without_repeating_either_end() {
        let mut playing = Playing::new(SWAY, ALONE);
        let mut seen = Vec::new();
        for _ in 0..9 {
            seen.push(playing.index());
            playing.advance(Duration::from_secs_f32(SWAY.hold));
        }
        assert_eq!(seen, vec![2, 3, 4, 5, 4, 3, 2, 3, 4]);
        assert!(!playing.done(), "a bounce is never finished");
    }

    #[test]
    fn a_run_may_carry_on_past_the_end_of_its_row() {
        let mut playing = Playing::new(
            Clip {
                row: 1,
                column: 2,
                frames: 4,
                hold: 0.1,
                play: Play::Loop,
            },
            ALONE,
        );
        let mut seen = Vec::new();
        for _ in 0..5 {
            seen.push(playing.index());
            playing.advance(Duration::from_secs_f32(0.1));
        }
        assert_eq!(seen, vec![6, 7, 8, 9, 6], "the run stopped at the row end");
    }

    #[test]
    fn a_clip_can_be_taken_up_part_way_through() {
        let mut playing = Playing::new(WALK, ALONE);
        playing.enter(SWAY, 2);
        assert_eq!(playing.index(), 4, "it did not start where it was told to");

        playing.advance(Duration::from_secs_f32(SWAY.hold));
        playing.enter(SWAY, 2);
        assert_eq!(
            playing.index(),
            5,
            "entering restarted a clip already running"
        );
    }

    #[test]
    fn shifting_to_another_copy_of_the_sheet_does_not_disturb_the_clip() {
        let mut playing = Playing::new(WALK, ALONE);
        playing.advance(Duration::from_secs_f32(WALK.hold));
        assert_eq!(playing.index(), 13);

        playing.shift(Cells {
            columns: 4,
            first: 16,
        });
        assert_eq!(playing.index(), 16 + 13);

        playing.advance(Duration::from_secs_f32(WALK.hold));
        assert_eq!(playing.index(), 16 + 14, "the clip restarted");
    }

    #[test]
    fn a_clip_can_be_parked_on_the_pose_it_ends_in() {
        let mut playing = Playing::new(WALK, ALONE);
        playing.hold(SETTLE);
        assert_eq!(playing.index(), 11, "it did not park on the last frame");
        assert!(playing.done());

        playing.advance(Duration::from_secs_f32(SETTLE.hold * 4.0));
        assert_eq!(playing.index(), 11);
    }

    #[test]
    fn a_stopped_clip_can_be_asked_for_again() {
        let mut playing = Playing::new(SETTLE, ALONE);
        for _ in 0..10 {
            playing.advance(Duration::from_secs_f32(SETTLE.hold));
        }
        assert!(playing.done(), "it should have run out");

        playing.play(SETTLE);
        assert!(playing.done(), "play restarted a clip it was already on");

        playing.restart(SETTLE);
        assert_eq!(playing.index(), 8);
        assert!(!playing.done());
    }

    #[test]
    fn a_play_once_clip_stops_on_its_last_frame() {
        let mut playing = Playing::new(SETTLE, ALONE);
        let mut seen = Vec::new();
        for _ in 0..12 {
            seen.push(playing.index());
            playing.advance(Duration::from_secs_f32(SETTLE.hold));
        }
        assert_eq!(seen, vec![8, 9, 10, 11, 11, 11, 11, 11, 11, 11, 11, 11]);
        assert!(playing.done(), "it is still playing");

        playing.play(WALK);
        playing.play(SETTLE);
        assert_eq!(playing.index(), 8);
        assert!(!playing.done());
    }

    #[test]
    fn a_looping_clip_is_never_done() {
        let mut playing = Playing::new(WALK, ALONE);
        for _ in 0..12 {
            assert!(!playing.done(), "a walk stopped walking");
            playing.advance(Duration::from_secs_f32(WALK.hold));
        }
    }

    #[test]
    fn a_shared_sheet_offsets_every_cell_by_the_block_it_is_in() {
        let third = Cells {
            columns: 16,
            first: 8,
        };
        let mut playing = Playing::new(WALK, third);
        assert_eq!(playing.index(), 8 + 3 * 16);
        playing.advance(Duration::from_secs_f32(WALK.hold));
        assert_eq!(playing.index(), 8 + 3 * 16 + 1);
    }

    #[test]
    fn a_walk_ends_at_the_goal_and_stops_there() {
        let mut roaming = Roaming::new(Vec2::ZERO, 1.0);
        roaming.goal = Some(Vec2::new(30.0, 40.0));

        let mut steps = 0;
        while !roaming.step(20.0, 1.0 / 60.0, rareicon_world::WorldTime::default()) {
            steps += 1;
            assert!(steps < 1000, "the walk never arrived");
        }
        assert_eq!(roaming.at, Vec2::new(30.0, 40.0));
        assert!(roaming.goal.is_none(), "it is still walking somewhere");
        assert!(
            roaming.step(20.0, 1.0 / 60.0, rareicon_world::WorldTime::default()),
            "standing still is arrived"
        );
    }

    #[test]
    fn a_walk_does_not_go_through_a_cliff() {
        // On the lip of the test wall, heading for ground on the far side of it.
        let wall = Vec2::new(-2776.0, 6392.0);
        let lip = Vec2::new(wall.x, wall.y + crate::world::chunk::TILE_SIZE as f32);
        let mut roaming = Roaming::new(lip, 1.0);
        roaming.goal = Some(Vec2::new(wall.x, wall.y - 160.0));

        let mut steps = 0;
        while !roaming.step(20.0, 1.0 / 60.0, rareicon_world::WorldTime::default()) {
            assert!(
                crate::actor::solid::off_rock(roaming.at).is_none(),
                "walked into the wall at {}",
                roaming.at
            );
            steps += 1;
            assert!(steps < 1000, "the walk never gave up");
        }
        assert!(
            roaming.at.y > wall.y,
            "ended up past the wall at {}",
            roaming.at
        );
    }

    #[test]
    fn a_wanderer_beside_a_cliff_is_not_sent_into_it() {
        // Same test wall: from its lip, most of the reach lies on the far side of the rock.
        let wall = Vec2::new(-2776.0, 6392.0);
        let lip = Vec2::new(wall.x, wall.y + crate::world::chunk::TILE_SIZE as f32);
        let mut roaming = Roaming::new(lip, 1.0);
        let mut blocked = 0;
        let mut moved = 0;
        for _ in 0..200 {
            blocked += usize::from(!walk_is_clear(lip, roaming.somewhere(lip, 160.0, None)));
            let goal = roaming.somewhere_afoot(lip, 160.0, None);
            moved += usize::from(goal != lip);
            assert!(
                walk_is_clear(lip, goal),
                "sent from {lip} into the wall at {goal}"
            );
        }
        assert!(blocked > 0, "the test wall blocks nothing");
        assert!(moved > 0, "it never found anywhere to go");
    }

    /// Alone, a creature at a village's edge is neither sent into it nor
    /// walked into it on the way somewhere else: the server's rule, here too.
    #[test]
    fn a_wanderer_by_a_village_keeps_out_of_it() {
        use rareicon_world::fauna::wild;
        let size = crate::world::chunk::TILE_SIZE as f32;
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * size;
        let village = &rareicon_world::settlement::settlements()[0];
        let (edge, built) = (0..village.extent.y)
            .flat_map(|y| (0..village.extent.x).map(move |x| IVec2::new(x, y)))
            .map(|off| village.origin + off)
            .filter(|tile| rareicon_world::structures::covers(*tile))
            .find_map(|tile| {
                [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y]
                    .into_iter()
                    .map(|way| middle(tile + way))
                    .find(|at| wild(*at) && crate::actor::solid::off_rock(*at).is_none())
                    .map(|at| (at, middle(tile)))
            })
            .expect("a village has an edge");
        let mut roaming = Roaming::new(edge, 1.0);
        roaming.goal = Some(edge + (built - edge) * 6.0);
        let mut steps = 0;
        while !roaming.step(20.0, 1.0 / 60.0, rareicon_world::WorldTime::default()) {
            assert!(
                wild(roaming.at),
                "walked into the village at {}",
                roaming.at
            );
            steps += 1;
            assert!(steps < 1000, "the walk never gave up");
        }
        for _ in 0..200 {
            let goal = roaming.somewhere_afoot(edge, 160.0, None);
            assert!(wild(goal), "sent into the village at {goal}");
        }
    }

    #[test]
    fn a_biased_goal_is_in_the_half_asked_for() {
        let mut roaming = Roaming::new(Vec2::ZERO, 1.0);
        let away = Vec2::new(-1.0, 0.0);
        for _ in 0..200 {
            let goal = roaming.somewhere(Vec2::ZERO, 100.0, Some(away));
            assert!(
                goal.normalize().dot(away) >= -1e-3,
                "fled to {goal}, back past the thing it was fleeing"
            );
            assert!(goal.length() <= 100.0 + 1e-3, "flew {goal} past its reach");
        }
    }

    #[test]
    fn two_animals_in_the_same_place_do_not_roll_alike() {
        // Same tile, so the same seed: the stream must advance with each roll.
        let mut one = Roaming::new(Vec2::new(4.0, 4.0), 1.0);
        let rolls: Vec<f32> = (0..8).map(|_| one.roll()).collect();
        assert!(
            rolls.windows(2).any(|pair| pair[0] != pair[1]),
            "the stream stood still: {rolls:?}"
        );
    }
}
