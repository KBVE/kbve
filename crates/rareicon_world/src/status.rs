//! Conditions a body carries, as one rule both ends keep: what a dose does
//! and how long it lasts.

#[cfg(feature = "bevy")]
use bevy_ecs::prelude::Component;

use kbve_proto::kbve::item::v1::StatusEffectKind;
use kbve_proto::kbve::npc::v1::CreatureFamily;
use kbve_proto::kbve::status::v1::{StatusRegistry, StatusRule, StatusStacking};
use once_cell::race::OnceBox;
use prost::Message;

use crate::clock::{DAY_SECONDS, WorldTime};
use crate::sheet::SCALE;

/// Real seconds in a world minute.
const MINUTE: f32 = (DAY_SECONDS / (24.0 * 60.0)) as f32;

// docs/statusdb says what a tick takes in tenths of a point.
const _: () = assert!(SCALE == 10);

// A condition's ticks fall on the world clock's own marks, so every body's
// land on one tick, and all a course carries is its level and when it ends.
// Nothing about it changes between a dose and its end, so it is replicated
// once a dose, not once a tick.

/// A condition that runs a course on a body, as the tables name it by
/// [`StatusEffectKind`].
#[cfg_attr(feature = "bevy", derive(bevy_reflect::Reflect))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Condition {
    /// Poison, which the worst dose holds.
    Venom,
    /// A wound, which cuts deepen.
    Bleed,
}

/// How a second dose meets a course already running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stack {
    /// The worse level holds.
    Worst,
    /// Levels add, to a ceiling.
    Deepen(u8),
}

/// What a condition does a tick and how long it runs, as its docs/statusdb
/// row says.
#[derive(Debug, Clone, Copy)]
struct Rule {
    every: f32,
    ticks: u32,
    stack: Stack,
    /// Health a level takes a tick, in the runtime's tenths.
    hurt: u32,
}

impl Rule {
    fn of(condition: Condition, row: &StatusRule) -> Rule {
        let stack = match row.stacking() {
            StatusStacking::Worst => Stack::Worst,
            StatusStacking::Deepen => Stack::Deepen(
                row.deepest
                    .and_then(|deepest| u8::try_from(deepest).ok())
                    .unwrap_or_else(|| panic!("{condition:?} deepens with no depth a level holds")),
            ),
            StatusStacking::Unspecified => panic!("{condition:?} says nothing of how it stacks"),
        };
        Rule {
            every: row.every_world_minutes as f32 * MINUTE,
            ticks: row.ticks,
            stack,
            hurt: row.hurt_tenths_per_level,
        }
    }
}

/// Every condition's rule, in [`Condition::ALL`] order, read once.
fn rules() -> &'static [Rule; Condition::ALL.len()] {
    static RULES: OnceBox<[Rule; Condition::ALL.len()]> = OnceBox::new();
    RULES.get_or_init(|| {
        let registry = StatusRegistry::decode(kbve_registry::STATUSDB)
            .expect("the baked status registry decodes");
        Box::new(Condition::ALL.map(|condition| {
            let row = registry
                .statuses
                .iter()
                .find(|row| row.kind() == condition.kind())
                .unwrap_or_else(|| {
                    panic!(
                        "no row in docs/statusdb for {condition:?}, kind {}",
                        condition.kind().as_str_name()
                    )
                });
            Rule::of(condition, row)
        }))
    })
}

impl Condition {
    /// Every condition, in the order a body keeps them.
    pub const ALL: [Condition; 2] = [Condition::Venom, Condition::Bleed];

    fn rule(self) -> Rule {
        rules()[self.slot()]
    }

    fn slot(self) -> usize {
        self as usize
    }

    /// The tables' name for it.
    pub fn kind(self) -> StatusEffectKind {
        match self {
            Condition::Venom => StatusEffectKind::Poison,
            Condition::Bleed => StatusEffectKind::Bleed,
        }
    }

    /// The condition a table's kind runs as, `None` for one that runs no
    /// course.
    pub fn of(kind: StatusEffectKind) -> Option<Condition> {
        Condition::ALL
            .into_iter()
            .find(|condition| condition.kind() == kind)
    }

