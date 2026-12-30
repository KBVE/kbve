//! How a fight goes, as rules both ends keep: how a creature fights, read off
//! its row, and how long a struck body turns the next blow away.

use bevy_math::{IVec2, Vec2};

#[cfg(feature = "bevy")]
use bevy_ecs::prelude::Component;

use crate::chunk::world_to_tile;
use crate::route::{Field, Known, ROUTE_CAP, blocked};
use crate::rule::Rule;

/// The share of its reach a chaser closes to before it stops, so the blow it
/// throws next lands rather than falling a hair short.
const CLOSES_TO: f32 = 0.8;

/// World pixels a fighter's figure is drawn stepping in toward its quarry at
/// the height of a blow: what a place round a quarry is kept back by, with
/// [`ROCK`], or the figure is drawn in it.
pub const LUNGE: f32 = 4.0;
/// World pixels the figure rocks onto its front foot between blows.
pub const ROCK: f32 = 0.8;

/// How many leashes of walking a chaser will spend going round a cliff to
/// its quarry. Past that it lets go rather than grinding at the foot of the
/// rock for the whole fight.
const GOES_ROUND: f32 = 2.0;

/// The fight a row describes, when it describes one: a row with a reach and a
/// cadence fights, and one without does not.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fighter {
    /// How near a target comes before it is noticed, in world units.
    pub aggro: f32,
    /// How far a target it is fighting gets before it is let go.
    pub leash: f32,
    /// How near a target has to be to be struck.
    pub reach: f32,
    /// Seconds from one blow to the next.
    pub every: f32,
    /// World units a second it closes at, or `None` to fight where it stands.
    pub chase: Option<f32>,
    /// Seconds it stays roused after being struck, for one that does not
    /// strike first.
    pub riled_for: Option<f32>,
    /// Whether it goes for whoever comes near, or waits to be struck.
    pub first_strike: bool,
    /// Seconds from beginning a blow to its landing, so a blow is seen
    /// coming and can be stepped out of.
    pub windup: f32,
    /// Seconds from beginning a blow to the end of its clip, stood still for
    /// so the bite is not drawn sliding after whoever it was thrown at.
    pub blow: f32,
    /// How many reaches off a target can be when the blow lands and still be
    /// struck; further and it stepped out of it.
    pub misses_past: f32,
}

impl Fighter {
    /// Whether a target `away` is one to fight: noticed inside [`Self::aggro`],
    /// and held on to out to [`Self::leash`] once the fight has begun, so a
    /// target pacing the edge is not taken up and dropped every tick.
    pub fn holds(&self, away: f32, engaged: bool) -> bool {
        match engaged {
            true => away <= self.leash,
            false => away <= self.aggro,
        }
    }

    /// How far a body `size` times the one its row describes strikes from.
    /// Floored at half, so a slime split down to a speck still has an arm.
    pub fn reach_of(&self, size: f32) -> f32 {
        self.reach * size.max(0.5)
    }

    /// Whether a target `away` can be struck by a body of `size`.
    pub fn reaches(&self, away: f32, size: f32) -> bool {
        away <= self.reach_of(size)
    }

    /// Whether a blow begun on a target lands on it, now `away`: past
    /// [`Self::misses_past`] reaches it was dodged. The reach is the row's,
    /// whatever the size, as the art's swing is.
    pub fn lands(&self, away: f32) -> bool {
        away <= self.reach * self.misses_past
    }

    /// What a chase may spend on the way round, in the router's units.
    pub fn chase_budget(&self) -> u32 {
        ((self.leash * GOES_ROUND) as u32).min(ROUTE_CAP)
    }

    /// Which way a chaser at `at` goes for its quarry at `there`, or `None`
    /// where the walk round is further than it will go.
    ///
    /// Each end keeps its own cache in `field`; a field not yet worked out is
    /// the straight line until it is.
    pub fn chase<'a>(
        &self,
        at: Vec2,
        there: Vec2,
        known: &impl Known,
        field: impl FnOnce(IVec2, u32) -> Option<&'a Field>,
    ) -> Option<Vec2> {
        let straight = (there - at).normalize_or_zero();
        if !blocked(at, there, known) {
            return Some(straight);
        }
        let Some(field) = field(world_to_tile(there), self.chase_budget()) else {
            return Some(straight);
        };
        field.reach(at)?;
        Some(field.step(at).unwrap_or(straight))
    }

    /// One tick's step of a chase along `heading`, stopped short inside the
    /// reach of a body of `size` rather than walked into its quarry.
    pub fn closing(&self, heading: Vec2, away: f32, size: f32, speed: f32, step: f32) -> Vec2 {
        let room = (away - self.closes_to(size)).max(0.0);
        (heading * speed * step).clamp_length_max(room)
    }

    /// How far from its quarry a chaser of `size` stops: inside its reach.
    pub fn closes_to(&self, size: f32) -> f32 {
        self.reach_of(size) * CLOSES_TO
    }
}

