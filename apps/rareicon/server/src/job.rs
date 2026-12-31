//! Work any body can be given: a run of spots to walk to and work in turn,
//! each worked with so many blows of a deed. The body is walked there by the
//! one walker and swings as a companion at a job does; what each spot's work
//! comes to is the giver's, told by a [`Worked`] as each is done. Nothing of
//! what the work is goes on the wire but the swing.

use std::collections::VecDeque;

use bevy::prelude::*;
use mmorpg_net::dim2::{
    Deed, Downed, Errand, Planted, Position, Toiling, Velocity, blow_cost, pay,
};
use rareicon_world::structures::HouseKey;

use crate::conduct::Conduct;
use crate::dormant::Dormant;
use crate::session::Fallen;

/// What a job is for: its giver's, to know what each spot's work comes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    /// Sowing a farm's field, by its south-west tile.
    Sow { field: IVec2 },
    /// Reaping a farm's field, by its south-west tile.
    Reap { field: IVec2 },
    /// Felling a tree for the house a woodcutter works in.
    Fell { house: HouseKey },
    /// Mining a stone for the house a miner works in.
    Mine { house: HouseKey },
    /// Fishing the water for the house a fisher works in.
    Fish { house: HouseKey },
}

/// A run of spots to work, the first being worked.
#[derive(Component, Debug, Clone)]
#[require(crate::navigate::Navigating)]
pub struct Job {
    kind: JobKind,
    deed: Deed,
    spots: VecDeque<(IVec2, Vec2)>,
    blows: u16,
    left: u16,
    pace: f32,
    next: Timer,
    /// Whether it has got to the spot at hand: from then on a nudge from
    /// the crowd does not walk it back.
    held: bool,
}

/// Seconds between blows.
const BLOW: f32 = 0.9;

/// How far past its reach a body that has got to its spot may be eased by
/// those working beside it and still work it, as a share of its reach.
const HOLDS_WITHIN: f32 = 1.5;

impl Job {
    /// `spots` (each a tile and the point in it to stand at) worked with
    /// `blows` of `deed` apiece, walked between at `pace`.
    pub fn new(kind: JobKind, deed: Deed, spots: Vec<(IVec2, Vec2)>, blows: u16, pace: f32) -> Job {
        Job {
            kind,
            deed,
            spots: spots.into(),
            blows: blows.max(1),
            left: blows.max(1),
            pace,
            next: Timer::from_seconds(BLOW, TimerMode::Repeating),
            held: false,
        }
    }

    /// What it is for.
    pub fn kind(&self) -> JobKind {
        self.kind
    }

    /// Every tile it is set to work, the one at hand first: what it has
    /// claimed, which nobody else should be set to.
    pub(crate) fn tiles(&self) -> impl Iterator<Item = IVec2> + '_ {
        self.spots.iter().map(|(tile, _)| *tile)
    }

    /// The one at hand done or given up: the next.
    fn pop(&mut self) {
        self.spots.pop_front();
        self.left = self.blows;
        self.next.reset();
        self.held = false;
    }
}

/// A spot's work done by `body`.
#[derive(Message, Clone, Copy, Debug)]
pub struct Worked {
    pub body: Entity,
    pub kind: JobKind,
    /// Which spot.
    #[cfg_attr(not(test), allow(dead_code))]
    pub tile: IVec2,
}

pub struct JobPlugin;

impl Plugin for JobPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Worked>()
            .add_message::<crate::tools::Struck>()
            .init_resource::<crate::notches::Notches>()
            .init_resource::<crate::cracks::Cracks>()
            .add_observer(put_down::<Dormant>)
            .add_observer(put_down::<Fallen>)
            .add_observer(put_down::<crate::villagers::Sheltering>)
            .add_systems(
                FixedUpdate,
                work.in_set(crate::navigate::NavSet::Decide)
                    .after(crate::villagers::GoAbout),
            );
    }
}

/// A body that dozes off or falls puts its job down: its giver's clock
/// settles what it was at, and a fresh one is handed out when it is up.
fn put_down<T: Component>(added: On<Add<T>>, mut commands: Commands) {
    if let Ok(mut body) = commands.get_entity(added.entity) {
        body.remove::<(Job, Toiling)>();
    }
}