    /// Whether any condition's tick falls between `was` and `now`: most
    /// ticks of a fixed clock fall on none, and nothing need be looked at.
    pub fn any_due(was: WorldTime, now: WorldTime) -> bool {
        Condition::ALL
            .into_iter()
            .any(|condition| marks(was.elapsed, now.elapsed, condition.rule().every) > 0)
    }

    /// Real seconds between two of its ticks.
    pub fn every(self) -> f32 {
        self.rule().every
    }

    /// Ticks a fresh course runs.
    pub fn ticks(self) -> u32 {
        self.rule().ticks
    }

    /// The deepest its levels go, `None` for one whose worse dose holds.
    pub fn deepest(self) -> Option<u8> {
        match self.rule().stack {
            Stack::Worst => None,
            Stack::Deepen(deepest) => Some(deepest),
        }
    }
}

/// Marks of `every` seconds in `(from, to]`.
fn marks(from: f64, to: f64, every: f32) -> u32 {
    let every = f64::from(every);
    match to > from {
        true => ((to / every).floor() - (from / every).floor()).max(0.0) as u32,
        false => 0,
    }
}

/// A condition running on a body.
#[cfg_attr(feature = "bevy", derive(bevy_reflect::Reflect))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Course {
    /// How hard it ticks.
    pub level: u8,
    /// The world's seconds at its last tick.
    pub until: f64,
}

/// Every condition working on a body, ticked by one rule. Replicated, so a
/// client draws what the server is ticking.
#[cfg_attr(feature = "bevy", derive(Component, bevy_reflect::Reflect))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Afflicted {
    courses: [Option<Course>; Condition::ALL.len()],
}

impl Afflicted {
    /// A body with one fresh course of `condition`.
    pub fn new(condition: Condition, level: u8, now: WorldTime) -> Afflicted {
        let mut afflicted = Afflicted::default();
        afflicted.dose(condition, level, now);
        afflicted
    }

    /// A dose of `level`, at `now`, meeting whatever of `condition` is running
    /// by its rule, and starting the count again.
    pub fn dose(&mut self, condition: Condition, level: u8, now: WorldTime) {
        let rule = condition.rule();
        let slot = &mut self.courses[condition.slot()];
        let level = match (rule.stack, *slot) {
            (Stack::Worst, Some(running)) => running.level.max(level),
            (Stack::Worst, None) => level,
            (Stack::Deepen(deepest), running) => running
                .map_or(0, |running| running.level)
                .saturating_add(level)
                .min(deepest),
        };
        let every = f64::from(rule.every);
        *slot = Some(Course {
            level,
            until: ((now.elapsed / every).floor() + f64::from(rule.ticks)) * every,
        });
    }

    /// What is running of `condition`.
    pub fn course(&self, condition: Condition) -> Option<Course> {
        self.courses[condition.slot()]
    }

    /// Whether `condition` is still running at `now`.
    pub fn has(&self, condition: Condition, now: WorldTime) -> bool {
        self.course(condition)
            .is_some_and(|course| now.elapsed < course.until)
    }

    /// Takes `condition` off, as a cure does.
    pub fn cure(&mut self, condition: Condition) {
        self.courses[condition.slot()] = None;
    }

    /// What every course's ticks between `was` and `now` take off, in the
    /// runtime's tenths.
    pub fn taken(&self, was: WorldTime, now: WorldTime) -> u32 {
        Condition::ALL
            .into_iter()
            .filter_map(|condition| {
                let rule = condition.rule();
                let level = u32::from(self.course(condition)?.level);
                Some(self.ticked(condition, was, now) * level * rule.hurt)
            })
            .sum()
    }

    /// Ticks of `condition` between `was` and `now`. A mark before its course
    /// began is none of its.
    pub fn ticked(&self, condition: Condition, was: WorldTime, now: WorldTime) -> u32 {
        let rule = condition.rule();
        self.course(condition).map_or(0, |course| {
            let began = course.until - f64::from(rule.ticks) * f64::from(rule.every);
            marks(
                was.elapsed.max(began),
                now.elapsed.min(course.until),
                rule.every,
            )
        })
    }

    /// Whether one of `condition`'s ticks falls within `window` seconds of
    /// `now`, either side: another clock's tick lands near this one's but not
    /// on it.
    pub fn ticking(&self, condition: Condition, now: WorldTime, window: f32) -> bool {
        let every = f64::from(condition.rule().every);
        let window = f64::from(window);
        self.course(condition).is_some_and(|course| {
            let began = course.until - f64::from(condition.rule().ticks) * every;
            let mark = (now.elapsed / every).round() * every;
            mark > began && mark <= course.until && (now.elapsed - mark).abs() < window
        })
    }