/// Armour a shell lends while it is shut, in the runtime's tenths. With the
/// hide that is three against an armed swing of five; any more and every blow
/// falls to the damage floor of one, so weapons stop mattering.
pub const SHELL_ARMOR: u32 = 2 * crate::sheet::SCALE;

/// Seconds from starting to shut to being shut: the hide row to its last
/// frame. The frames it takes to pull in are soft, and a watching player gets
/// to use them.
pub const SHELL_SHUTS_IN: f32 = 3.0 * 0.08;

/// Seconds a snap holds the shell open: the eat row to its last frame.
pub const SNAP_OPENS_FOR: f32 = 3.0 * 0.1;

/// How far into its shell a creature that has one is, and so what the shell
/// turns aside.
#[cfg_attr(feature = "bevy", derive(Component))]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Tuck {
    /// Seconds since it began to shut, while it is shut or shutting.
    shut_for: Option<f32>,
    /// Seconds a snap still holds it open.
    open_for: f32,
}

impl Tuck {
    /// Pulls in, or stays in; shutting again does not start the retraction
    /// over.
    pub fn shut(&mut self) {
        self.shut_for.get_or_insert(0.0);
    }

    /// Comes out.
    pub fn open(&mut self) {
        self.shut_for = None;
    }

    /// Whether it is in, or on its way in.
    pub fn is_shut(&self) -> bool {
        self.shut_for.is_some()
    }

    /// Whether it is all the way in, which is where a shelled creature
    /// strikes from.
    pub fn ready(&self) -> bool {
        self.shut_for.is_some_and(|shut| shut >= SHELL_SHUTS_IN)
    }

    /// A snap: the head is out, and the shell turns nothing until it is back.
    pub fn snap(&mut self) {
        self.open_for = SNAP_OPENS_FOR;
    }

    /// Runs the retraction and the snap on by `step` seconds.
    pub fn tick(&mut self, step: f32) {
        if let Some(shut) = self.shut_for.as_mut() {
            *shut += step;
        }
        self.open_for = (self.open_for - step).max(0.0);
    }

    /// What the shell turns aside right now, in tenths.
    pub fn armor(&self) -> u32 {
        match self.ready() && self.open_for <= 0.0 {
            true => SHELL_ARMOR,
            false => 0,
        }
    }
}

/// How many reaches past its target a row's blow still lands at. A row not
/// here lands only within its reach. When it lands is its art's
/// ([`crate::art::Art::windup`]).
pub(crate) fn misses_past(slug: &str) -> f32 {
    match slug {
        "poison-slime" | "demonic-slime" | "volcanic-slime" => 1.4,
        "box-turtle" => 1.3,
        _ => 1.0,
    }
}

/// Seconds one attacker waits before its next blow on the same body lands:
/// enough that one blow lands once, and short of the quickest any body
/// swings, a player's at 0.45 s. At 0.6 every second swing a player threw at
/// one body was turned away after it had been paid for.
pub const RECOVERY: f32 = 0.4;

/// Seconds from a sword swing beginning to its blow landing: where the clip
/// draws the blade through, so a blow can be seen coming and stepped out of.
pub const SWING_LANDS: f32 = 0.18;

/// Cosine of a swing's half-angle. Narrower and a swing visibly passing
/// through a creature just off-axis misses it.
pub const ARC: f32 = 0.35;

/// World units within which the way to a target is a rounding error, so it is
/// hit whichever way the swing faces.
pub const AT_ARMS_LENGTH: f32 = 12.0;

/// Whether a target `off` from the striker and `gap` from it, height and all,
/// is inside a swing thrown `toward`: the one arc the client aims by and the
/// server holds a blow to. A swing whose way nobody said is not held to one.
pub fn in_arc(off: bevy_math::Vec2, gap: f32, toward: bevy_math::Vec2) -> bool {
    toward == bevy_math::Vec2::ZERO || gap <= AT_ARMS_LENGTH || (off / gap).dot(toward) >= ARC
}

