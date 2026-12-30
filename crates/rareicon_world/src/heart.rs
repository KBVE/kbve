//! A band's or a villager's heart: drained by losses, blows and foes, broken
//! low enough and rallied once let be. The numbers are docs/battledb's heart row.

#[cfg(feature = "bevy")]
use bevy_ecs::prelude::Component;
use once_cell::race::OnceBox;

/// The heart row, read once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeartRule {
    /// Heart lost for the whole band going down.
    pub loss: f32,
    /// Heart lost to a blow from behind.
    pub rear: f32,
    /// Heart a second that comes back once calm.
    pub mend: f32,
    /// Seconds undrained before it mends.
    pub calm: f32,
    /// Where a band breaks.
    pub breaks: f32,
    /// Where a broken band rallies.
    pub rallies: f32,
    /// The share of a war's side still holding at which it has lost.
    pub yields: f32,
    /// The will at which a band starts whole.
    pub steady: f32,
    /// Heart lost to a blow from higher ground.
    pub above: f32,
    /// How far short of whole a band can mend for each time it has broken.
    pub scar: f32,
    /// The share of a drain a band holding its ground takes.
    pub held: f32,
    /// Heart a villager loses to a foe they see.
    pub sight: f32,
    /// Heart a villager loses to a foe they hear the alarm over.
    pub alarm: f32,
}

/// docs/battledb's heart row.
pub fn rule() -> HeartRule {
    static RULE: OnceBox<HeartRule> = OnceBox::new();
    *RULE.get_or_init(|| {
        let row = crate::stance::battles()
            .heart
            .as_ref()
            .expect("docs/battledb has no heart row");
        Box::new(HeartRule {
            loss: row.loss,
            rear: row.rear,
            mend: row.mend,
            calm: row.calm,
            breaks: row.breaks,
            rallies: row.rallies,
            yields: row.yields,
            steady: row.steady as f32,
            above: row.above,
            scar: row.scar,
            held: row.held,
            sight: row.sight,
            alarm: row.alarm,
        })
    })
}

/// A band's heart, on the band.
#[cfg_attr(feature = "bevy", derive(Component))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heart {
    left: f32,
    broken: bool,
    /// Seconds since anything drained it.
    quiet: f32,
    /// The most it mends back to.
    ceiling: f32,
    holding: bool,
}

impl Default for Heart {
    fn default() -> Self {
        Heart {
            left: 1.0,
            broken: false,
            quiet: 0.0,
            ceiling: 1.0,
            holding: false,
        }
    }
}

impl Heart {
    /// A band whose bodies' will comes to `will` between them, or none of
    /// whose rows says one: a share of the heart row's `steady`, and whole at
    /// it or over.
    pub fn of_will(will: Option<f32>) -> Heart {
        Heart {
            left: will.map_or(1.0, |will| (will / rule().steady).clamp(0.0, 1.0)),
            ..Heart::default()
        }
    }

    /// How much is left, from nothing to whole.
    pub fn left(&self) -> f32 {
        self.left
    }

    /// Whether the band has broken and is running.
    pub fn broken(&self) -> bool {
        self.broken
    }

    /// The most it can mend back to, lowered by every break.
    pub fn ceiling(&self) -> f32 {
        self.ceiling
    }

    /// Whether the band is told to hold its ground, which takes the edge off
    /// every drain.
    pub fn hold(&mut self, holding: bool) {
        self.holding = holding;
    }

    fn drain(&mut self, by: f32, rule: &HeartRule) {
        if by <= 0.0 {
            return;
        }
        let by = if self.holding { by * rule.held } else { by };
        self.left = (self.left - by).max(0.0);
        self.quiet = 0.0;
        if self.left <= rule.breaks && !self.broken {
            self.broken = true;
            self.ceiling = (self.ceiling - rule.scar).max(rule.rallies);
        }
    }

    /// `fallen` more of a band of `of` gone down.
    pub fn lost(&mut self, fallen: u16, of: u16) {
        let rule = rule();
        if of > 0 {
            self.drain(rule.loss * f32::from(fallen) / f32::from(of), &rule);
        }
    }

    /// A blow taken from behind.
    pub fn struck_behind(&mut self) {
        let rule = rule();
        self.drain(rule.rear, &rule);
    }

    /// A blow taken from higher ground.
    pub fn struck_from_above(&mut self) {
        let rule = rule();
        self.drain(rule.above, &rule);
    }

    /// A foe seen.
    pub fn sighted(&mut self) {
        let rule = rule();
        self.drain(rule.sight, &rule);
    }

    /// The alarm heard over a foe.
    pub fn alarmed(&mut self) {
        let rule = rule();
        self.drain(rule.alarm, &rule);
    }

    /// Whether it has been let be long enough to mend.
    pub fn calm(&self) -> bool {
        self.quiet >= rule().calm
    }

    /// Something still feared about: no mending yet.
    pub fn unsettled(&mut self) {
        self.quiet = 0.0;
    }