    /// Ticks of `condition` still to come at `now`.
    pub fn left(&self, condition: Condition, now: WorldTime) -> u32 {
        self.course(condition).map_or(0, |course| {
            marks(now.elapsed, course.until, condition.rule().every)
        })
    }

    /// Real seconds until `condition`'s last tick.
    pub fn left_seconds(&self, condition: Condition, now: WorldTime) -> f32 {
        self.course(condition)
            .map_or(0.0, |course| (course.until - now.elapsed).max(0.0) as f32)
    }

    /// Drops every course run by `now`; whether nothing is left.
    pub fn shed(&mut self, now: WorldTime) -> bool {
        for slot in &mut self.courses {
            if slot.is_some_and(|course| now.elapsed >= course.until) {
                *slot = None;
            }
        }
        self.is_empty()
    }

    /// Whether nothing is running.
    pub fn is_empty(&self) -> bool {
        self.courses.iter().all(Option::is_none)
    }
}

/// What a body bleeds. Bone, stone, spirit and flame take a blow dry.
#[cfg_attr(feature = "bevy", derive(bevy_reflect::Reflect))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Blood {
    /// A beast's, a person's, a dragon's.
    Red,
    /// An aberration's, green.
    Ichor,
    /// A demon's, near black.
    Black,
}

