//! Getting round what is in the way, for whoever is doing the walking.
//!
//! The rule is here rather than in either end because both ends need it and
//! neither can be the one that has it: the client steers a party alone, the
//! server steers the same party online, and a party that grazes past a boulder
//! in one mode and presses into it in the other is one decision made twice.
//!
//! What counts as in the way is the caller's -- a client has an index of
//! everything it drew, a server has the procedural stone and what it knows has
//! been mined since -- so this takes it as a question to ask rather than a
//! world to look at.

use bevy_math::Vec2;

/// Radians, nearest first so a body grazes past obstacles, and past a right
/// angle so a body in a corner can back out.
pub const DEFLECTIONS: [f32; 9] = [0.0, 0.4, -0.4, 0.8, -0.8, 1.2, -1.2, 1.9, -1.9];

/// Seconds of travel a walker looks ahead. One frame ahead is too late to turn;
/// much further and a body swerves round things it would have passed anyway.
pub const LOOKS_AHEAD: f32 = 0.2;

/// Shares of [`LOOKS_AHEAD`] a heading is asked about, nearest last so the
/// cheapest answer is usually the first.
///
/// More than one because a single point at the far end steps over the near edge
/// of anything smaller than the stride: a walker turning obliquely past a
/// boulder found the far side clear and put its feet in the near one.
const PROBES: [f32; 2] = [1.0, 0.5];

/// The heading nearest `want` that is clear, or zero where nothing is.
///
/// `veer` is the way round that worked last time and is written back: two
/// deflections either side of a corner are equally good and the walker cannot
/// tell them apart, so without keeping one it takes turns at both and goes
/// nowhere. Only a step that actually closed on the goal -- `closer` -- may drop
/// it and try straight again, because a step sideways makes the straight line
/// look clear from the new spot, which is exactly the state the flip lives in.
pub fn around(
    here: Vec2,
    want: Vec2,
    veer: &mut f32,
    closer: bool,
    blocked: impl Fn(Vec2) -> bool,
) -> Vec2 {
    let clear = |turn: f32| {
        let tried = Vec2::from_angle(turn).rotate(want);
        PROBES
            .iter()
            .all(|share| !blocked(here + tried * LOOKS_AHEAD * share))
            .then_some(tried)
    };

    if *veer != 0.0
        && !closer
        && let Some(kept) = clear(*veer)
    {
        return kept;
    }
    if let Some(straight) = clear(0.0) {
        *veer = 0.0;
        return straight;
    }
    if *veer != 0.0
        && let Some(kept) = clear(*veer)
    {
        return kept;
    }
    for turn in DEFLECTIONS {
        if let Some(tried) = clear(turn) {
            *veer = turn;
            return tried;
        }
    }
    *veer = 0.0;
    Vec2::ZERO
}

/// How far a walker has to get from where it was for that to count as going
/// somewhere, in world units. Half a tile: a body pressed into a wall and
/// brought back out of it moves every step without ever leaving this.
pub const ROOM: f32 = crate::chunk::TILE_SIZE as f32 / 2.0;

/// How long a walker stays inside [`ROOM`] before it is taken to be stuck, in
/// seconds: one, which a walk covers several times over even sliding along a
/// wall, and which ordinary shoving between bodies does not reach. Seconds
/// and not steps, so a client drawing slowly gives up when the server does.
pub const GIVES_UP_SECS: f32 = 1.0;

/// Times the usual [`crate::route::budget`] a stalled walker's route is looked
/// for on, the once it is tried again before it gives up.
pub const RETRY_WIDENS: u32 = 2;

/// Where a walker last got to, how long it has been trying to leave it, and
/// the goal it gave up on.
///
/// Measured off the body rather than off how near it is to its goal. The way
/// up a cliff runs along it to the stair, often away from the goal first, and
/// a companion that counted that as getting no closer gave up a second into
/// the detour and stood at the foot of the stair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stall {
    since: Vec2,
    held: f32,
    /// The goal given up on, and the great doors' swing and the lifts' turn
    /// it was given up under.
    gave_up_on: Option<(Vec2, u64, i64)>,
    /// The goal tried again for on a wider budget, and where it had stalled.
    retried: Option<(Vec2, Vec2)>,
}

impl Default for Stall {
    fn default() -> Self {
        Self {
            since: Vec2::NAN,
            held: 0.0,
            gave_up_on: None,
            retried: None,
        }
    }
}

