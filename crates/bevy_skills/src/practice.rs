//! What a level comes to at one action: whether it still teaches, and what
//! standing past it earns. One rule for every end that asks, so what a list
//! shows is what the authority pays.

/// A go never takes less than this share of its time.
const QUICKEST: f32 = 0.5;

/// Some wear always gets through, however careful the hand.
const MOST_CARE: f32 = 0.9;

/// Where a body stands to an action, by its level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Not yet levelled for it.
    Beyond,
    /// Teaches all it pays.
    Fresh,
    /// Teaches less with each level.
    Fading,
    /// Teaches nothing more.
    Outgrown,
}

/// An action's numbers, as its row states them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Practice {
    pub required: u32,
    pub outgrown: Option<u32>,
    pub haste: f32,
    pub spare: f32,
    pub care: f32,
}

impl Practice {
    /// The level from which it starts to fade: halfway to outgrown.
    fn fades_from(&self, outgrown: u32) -> u32 {
        self.required + outgrown.saturating_sub(self.required) / 2
    }

    pub fn standing(&self, level: u32) -> Standing {
        if level < self.required {
            return Standing::Beyond;
        }
        match self.outgrown {
            Some(outgrown) if level >= outgrown => Standing::Outgrown,
            Some(outgrown) if level >= self.fades_from(outgrown) => Standing::Fading,
            _ => Standing::Fresh,
        }
    }

    /// What of `xp` a body of `level` learns. Fading never rounds to nothing:
    /// only outgrown is.
    pub fn xp(&self, xp: u32, level: u32) -> u32 {
        match (self.standing(level), self.outgrown) {
            (Standing::Fresh, _) => xp,
            (Standing::Fading, Some(outgrown)) => {
                let from = self.fades_from(outgrown);
                let left = u64::from(outgrown - level);
                let span = u64::from(outgrown - from);
                (u64::from(xp) * left).div_ceil(span) as u32
            }
            _ => 0,
        }
    }

    fn past(&self, level: u32) -> f32 {
        level.saturating_sub(self.required) as f32
    }

    /// How long a go of `secs` takes a body of `level`.
    pub fn secs(&self, secs: f32, level: u32) -> f32 {
        secs * (1.0 - self.past(level) * self.haste).max(QUICKEST)
    }

    /// The chance a body of `level` gets one more of what is paid first.
    pub fn spare_chance(&self, level: u32) -> f32 {
        let chance = self.past(level) * self.spare;
        if chance.is_nan() {
            return 0.0;
        }
        chance.clamp(0.0, 1.0)
    }

    /// The chance a use by a body of `level` leaves its tool unworn.
    pub fn care_chance(&self, level: u32) -> f32 {
        (self.past(level) * self.care).min(MOST_CARE)
    }
}