/// Seconds more a creature's blow at a player takes to land than its
/// [`Fighter::windup`]: a player sees the blow begin a tenth of a second and
/// half a round trip late, and its step away reaches the server half a round
/// trip after that, so a wind-up a player could see and step out of alone
/// could not be stepped out of online.
pub const SEEN_LATE: f32 = 0.15;

/// Seconds a creature goes without a fight or a blow on it before it mends:
/// long enough that a foe stepping back between blows is still in one.
pub const MENDS_AFTER: f32 = 3.0;

/// Seconds a creature that has given up a fight takes to mend from nothing to
/// whole: led off its ground, struck and left, it was struck again on its way
/// home as hurt as it was left, and worn down a few blows at a time.
pub const MENDS_IN: f32 = 5.0;

/// Seconds between any two blows on one body, whoever lands them: about eight
/// a second, so a crowd is worse than one enemy but survivable. A cap on
/// blows, not damage, so weak and strong crowds still differ.
pub const CROWD: f32 = 0.125;

/// The windows a struck body turns blows away in, keyed by whatever number
/// each end names an attacker by.
///
/// Per attacker, since [`RECOVERY`] is about one attacker's animation; a single
/// shared window made twenty attackers land no more than two. [`CROWD`] is the
/// floor between any two blows.
#[cfg_attr(feature = "bevy", derive(Component))]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Guard {
    /// A list, not a map: a handful of entries even in a swarm.
    against: Vec<(u64, f32)>,
    any: f32,
}

impl Guard {
    /// Whether a blow from `attacker` is turned away. One with no attacker (a
    /// fall, a fire) is held to [`CROWD`] alone, so they cannot stack in one
    /// frame.
    pub fn turns_away(&self, attacker: Option<u64>) -> bool {
        if self.any > 0.0 {
            return true;
        }
        let Some(attacker) = attacker else {
            return false;
        };
        self.against
            .iter()
            .any(|(who, left)| *who == attacker && *left > 0.0)
    }

    /// A blow from `attacker` got through: both windows start again. In place,
    /// so a second attacker does not wipe the first one's window.
    pub fn landed(&mut self, attacker: Option<u64>) {
        self.any = CROWD;
        let Some(attacker) = attacker else { return };
        match self.against.iter_mut().find(|(who, _)| *who == attacker) {
            Some((_, left)) => *left = RECOVERY,
            None => self.against.push((attacker, RECOVERY)),
        }
    }

    /// Runs every window on by `step` seconds and drops the finished ones, so
    /// the list stays the size of the crowd.
    pub fn tick(&mut self, step: f32) {
        self.any = (self.any - step).max(0.0);
        for (_, left) in &mut self.against {
            *left -= step;
        }
        self.against.retain(|(_, left)| *left > 0.0);
    }

    /// Whether nothing is held against anybody, so the guard can come off.
    pub fn spent(&self) -> bool {
        self.any <= 0.0 && self.against.is_empty()
    }
}

/// What a blow from a body at `from` on one at `on` is multiplied by for the
/// ground between them: [`Rule::HigherGround`]'s share, more from above and
/// less from below, by higher or lower and not by how many levels. Nothing
/// where either level is not known yet, since working one out is more than a
/// blow has.
pub fn height_share(from: Vec2, on: Vec2) -> f32 {
    shared_by_height(level_known(from), level_known(on))
}

/// Whether a blow from a body at `from` on one at `on`, whose front is `front`,
/// comes from behind it: more than a third of a turn off its front. A body with
/// no front has no behind.
pub fn from_behind(from: Vec2, on: Vec2, front: Vec2) -> bool {
    let (way, front) = ((from - on).normalize_or_zero(), front.normalize_or_zero());
    way != Vec2::ZERO && front != Vec2::ZERO && way.dot(front) < BEHIND
}

/// The cosine of a third of a turn: past it, a blow is from behind.
const BEHIND: f32 = -0.5;

/// What a blow from behind is multiplied by.
pub fn rear_share() -> f32 {
    Rule::RearBlow.share().more
}

fn level_known(at: Vec2) -> Option<i32> {
    let tile = world_to_tile(at);
    crate::laid::height(tile).or_else(|| {
        crate::levels_worked(crate::chunk::ChunkCoord::from_tile(tile))
            .then(|| crate::height::height(tile))
    })
}