impl Stall {
    /// Counts `step` seconds of trying to walk from `at`, and says whether the
    /// walker has stayed inside [`ROOM`] for [`GIVES_UP_SECS`].
    pub fn stuck(&mut self, at: Vec2, step: f32) -> bool {
        // False for the first step too, when there is nowhere it was.
        if self.since.distance(at) <= ROOM {
            self.held += step;
        } else {
            self.since = at;
            self.held = 0.0;
        }
        self.is_stuck()
    }

    /// Whether it has stayed put long enough to be stuck, as last counted.
    pub fn is_stuck(&self) -> bool {
        // A hair under, so a second of fixed ticks summed in floats is one.
        self.held >= GIVES_UP_SECS - 1e-4
    }

    /// Where it has been held since.
    pub fn since(&self) -> Vec2 {
        self.since
    }

    /// A walker standing where it meant to is not stuck, however long it stands.
    pub fn rest(&mut self) {
        self.since = Vec2::NAN;
        self.held = 0.0;
        self.retried = None;
    }

    /// Whether a stuck walker is to try for `goal` once more, on
    /// [`RETRY_WIDENS`] times the budget. Not again until both goal and walker
    /// are a tile on, or a foe pacing over a wall would never be let go.
    pub fn retries(&mut self, goal: Vec2) -> bool {
        let tile = crate::chunk::TILE_SIZE as f32;
        if let Some((was, from)) = self.retried
            && (was.distance(goal) < tile || from.distance(self.since) < tile)
        {
            return false;
        }
        self.retried = Some((goal, self.since));
        self.held = 0.0;
        true
    }

    /// Times the usual budget the route to `goal` is looked for on.
    pub fn widens(&self, goal: Vec2) -> u32 {
        match self.retried {
            Some((was, _)) if was.distance(goal) < crate::chunk::TILE_SIZE as f32 => RETRY_WIDENS,
            _ => 1,
        }
    }

    /// Remembered so the walker stands rather than walking at the same wall
    /// again.
    pub fn give_up(&mut self, goal: Vec2, now: crate::WorldTime) {
        self.gave_up_on = Some((
            goal,
            crate::great_doors::swung(),
            crate::structures::turned(now),
        ));
        self.rest();
    }

    /// Forgets what it gave up on: a new order is not the old one.
    pub fn sets_off(&mut self) {
        self.gave_up_on = None;
        self.rest();
    }

    /// The goal it last gave up on, if it still stands given up.
    pub fn gave_up_on(&self) -> Option<Vec2> {
        self.gave_up_on.map(|(goal, ..)| goal)
    }