#[cfg(feature = "professions")]
impl From<&bevy_items::profession::NodeAction> for Practice {
    fn from(action: &bevy_items::profession::NodeAction) -> Self {
        Self {
            required: action.required_level,
            outgrown: action.outgrown_level,
            haste: 0.0,
            spare: action.spare_per_level,
            care: action.care_per_level,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: Practice = Practice {
        required: 10,
        outgrown: Some(20),
        haste: 0.02,
        spare: 0.01,
        care: 0.05,
    };

    #[test]
    fn an_action_stands_fresh_then_fades_then_is_outgrown() {
        let at = |level| ROW.standing(level);
        assert_eq!(at(9), Standing::Beyond);
        assert_eq!(at(10), Standing::Fresh);
        assert_eq!(at(14), Standing::Fresh);
        assert_eq!(at(15), Standing::Fading);
        assert_eq!(at(19), Standing::Fading);
        assert_eq!(at(20), Standing::Outgrown);
    }

    #[test]
    fn experience_falls_off_to_nothing_and_only_when_outgrown() {
        assert_eq!(ROW.xp(100, 9), 0, "taught before its level");
        assert_eq!(ROW.xp(100, 14), 100);
        assert_eq!(ROW.xp(100, 15), 100);
        assert_eq!(ROW.xp(100, 17), 60);
        assert_eq!(ROW.xp(1, 19), 1, "fading rounded down to nothing");
        assert_eq!(ROW.xp(100, 20), 0);
        let mut last = u32::MAX;
        for level in 10..=25 {
            assert!(ROW.xp(100, level) <= last, "rose at {level}");
            last = ROW.xp(100, level);
        }
    }

    #[test]
    fn an_action_with_no_ceiling_never_stops_teaching() {
        let top = Practice {
            outgrown: None,
            ..ROW
        };
        assert_eq!(top.standing(99), Standing::Fresh);
        assert_eq!(top.xp(100, 99), 100);
    }

    #[test]
    fn a_ceiling_at_its_own_level_teaches_nothing_and_divides_by_nothing() {
        let flat = Practice {
            required: 5,
            outgrown: Some(5),
            ..ROW
        };
        assert_eq!(flat.xp(100, 5), 0);
    }

    #[test]
    fn standing_past_an_action_is_quicker_luckier_and_kinder_up_to_a_limit() {
        assert_eq!(ROW.secs(10.0, 10), 10.0);
        assert!((ROW.secs(10.0, 15) - 9.0).abs() < 1e-4);
        assert_eq!(ROW.secs(10.0, 99), 5.0, "past the quickest");
        assert_eq!(ROW.secs(10.0, 0), 10.0, "below its level, no slower");
        assert_eq!(ROW.spare_chance(10), 0.0);
        assert!((ROW.spare_chance(30) - 0.2).abs() < 1e-5);
        assert_eq!(ROW.care_chance(10), 0.0);
        assert_eq!(ROW.care_chance(99), 0.9);
    }

    #[test]
    fn spare_chance_stays_a_probability_at_high_levels() {
        let practice = Practice {
            spare: 0.125,
            ..ROW
        };
        assert_eq!(practice.spare_chance(9), 0.0);
        assert_eq!(practice.spare_chance(17), 0.875);
        assert_eq!(practice.spare_chance(18), 1.0);
        assert_eq!(practice.spare_chance(19), 1.0);
        assert_eq!(practice.spare_chance(u32::MAX), 1.0);
        for spare in [-0.25, f32::NAN] {
            assert_eq!(Practice { spare, ..ROW }.spare_chance(19), 0.0);
        }
    }

    #[test]
    fn large_rewards_fade_without_overflow_at_the_last_level() {
        let practice = Practice {
            required: 0,
            outgrown: Some(u32::MAX),
            ..ROW
        };
        let start = u32::MAX / 2;
        assert_eq!(practice.xp(u32::MAX, start), u32::MAX);
        assert_eq!(practice.xp(u32::MAX, u32::MAX - 1), 2);
        assert_eq!(practice.xp(u32::MAX, u32::MAX), 0);
    }
    #[cfg(feature = "professions")]
    #[test]
    fn a_node_preserves_its_level_gate_rewards_and_tool_bonuses() {
        let action = bevy_items::profession::NodeAction {
            action_ref: "gather-ore".into(),
            skill_ref: "mining".into(),
            required_level: 10,
            xp_reward: 40,
            duration_ms: Some(500),
            tool_refs: vec![],
            outputs: vec![],
            outgrown_level: Some(20),
            spare_per_level: 0.125,
            care_per_level: 0.0625,
        };
        let practice = Practice::from(&action);
        assert_eq!(practice.standing(9), Standing::Beyond);
        assert_eq!(practice.xp(action.xp_reward, 10), 40);
        assert_eq!(practice.xp(action.xp_reward, 19), 8);
        assert_eq!(practice.xp(action.xp_reward, 20), 0);
        assert_eq!(practice.spare_chance(12), 0.25);
        assert_eq!(practice.care_chance(12), 0.125);
    }
}