fn shared_by_height(from: Option<i32>, on: Option<i32>) -> f32 {
    let (Some(from), Some(on)) = (from, on) else {
        return 1.0;
    };
    let share = Rule::HigherGround.share();
    match from.cmp(&on) {
        std::cmp::Ordering::Greater => share.more,
        std::cmp::Ordering::Less => share.less,
        std::cmp::Ordering::Equal => 1.0,
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_blow_is_from_behind_only_well_off_the_front() {
        use super::from_behind;
        use bevy_math::Vec2;
        let on = Vec2::ZERO;
        assert!(from_behind(Vec2::new(-10.0, 0.0), on, Vec2::X));
        assert!(!from_behind(Vec2::new(10.0, 0.0), on, Vec2::X));
        assert!(
            !from_behind(Vec2::new(0.0, 10.0), on, Vec2::X),
            "the flank is not the back"
        );
        assert!(from_behind(Vec2::new(-10.0, 8.0), on, Vec2::X));
        assert!(
            !from_behind(Vec2::new(-10.0, 0.0), on, Vec2::ZERO),
            "no front, no behind"
        );
        assert!(super::rear_share() > 1.0);
    }

    #[test]
    fn a_blow_down_lands_harder_one_up_softer_and_one_across_as_it_was() {
        use super::shared_by_height;
        let share = crate::rule::Rule::HigherGround.share();
        assert_eq!(shared_by_height(Some(2), Some(1)), share.more);
        assert_eq!(
            shared_by_height(Some(3), Some(1)),
            share.more,
            "two levels read as one"
        );
        assert_eq!(shared_by_height(Some(1), Some(2)), share.less);
        assert_eq!(shared_by_height(Some(1), Some(1)), 1.0);
        assert_eq!(shared_by_height(None, Some(1)), 1.0);
        assert!(share.more > 1.0 && share.less < 1.0);
    }

    #[test]
    fn a_blow_between_two_worked_levels_takes_the_share() {
        use crate::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
        use bevy_math::IVec2;
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * TILE_SIZE as f32;
        let span = CHUNK_TILES as i32;
        let relief = (0..64).find_map(|n| {
            let chunk = ChunkCoord(IVec2::new(n % 8, n / 8) * 3);
            crate::work_out_levels(chunk);
            let mut seen = std::collections::BTreeMap::new();
            for y in 0..span {
                for x in 0..span {
                    let tile = chunk.origin_tile() + IVec2::new(x, y);
                    seen.entry(crate::height::height(tile)).or_insert(tile);
                }
            }
            let (_, &low) = seen.first_key_value()?;
            let (_, &high) = seen.last_key_value()?;
            (seen.len() > 1).then_some((low, high))
        });
        let (low, high) = relief.expect("no chunk near the origin has two levels");
        let share = crate::rule::Rule::HigherGround.share();
        assert_eq!(super::height_share(centre(high), centre(low)), share.more);
        assert_eq!(super::height_share(centre(low), centre(high)), share.less);
        assert_eq!(super::height_share(centre(low), centre(low)), 1.0);
    }
    use crate::sheet::NpcId;

    #[test]
    fn the_three_that_fight_say_how_in_their_rows() {
        let worm = NpcId::of("garden-worm")
            .fighter()
            .expect("a worm that cannot bite");
        assert!(worm.first_strike && worm.chase.is_none());
        let slime = NpcId::of("poison-slime")
            .fighter()
            .expect("a slime that cannot hit");
        assert_eq!(slime.chase, Some(46.0));
        let turtle = NpcId::of("box-turtle")
            .fighter()
            .expect("a turtle that cannot snap");
        assert!(!turtle.first_strike);
        assert_eq!(turtle.riled_for, Some(8.0));
        assert!(NpcId::of("crow").fighter().is_none(), "a crow that fights");
    }

    #[test]
    fn a_fight_is_held_further_out_than_it_is_noticed() {
        for slug in ["garden-worm", "poison-slime", "box-turtle"] {
            let fighter = NpcId::of(slug).fighter().unwrap();
            assert!(fighter.leash > fighter.aggro, "{slug}");
            assert!(
                fighter.reach < fighter.aggro,
                "{slug} strikes from out of sight"
            );
            let edge = (fighter.aggro + fighter.leash) / 2.0;
            assert!(
                !fighter.holds(edge, false) && fighter.holds(edge, true),
                "{slug}"
            );
        }
    }

    #[test]
    fn a_chase_on_open_ground_is_the_straight_line() {
        use crate::route::Unknown;
        use bevy_math::Vec2;

        let slime = NpcId::of("poison-slime").fighter().unwrap();
        let at = Vec2::new(8.0, 8.0);
        let there = at + Vec2::new(40.0, 0.0);
        let heading = slime.chase(at, there, &Unknown, |_, _| None);
        assert_eq!(heading, Some(Vec2::X));
    }

    #[test]
    fn a_chaser_stops_inside_its_reach_rather_than_on_its_quarry() {
        let slime = NpcId::of("poison-slime").fighter().unwrap();
        let away = slime.reach * 1.5;
        let by = slime.closing(bevy_math::Vec2::X, away, 1.0, 1000.0, 1.0);
        assert!(slime.reaches(away - by.length(), 1.0));
        assert!(away - by.length() > 0.0);
    }

    #[test]
    fn a_quarry_up_a_cliff_too_far_round_is_let_go() {
        use crate::route::{Field, Unknown};

        // Somewhere with a wall in it: see `height::where_the_tallest_walls_are`.
        let wall = bevy_math::Vec2::new(-2776.0, 6392.0);
        let below = wall - bevy_math::Vec2::new(0.0, 16.0 * 3.0);
        let above = wall + bevy_math::Vec2::new(0.0, 16.0 * 2.0);
        assert!(
            crate::route::blocked(below, above, &Unknown),
            "the test wall has moved"
        );

        let slime = NpcId::of("poison-slime").fighter().unwrap();
        // A field spread on nothing reaches nowhere but its own tile.
        let field = Field::spread(crate::chunk::world_to_tile(above), 0, &Unknown);
        assert_eq!(
            slime.chase(below, above, &Unknown, |_, _| Some(&field)),
            None
        );
    }

    #[test]
    fn a_blow_is_seen_coming_and_can_be_stepped_out_of() {
        for slug in [
            "garden-worm",
            "poison-slime",
            "demonic-slime",
            "volcanic-slime",
            "box-turtle",
        ] {
            let fighter = NpcId::of(slug).fighter().unwrap();
            assert!(
                fighter.windup > 0.0 && fighter.windup < fighter.every,
                "{slug}"
            );
            assert!(fighter.lands(fighter.reach), "{slug}");
            assert!(!fighter.lands(fighter.reach * 1.5), "{slug}");
        }
    }

    #[test]
    fn a_shell_turns_blows_only_once_it_is_shut_and_not_mid_snap() {
        use super::{SHELL_ARMOR, SHELL_SHUTS_IN, SNAP_OPENS_FOR, Tuck};

        let mut tuck = Tuck::default();
        assert_eq!(tuck.armor(), 0, "an open shell turned a blow");
        tuck.shut();
        tuck.tick(SHELL_SHUTS_IN / 2.0);
        assert_eq!(tuck.armor(), 0, "half shut is shut");
        tuck.shut();
        tuck.tick(SHELL_SHUTS_IN / 2.0 + 0.001);
        assert_eq!(tuck.armor(), SHELL_ARMOR, "shutting again started over");
        tuck.snap();
        assert_eq!(tuck.armor(), 0, "the shell turned a blow with the head out");
        tuck.tick(SNAP_OPENS_FOR);
        assert_eq!(tuck.armor(), SHELL_ARMOR);
        tuck.open();
        assert_eq!(tuck.armor(), 0);
    }

    #[test]
    fn one_attacker_waits_out_its_recovery_and_a_second_only_the_crowd() {
        use super::{CROWD, Guard, RECOVERY};

        let mut guard = Guard::default();
        assert!(!guard.turns_away(Some(1)), "an unstruck body is guarded");
        guard.landed(Some(1));
        assert!(
            guard.turns_away(Some(2)),
            "two blows inside the crowd floor"
        );
        guard.tick(CROWD + 0.01);
        assert!(
            !guard.turns_away(Some(2)),
            "a second attacker waited on the first"
        );
        assert!(
            guard.turns_away(Some(1)),
            "one attacker landed inside its recovery"
        );
        assert!(!guard.turns_away(None), "the world waited on an attacker");
        guard.tick(RECOVERY);
        assert!(!guard.turns_away(Some(1)));
        assert!(guard.spent());
    }
}