    /// `seconds` more gone by: once calm long enough, it mends, and a broken
    /// band rallies when it is back to the rally.
    pub fn pass(&mut self, seconds: f32) {
        let rule = rule();
        self.quiet += seconds;
        if self.quiet < rule.calm {
            return;
        }
        self.left = (self.left + rule.mend * seconds).min(self.ceiling.max(self.left));
        if self.broken && self.left >= rule.rallies {
            self.broken = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_band_breaks_on_its_losses_and_rallies_once_let_be() {
        let rule = rule();
        assert!(rule.breaks < rule.rallies && rule.rallies <= 1.0);
        let mut heart = Heart::default();
        heart.lost(1, 5);
        assert!(!heart.broken(), "one of five broke it");
        heart.lost(2, 5);
        assert!(heart.broken(), "three of five left it standing");
        heart.pass(rule.calm / 2.0);
        assert!(heart.broken());
        let mut waited = 0.0;
        while heart.broken() && waited < 600.0 {
            heart.pass(1.0);
            waited += 1.0;
        }
        assert!(!heart.broken(), "it never rallied");
        assert!(heart.left() >= rule.rallies);
    }

    #[test]
    fn a_band_of_less_will_starts_with_less_heart_and_breaks_on_fewer_losses() {
        let steady = rule().steady;
        assert_eq!(Heart::of_will(None), Heart::default());
        assert_eq!(Heart::of_will(Some(steady)).left(), 1.0);
        assert_eq!(Heart::of_will(Some(steady * 2.0)).left(), 1.0);
        let mut faint = Heart::of_will(Some(steady / 2.0));
        assert_eq!(faint.left(), 0.5);
        let mut whole = Heart::of_will(Some(steady));
        faint.lost(1, 5);
        whole.lost(1, 5);
        assert!(faint.broken(), "half a heart stood one of five down");
        assert!(!whole.broken());
    }

    #[test]
    fn blows_from_behind_break_a_band_nobody_of_which_is_down() {
        let mut heart = Heart::default();
        let mut blows = 0;
        while !heart.broken() && blows < 1000 {
            heart.struck_behind();
            blows += 1;
        }
        assert!(heart.broken());
        assert!(blows > 3, "{blows} blows broke a whole band");
    }

    #[test]
    fn blows_from_higher_ground_wear_a_band_down() {
        assert!(rule().above > 0.0, "docs/battledb's heart row has no above");
        let mut heart = Heart::default();
        heart.struck_from_above();
        assert!(heart.left() < 1.0);
        let mut blows = 1;
        while !heart.broken() && blows < 1000 {
            heart.struck_from_above();
            blows += 1;
        }
        assert!(heart.broken());
        assert!(blows > 3, "{blows} blows from above broke a whole band");
    }

    fn broken(heart: &mut Heart) {
        while !heart.broken() {
            heart.struck_behind();
        }
    }

    fn rallied(heart: &mut Heart) {
        let mut waited = 0.0;
        while heart.broken() && waited < 6000.0 {
            heart.pass(1.0);
            waited += 1.0;
        }
        assert!(!heart.broken(), "it never rallied");
    }

    #[test]
    fn every_rally_leaves_a_band_less_to_mend_to_but_never_too_little_to_rally() {
        let rule = rule();
        assert!(rule.scar > 0.0, "docs/battledb's heart row has no scar");
        let mut heart = Heart::default();
        let mut last = heart.ceiling();
        for _ in 0..20 {
            broken(&mut heart);
            rallied(&mut heart);
            heart.pass(6000.0);
            assert!(heart.left() <= heart.ceiling());
            assert!(heart.ceiling() <= last);
            last = heart.ceiling();
        }
        assert!(last < 1.0, "twenty breaks cost it nothing");
        assert_eq!(last, rule.rallies);
    }

    #[test]
    fn a_band_holding_its_ground_takes_more_to_break() {
        let rule = rule();
        assert!(rule.held > 0.0 && rule.held < 1.0);
        let blows = |holding: bool| {
            let mut heart = Heart::default();
            heart.hold(holding);
            let mut blows = 0;
            while !heart.broken() {
                heart.struck_behind();
                blows += 1;
            }
            blows
        };
        assert!(blows(true) > blows(false));
        let mut held = Heart::default();
        held.hold(true);
        let mut loose = Heart::default();
        loose.lost(2, 5);
        held.lost(2, 5);
        assert!(
            held.left() > loose.left(),
            "holding spared it nothing of its losses"
        );
    }

    #[test]
    fn a_foe_seen_breaks_a_whole_heart_and_one_heard_of_takes_two() {
        let mut seen = Heart::default();
        seen.sighted();
        assert!(seen.broken(), "a foe seen left a whole heart standing");
        let mut heard = Heart::default();
        heard.alarmed();
        assert!(!heard.broken(), "one alarm broke a whole heart");
        heard.alarmed();
        assert!(heard.broken(), "two alarms left a whole heart standing");
    }

    #[test]
    fn a_heart_unsettled_does_not_mend() {
        let mut heart = Heart::default();
        heart.sighted();
        for _ in 0..600 {
            heart.unsettled();
            heart.pass(1.0);
        }
        assert!(heart.broken());
    }

    #[test]
    fn a_heart_drained_now_and_again_does_not_mend() {
        let rule = rule();
        let mut heart = Heart::default();
        heart.struck_behind();
        let low = heart.left();
        for _ in 0..20 {
            heart.pass(rule.calm * 0.9);
            heart.struck_behind();
        }
        assert!(heart.left() < low);
    }
}