/// A body at a job: up, awake, and not felled or rooted.
type Up = (
    Without<Fallen>,
    Without<Downed>,
    Without<Planted>,
    Without<Dormant>,
);

/// A body at a job, and what walking it there takes.
type Worker = (
    Entity,
    &'static mut Job,
    &'static Position,
    &'static mut Velocity,
    Option<&'static Toiling>,
    Option<&'static Conduct>,
    &'static mut crate::navigate::Navigating,
    Option<&'static mmorpg_net::dim2::Wearing>,
    Option<&'static mut crate::lungs::Lungs>,
);

/// The blows struck at each tree and stone, shared by everybody at it, and
/// each told as struck by its body.
#[derive(bevy::ecs::system::SystemParam)]
struct Shared<'w> {
    notches: ResMut<'w, crate::notches::Notches>,
    cracks: ResMut<'w, crate::cracks::Cracks>,
    struck: MessageWriter<'w, crate::tools::Struck>,
    ground: Res<'w, crate::ground::Ground>,
    hours: Res<'w, crate::hours::Hours>,
}

/// Walks each body to its job's spot at hand and works it: out of reach it
/// asks the walker, in reach it swings, and when a spot's blows are done it
/// tells its giver and goes on to the next. A spot the walker cannot get it
/// to is given up, not pressed into.
fn work(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    asking: crate::navigate::Asking,
    mut worked: MessageWriter<Worked>,
    mut shared: Shared,
    mut workers: Query<Worker, Up>,
) {
    let tick = asking.tick();
    for (body, mut job, at, mut velocity, toiling, conduct, mut navigating, wearing, mut lungs) in
        &mut workers
    {
        // A fight comes first: it walks itself, and the job waits.
        if conduct.is_some_and(|conduct| conduct.walks_itself() || conduct.engaged()) {
            if toiling.is_some() {
                commands.entity(body).remove::<Toiling>();
            }
            continue;
        }
        let Some(&(tile, spot)) = job.spots.front() else {
            commands.entity(body).remove::<(Job, Toiling)>();
            continue;
        };
        let errand = Errand {
            at: spot,
            reach: job.deed.reach(),
        };
        let holding = job.held && spot.distance(at.0) <= errand.reach * HOLDS_WITHIN;
        if !errand.arrived(at.0) && !holding {
            job.held = false;
            if navigating.stalled() {
                job.pop();
                continue;
            }
            navigating.close(spot, job.pace, errand.reach, tick);
            job.next.reset();
            if toiling.is_some() {
                commands.entity(body).remove::<Toiling>();
            }
            continue;
        }
        job.held = true;
        if velocity.0 != Vec2::ZERO {
            crate::walk::head(&mut velocity, Vec2::ZERO);
        }
        job.next.tick(time.delta());
        if !job.next.just_finished() {
            continue;
        }
        // A blow costs a hand what it costs a companion: short of it, it
        // stands and gets its breath back.
        let pool = lungs.as_deref_mut().map(|lungs| &mut lungs.0);
        if blow_cost(job.deed).is_some_and(|cost| !pay(pool, cost)) {
            continue;
        }
        // As a player's swing is refused with nothing in hand for it: a tool
        // broken at the last blow stands the body down until it has another.
        if wearing.is_some_and(|wearing| !crate::tools::holds_tool(wearing, job.deed)) {
            commands.entity(body).remove::<(Job, Toiling)>();
            continue;
        }
        let care = crate::payout::hand_care(job.deed, tile, &shared.ground, shared.hours.0);
        shared
            .struck
            .write_batch(crate::tools::Struck::careful(body, job.deed, care));
        job.left = job.left.saturating_sub(1);
        // A tree's or a stone's blows are counted once, whoever strikes
        // them, so its notches show and it falls once.
        let struck = match job.kind {
            JobKind::Fell { .. } => Some(shared.notches.strike(tile)),
            JobKind::Mine { .. } => Some(shared.cracks.strike(tile)),
            _ => None,
        };
        if let Some(struck) = struck {
            let left = u32::from(job.blows).saturating_sub(struck);
            job.left = job.left.min(u16::try_from(left).unwrap_or(u16::MAX));
        }
        commands.entity(body).insert(Toiling {
            deed: job.deed,
            toward: spot - at.0,
            blow: toiling.map_or(0, |toiling| toiling.blow.wrapping_add(1)),
        });
        if job.left > 0 {
            continue;
        }
        worked.write(Worked {
            body,
            kind: job.kind,
            tile,
        });
        job.pop();
        if job.spots.is_empty() {
            commands.entity(body).remove::<(Job, Toiling)>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hours::Hours;
    use crate::route::Headway;
    use mmorpg_net::dim2::Storey;
    use rareicon_world::WorldTime;

    #[derive(Resource, Default)]
    struct Done(Vec<IVec2>);

    fn count(mut worked: MessageReader<Worked>, mut done: ResMut<Done>) {
        done.0.extend(worked.read().map(|work| work.tile));
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(WorldTime::from_days(3.4)))
            .init_resource::<Done>()
            .add_plugins((crate::navigate::NavPlugin, JobPlugin))
            .add_systems(FixedUpdate, count.after(work));
        app
    }

    fn tick(app: &mut App, seconds: f32) {
        let step = 1.0 / 30.0;
        for _ in 0..(seconds / step) as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut().run_schedule(FixedUpdate);
        }
    }

    fn body(app: &mut App, at: Vec2, job: Job) -> Entity {
        app.world_mut()
            .spawn((
                job,
                Position(at),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
                Headway::default(),
            ))
            .id()
    }

    fn spot(tile: IVec2) -> (IVec2, Vec2) {
        let size = rareicon_world::TILE_SIZE as f32;
        (tile, (tile.as_vec2() + Vec2::splat(0.5)) * size)
    }

    /// A body walks to each spot in turn, works it, says so, and is done.
    #[test]
    fn a_body_works_two_spots_in_turn_and_is_done() {
        let mut app = app();
        let spots = vec![spot(IVec2::new(2, 0)), spot(IVec2::new(2, 2))];
        let worker = body(
            &mut app,
            Vec2::new(8.0, 8.0),
            Job::new(
                JobKind::Sow { field: IVec2::ZERO },
                Deed::Till,
                spots,
                2,
                rareicon_world::sheet::WALK_SPEED,
            ),
        );
        tick(&mut app, 20.0);
        assert_eq!(
            app.world().resource::<Done>().0,
            vec![IVec2::new(2, 0), IVec2::new(2, 2)]
        );
        assert!(app.world().get::<Job>(worker).is_none(), "never stood down");
        assert!(
            app.world().get::<Toiling>(worker).is_none(),
            "still swinging"
        );
    }

    /// A felling pays for each blow as a companion's does, and a body with
    /// nothing left stands at its tree rather than swinging for free.
    #[test]
    fn a_blow_at_a_tree_is_paid_for_and_refused_on_less() {
        use crate::lungs::Lungs;
        use mmorpg_net::dim2::AXE_COST;
        let fell = || {
            Job::new(
                JobKind::Sow { field: IVec2::ZERO },
                Deed::Chop,
                vec![spot(IVec2::ZERO)],
                50,
                rareicon_world::sheet::WALK_SPEED,
            )
        };
        let at = spot(IVec2::ZERO).1;
        let lungs = |current| {
            Lungs(mmorpg_net::Energy {
                current,
                max: current.max(1),
            })
        };
        for (left, swings) in [(AXE_COST * 2, true), (AXE_COST - 1, false)] {
            let mut app = app();
            let worker = body(&mut app, at, fell());
            app.world_mut().entity_mut(worker).insert(lungs(left));
            tick(&mut app, BLOW * 2.5);
            let toiling = app.world().get::<Toiling>(worker).is_some();
            assert_eq!(toiling, swings, "with {left} left");
            let now = app.world().get::<Lungs>(worker).unwrap().current;
            match swings {
                true => assert_eq!(now, 0, "two blows for nothing"),
                false => assert_eq!(now, left, "billed for a refused blow"),
            }
        }
    }

    /// A spot the walker cannot get it to is given up rather than pressed
    /// into: a body that gets nowhere toward its spots gives each up, works
    /// none, and is done.
    #[test]
    fn a_spot_it_cannot_reach_is_given_up() {
        let mut app = app();
        let worker = body(
            &mut app,
            Vec2::new(8.0, 8.0),
            Job::new(
                JobKind::Reap { field: IVec2::ZERO },
                Deed::Harvest,
                vec![spot(IVec2::new(9, 0)), spot(IVec2::new(9, 4))],
                1,
                0.0,
            ),
        );
        tick(&mut app, 30.0);
        assert!(
            app.world().resource::<Done>().0.is_empty(),
            "worked from afar"
        );
        assert!(
            app.world().get::<Job>(worker).is_none(),
            "still pressing on"
        );
        assert_eq!(
            app.world().get::<Position>(worker).unwrap().0,
            Vec2::new(8.0, 8.0)
        );
    }

    /// A tree's blows are counted once, whoever strikes them: one others
    /// have all but felled falls to a woodcutter's first blow.
    #[test]
    fn a_tree_others_have_notched_falls_sooner() {
        let mut app = app();
        let (tile, at) = spot(IVec2::new(2, 0));
        for _ in 0..4 {
            app.world_mut()
                .resource_mut::<crate::notches::Notches>()
                .strike(tile);
        }
        let house = rareicon_world::structures::HouseKey {
            id: 1,
            region: None,
        };
        body(
            &mut app,
            at,
            Job::new(
                JobKind::Fell { house },
                Deed::Chop,
                vec![(tile, at)],
                5,
                rareicon_world::sheet::WALK_SPEED,
            ),
        );
        tick(&mut app, BLOW * 1.5);
        assert_eq!(app.world().resource::<Done>().0, vec![tile], "not felled");
    }

    /// A body eased off its spot by those beside it, a little past its
    /// reach, keeps working it rather than walking back each time.
    #[test]
    fn a_body_jostled_off_its_spot_keeps_working_it() {
        let mut app = app();
        let (tile, at) = spot(IVec2::new(2, 0));
        let worker = body(
            &mut app,
            at,
            Job::new(
                JobKind::Sow { field: IVec2::ZERO },
                Deed::Till,
                vec![(tile, at)],
                3,
                rareicon_world::sheet::WALK_SPEED,
            ),
        );
        tick(&mut app, 0.2);
        let claimed: Vec<IVec2> = app.world().get::<Job>(worker).unwrap().tiles().collect();
        assert_eq!(claimed, vec![tile]);
        let eased = at + Vec2::X * (Deed::Till.reach() * 1.3 + 2.0);
        for _ in 0..120 {
            app.world_mut().get_mut::<Position>(worker).unwrap().0 = eased;
            tick(&mut app, 1.0 / 30.0);
        }
        assert_eq!(app.world().resource::<Done>().0, vec![tile], "never worked");
    }

    /// A villager at a job is not walked to where its day has it.
    #[test]
    fn a_villager_at_a_job_is_left_to_it() {
        let mut app = app();
        app.add_systems(
            FixedUpdate,
            crate::villagers::go_about
                .in_set(crate::navigate::NavSet::Decide)
                .in_set(crate::villagers::GoAbout),
        );
        let villager = rareicon_world::villagers::villagers()[0].clone();
        let far = villager.goal(WorldTime::from_days(3.4)).at;
        let worker = body(
            &mut app,
            Vec2::new(8.0, 8.0),
            Job::new(
                JobKind::Sow { field: IVec2::ZERO },
                Deed::Till,
                vec![spot(IVec2::new(2, 0)), spot(IVec2::new(2, 1))],
                50,
                rareicon_world::sheet::WALK_SPEED,
            ),
        );
        app.world_mut()
            .entity_mut(worker)
            .insert(crate::villagers::Lives(villager));
        tick(&mut app, 6.0);
        let at = app.world().get::<Position>(worker).unwrap().0;
        assert!(
            at.distance(spot(IVec2::new(2, 0)).1) < at.distance(far),
            "walked off to its day at {at}"
        );
        assert!(app.world().get::<Job>(worker).is_some());
    }
}