impl Blood {
    /// What a row's family bleeds, `None` for one that does not.
    pub fn of(family: CreatureFamily) -> Option<Blood> {
        match family {
            CreatureFamily::Unspecified
            | CreatureFamily::Beast
            | CreatureFamily::Humanoid
            | CreatureFamily::Dragon => Some(Blood::Red),
            CreatureFamily::Aberration => Some(Blood::Ichor),
            CreatureFamily::Demon => Some(Blood::Black),
            CreatureFamily::Undead
            | CreatureFamily::Elemental
            | CreatureFamily::Mechanical
            | CreatureFamily::Plant
            | CreatureFamily::Spirit
            | CreatureFamily::Construct => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: f64) -> WorldTime {
        WorldTime { elapsed: seconds }
    }

    /// Runs `from` to `to` in steps of `step`, adding up what each takes.
    fn run(afflicted: &Afflicted, from: f64, to: f64, step: f64) -> u32 {
        let mut sum = 0;
        let mut was = from;
        while was < to {
            let now = (was + step).min(to);
            sum += afflicted.taken(at(was), at(now));
            was = now;
        }
        sum
    }

    #[test]
    fn a_dose_ticks_its_level_for_six_ticks_and_is_spent() {
        let start = 1000.3;
        let mut venom = Afflicted::new(Condition::Venom, 2, at(start));
        assert_eq!(
            venom.left(Condition::Venom, at(start)),
            Condition::Venom.ticks()
        );
        let end = start + f64::from(Condition::Venom.every()) * 10.0;
        assert_eq!(
            run(&venom, start, end, 0.05),
            2 * SCALE * Condition::Venom.ticks()
        );
        assert!(venom.shed(at(end)));
    }

    #[test]
    fn however_it_is_stepped_a_dose_takes_the_same() {
        let venom = Afflicted::new(Condition::Venom, 1, at(77.7));
        let end = 77.7 + f64::from(Condition::Venom.every()) * 8.0;
        assert_eq!(run(&venom, 77.7, end, 0.01), run(&venom, 77.7, end, 5.0));
    }

    #[test]
    fn every_body_ticks_on_the_same_mark() {
        let early = Afflicted::new(Condition::Venom, 1, at(100.1));
        let late = Afflicted::new(Condition::Venom, 1, at(101.5));
        let every = f64::from(Condition::Venom.every());
        let mark = (100.1 / every).floor() * every + every;
        assert!(early.taken(at(mark - 0.01), at(mark)) > 0);
        assert!(
            late.taken(at(mark - 0.01), at(mark)) > 0,
            "the later dose ticks apart"
        );
    }

    #[test]
    fn a_dose_takes_nothing_for_a_mark_before_it_landed() {
        let every = f64::from(Condition::Venom.every());
        let venom = Afflicted::new(Condition::Venom, 3, at(every * 10.5));
        assert_eq!(venom.taken(at(every * 9.5), at(every * 10.6)), 0);
        assert!(venom.taken(at(every * 10.6), at(every * 11.0)) > 0);
    }

    #[test]
    fn a_second_dose_takes_the_worse_and_starts_again() {
        let mut venom = Afflicted::new(Condition::Venom, 1, at(10.0));
        let later = at(10.0 + f64::from(Condition::Venom.every()) * 3.0);
        venom.dose(Condition::Venom, 2, later);
        let level = |venom: &Afflicted| venom.course(Condition::Venom).unwrap().level;
        assert_eq!(
            (level(&venom), venom.left(Condition::Venom, later)),
            (2, Condition::Venom.ticks())
        );
        venom.dose(Condition::Venom, 1, later);
        assert_eq!(level(&venom), 2, "a weaker dose watered the venom down");
    }

    #[test]
    fn a_bleed_ticks_half_its_level_and_stops() {
        let mut bleed = Afflicted::new(Condition::Bleed, 2, at(5.5));
        let end = 5.5 + f64::from(Condition::Bleed.every()) * 10.0;
        assert_eq!(
            run(&bleed, 5.5, end, 0.05),
            SCALE * Condition::Bleed.ticks()
        );
        assert_eq!(bleed.left_seconds(Condition::Bleed, at(end)), 0.0);
        assert!(bleed.shed(at(end)));
    }

    #[test]
    fn cuts_add_up_to_the_deepest() {
        let mut bleed = Afflicted::new(Condition::Bleed, 2, at(0.5));
        bleed.dose(Condition::Bleed, 3, at(3.0));
        assert_eq!(bleed.course(Condition::Bleed).unwrap().level, 5);
        assert!(
            bleed.left_seconds(Condition::Bleed, at(3.0))
                > (Condition::Bleed.ticks() - 1) as f32 * Condition::Bleed.every()
        );
        bleed.dose(Condition::Bleed, 4, at(3.0));
        assert_eq!(
            bleed.course(Condition::Bleed).unwrap().level,
            Condition::Bleed.deepest().unwrap()
        );
    }

    #[test]
    fn venom_and_a_bleed_tick_together_and_end_apart() {
        let start = 50.2;
        let mut both = Afflicted::new(Condition::Venom, 1, at(start));
        both.dose(Condition::Bleed, 2, at(start));
        let end = start + f64::from(Condition::Venom.every()) * 10.0;
        assert_eq!(
            run(&both, start, end, 0.1),
            SCALE * Condition::Venom.ticks() + SCALE * Condition::Bleed.ticks()
        );
        let bled =
            at(start
                + f64::from(Condition::Bleed.every()) * (Condition::Bleed.ticks() as f64 + 1.0));
        assert!(!both.shed(bled), "the venom went with the bleed");
        assert!(both.has(Condition::Venom, bled));
        assert!(both.course(Condition::Bleed).is_none());
    }

    #[test]
    fn a_tick_is_near_either_side_of_it() {
        let every = f64::from(Condition::Venom.every());
        let venom = Afflicted::new(Condition::Venom, 1, at(every * 0.5));
        assert!(
            venom.ticking(Condition::Venom, at(every - 0.2), 0.5),
            "about to"
        );
        assert!(
            venom.ticking(Condition::Venom, at(every + 0.2), 0.5),
            "just past"
        );
        assert!(
            !venom.ticking(Condition::Venom, at(every * 1.5), 0.5),
            "halfway between"
        );
        assert!(
            !venom.ticking(Condition::Venom, at(0.1), 0.5),
            "before it landed"
        );
    }

    #[test]
    fn a_condition_answers_to_its_tables_name() {
        for condition in Condition::ALL {
            assert_eq!(Condition::of(condition.kind()), Some(condition));
        }
        assert_eq!(Condition::of(StatusEffectKind::Shielded), None);
    }

    #[test]
    fn every_condition_has_a_row() {
        for condition in Condition::ALL {
            assert!(condition.every() > 0.0, "{condition:?} never ticks");
            assert!(condition.ticks() > 0, "{condition:?} runs no course");
        }
        assert_eq!(Condition::Venom.deepest(), None);
    }
}