    /// Whether `goal` is the one given up on, or near it. One that has moved a
    /// tile is worth another try, and so is any once a great door has swung
    /// or a lift's mouth turned: a body held at a shut gate walks on when it
    /// opens.
    pub fn given_up(&mut self, goal: Vec2, now: crate::WorldTime) -> bool {
        match self.gave_up_on {
            Some((was, swung, lifts))
                if was.distance(goal) < crate::chunk::TILE_SIZE as f32
                    && swung == crate::great_doors::swung()
                    && lifts == crate::structures::turned(now) =>
            {
                true
            }
            Some(_) => {
                self.gave_up_on = None;
                false
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A walker held in one place gives up after the same second whether it
    /// is counted at sixty steps a second or ten: a client drawing slowly
    /// stands when the server's walker would.
    #[test]
    fn a_walker_gives_up_after_a_second_at_any_rate() {
        for rate in [10.0_f32, 30.0, 60.0, 144.0] {
            let mut stall = Stall::default();
            let steps = (0..400)
                .position(|_| stall.stuck(Vec2::ZERO, 1.0 / rate))
                .expect("never gave up");
            // The first step only marks where it was.
            let held = steps as f32 / rate;
            assert!(
                (held - GIVES_UP_SECS).abs() < 1.5 / rate,
                "at {rate}: {held}s"
            );
        }
    }

    /// Nothing in the way is the straight line, and the memory is dropped so the
    /// next corner starts from scratch.
    #[test]
    fn open_ground_is_walked_straight_across() {
        let mut veer = 1.2;
        let went = around(Vec2::ZERO, Vec2::X * 26.0, &mut veer, true, |_| false);

        assert_eq!(went, Vec2::X * 26.0);
        assert_eq!(veer, 0.0);
    }

    /// A wall across the straight line is gone round rather than pressed into,
    /// and the turn is one of the ladder's.
    #[test]
    fn something_in_the_way_is_grazed_past() {
        let want = Vec2::X * 26.0;
        let mut veer = 0.0;
        let went = around(Vec2::ZERO, want, &mut veer, false, |ahead| {
            ahead.y.abs() < 1.0
        });

        assert_ne!(went, Vec2::ZERO, "it stood still with a way round open");
        assert!(went.y.abs() > 0.0, "it went straight at the wall");
        assert!(
            DEFLECTIONS.contains(&veer),
            "{veer} is not one of the turns"
        );
        assert!(
            (went.length() - want.length()).abs() < 0.001,
            "the deflection changed the pace"
        );
    }

    /// The way round that worked is kept while a walker is getting no closer, or
    /// it takes turns at two equally good deflections and stays where it is.
    #[test]
    fn the_way_round_that_worked_is_kept_until_it_pays() {
        let want = Vec2::X * 26.0;
        let blocked = |ahead: Vec2| ahead.y.abs() < 1.0;

        let mut veer = 0.0;
        let first = around(Vec2::ZERO, want, &mut veer, false, blocked);
        let chose = veer;
        let again = around(Vec2::ZERO, want, &mut veer, false, blocked);

        assert_eq!(veer, chose, "it changed its mind having got nowhere");
        assert_eq!(first, again);
    }

    /// Boxed in, a walker stands still: a heading of nothing is what tells the
    /// caller it has nowhere to go.
    #[test]
    fn nowhere_to_go_is_said_rather_than_guessed() {
        let mut veer = 0.4;
        let went = around(Vec2::ZERO, Vec2::X * 26.0, &mut veer, false, |_| true);

        assert_eq!(went, Vec2::ZERO);
        assert_eq!(veer, 0.0);
    }

    /// A walk along a cliff to its stair goes away from the goal before it
    /// comes back, and is still a walk.
    #[test]
    fn a_detour_away_from_the_goal_is_not_a_stall() {
        let mut stall = Stall::default();
        let goal = Vec2::new(0.0, 200.0);
        let mut at = Vec2::ZERO;
        for _ in 0..600 {
            assert!(!stall.stuck(at, 1.0 / 60.0), "gave up walking away at {at}");
            at.x += 2.0;
        }
        assert!(at.distance(goal) > goal.length(), "never went away");
    }

    #[test]
    fn a_body_pressed_into_a_wall_is_stuck_and_waits_for_the_goal_to_move() {
        let mut stall = Stall::default();
        let goal = Vec2::new(0.0, 200.0);
        let now = crate::WorldTime::default();
        let stuck = (0..120).any(|step| stall.stuck(Vec2::Y * (step % 2) as f32 * 2.0, 1.0 / 60.0));
        assert!(stuck, "a body going nowhere was never stuck");
        stall.give_up(goal, now);
        assert!(stall.given_up(goal + Vec2::X * 4.0, now));
        assert!(
            !stall.given_up(goal + Vec2::X * 40.0, now),
            "a moved goal was not tried again"
        );
        assert!(
            !stall.given_up(goal, now),
            "the moved goal's let-go did not stick"
        );
    }

    #[test]
    fn a_stalled_walker_tries_again_once_on_a_wider_budget() {
        let mut stall = Stall::default();
        let goal = Vec2::new(0.0, 200.0);
        let holds =
            |stall: &mut Stall, at: Vec2| (0..120).position(|_| stall.stuck(at, 1.0 / 60.0));
        holds(&mut stall, Vec2::ZERO).expect("never stalled");
        assert_eq!(stall.widens(goal), 1);
        assert!(stall.retries(goal), "gave up without another try");
        assert_eq!(stall.widens(goal), RETRY_WIDENS);
        assert_eq!(stall.widens(goal + Vec2::X * 40.0), 1);

        let again = holds(&mut stall, Vec2::ZERO).expect("never stalled again");
        assert!(again >= 58, "given only {again} ticks to try");
        assert!(!stall.retries(goal), "tried twice for one goal");
        assert!(
            !stall.retries(goal + Vec2::X * 40.0),
            "tried again from the same spot for a goal that moved"
        );
        stall.rest();
        assert_eq!(stall.widens(goal), 1);

        holds(&mut stall, Vec2::ZERO).expect("never stalled after a rest");
        assert!(stall.retries(goal), "a rest did not clear the last try");
        let on = Vec2::X * 40.0;
        holds(&mut stall, on).expect("never stalled further on");
        assert!(!stall.retries(goal), "tried twice for one goal");
        assert!(stall.retries(goal + on), "a new stall got no try");
    }
}
