//! Shadowcraft, the trade bounties are worked in: its level says which
//! bounties a broker offers and how many are held at once, and a bounty
//! brought in pays it.

use std::sync::OnceLock;

use bevy::prelude::*;
use bevy_quests::{BountyTerm, Quest, QuestCategory};
use bevy_skills::XpCurve;
use kbve_proto::kbve::profession::v1::{CurveKind, Profession};

use crate::actors::people::Player;
use crate::items::cooking::Skills;

pub const PROFESSION: &str = "shadowcraft";
const TRACKED: &str = "tracked-bounty";
const TRACK: &str = "track-bounty";
const DEAD: &str = "bring-in-dead";
const ALIVE: &str = "bring-in-alive";

/// The player's Shadowcraft level.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standing(pub u32);

/// The trade as professiondb has it.
#[derive(Debug)]
pub struct Trade {
    curve: XpCurve,
    /// Level asked and xp paid, by action ref.
    actions: Vec<(String, u32, u32)>,
    /// The levels at which one more bounty may be held.
    tracked: Vec<u32>,
}

impl Trade {
    fn read(row: Option<&Profession>) -> Self {
        let curve = row
            .and_then(|p| p.experience_curve.as_ref())
            .filter(|c| c.kind == CurveKind::Polynomial as i32)
            .map_or_else(XpCurve::default, |c| XpCurve::Polynomial {
                base_xp: u64::from(c.base_xp),
                growth_factor: f64::from(c.growth_factor.unwrap_or(1.5)),
                max_level: c.max_level,
            });
        let actions = (row.into_iter().flat_map(|p| &p.actions))
            .map(|a| (a.r#ref.clone(), a.required_level, a.xp_reward))
            .collect();
        let tracked = (row.into_iter().flat_map(|p| &p.unlocks))
            .filter(|u| u.reward_ref.as_deref() == Some(TRACKED))
            .map(|u| u.level)
            .collect();
        Self {
            curve,
            actions,
            tracked,
        }
    }

    fn action(&self, r: &str) -> (u32, u32) {
        (self.actions.iter())
            .find(|(at, ..)| at == r)
            .map_or((0, 0), |&(_, level, xp)| (level, xp))
    }

    pub fn level(&self, skills: &Skills) -> u32 {
        self.curve.level_for_xp(skills.xp(PROFESSION))
    }

    /// How many bounties may be held at once at `level`.
    pub fn held_at_once(&self, level: u32) -> usize {
        1 + self.tracked.iter().filter(|at| **at <= level).count()
    }

    /// Whether a quest may be taken at `level` with `held` bounties under
    /// way: a bounty asks its `recommended_level`, and one posted alive the
    /// level that brings a target in alive.
    pub fn may_take(&self, level: u32, quest: &Quest, held: usize) -> bool {
        if quest.category() != QuestCategory::Bounty {
            return true;
        }
        let how = match quest.bounty_term() {
            BountyTerm::Alive => self.action(ALIVE).0,
            BountyTerm::Dead => self.action(DEAD).0,
            _ => self.action(DEAD).0.min(self.action(ALIVE).0),
        };
        let asked = u32::try_from(quest.recommended_level.unwrap_or(0)).unwrap_or(0);
        level >= how.max(asked) && held < self.held_at_once(level)
    }

    /// The xp a bounty brought in by `outcome` pays: tracking it, and
    /// bringing it in as it came.
    pub fn pays(&self, outcome: &str) -> u64 {
        let brought = match outcome {
            "alive" => ALIVE,
            _ => DEAD,
        };
        u64::from(self.action(TRACK).1) + u64::from(self.action(brought).1)
    }
}

pub fn trade() -> &'static Trade {
    static TRADE: OnceLock<Trade> = OnceLock::new();
    TRADE.get_or_init(|| {
        let professions = &crate::base::rows::professions().professions;
        Trade::read(professions.iter().find(|p| p.r#ref == PROFESSION))
    })
}

pub(super) fn stand(player: Query<Ref<Skills>, With<Player>>, mut standing: ResMut<Standing>) {
    let Ok(skills) = player.single() else {
        return;
    };
    if skills.is_changed() {
        standing.set_if_neq(Standing(trade().level(&skills)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounty(term: BountyTerm, recommended: Option<i32>) -> Quest {
        Quest {
            category: QuestCategory::Bounty as i32,
            bounty_term: Some(term as i32),
            recommended_level: recommended,
            ..default()
        }
    }

    fn xp_for(level: u32) -> u64 {
        trade().curve.xp_for_level(level)
    }

    #[test]
    fn professiondb_has_the_trade() {
        let trade = trade();
        assert_eq!(trade.action(ALIVE).0, 10);
        assert_eq!(trade.held_at_once(0), 1);
        assert!(trade.held_at_once(99) > 1, "more bounties tracked later");
        let skills = Skills([(PROFESSION.to_string(), xp_for(10))].into());
        assert_eq!(trade.level(&skills), 10);
    }

    #[test]
    fn a_bounty_asks_its_level_and_alive_asks_more() {
        let trade = trade();
        let dead = bounty(BountyTerm::Dead, None);
        let alive = bounty(BountyTerm::Alive, None);
        let hard = bounty(BountyTerm::Either, Some(20));
        assert!(trade.may_take(0, &dead, 0));
        assert!(!trade.may_take(0, &alive, 0));
        assert!(trade.may_take(10, &alive, 0));
        assert!(!trade.may_take(19, &hard, 0));
        assert!(trade.may_take(20, &hard, 0));
        assert!(trade.may_take(0, &Quest::default(), 9), "not a bounty");
    }

    #[test]
    fn bounties_held_at_once_grow_with_the_trade() {
        let trade = trade();
        let dead = bounty(BountyTerm::Dead, None);
        assert!(!trade.may_take(0, &dead, 1));
        let more = *trade.tracked.iter().min().unwrap();
        assert!(trade.may_take(more, &dead, 1));
    }

    #[test]
    fn a_bounty_pays_tracking_and_how_it_came_in() {
        let trade = trade();
        let (track, dead, alive) = (
            trade.action(TRACK).1,
            trade.action(DEAD).1,
            trade.action(ALIVE).1,
        );
        assert!(track > 0);
        assert_eq!(trade.pays("dead"), u64::from(track + dead));
        assert_eq!(trade.pays("alive"), u64::from(track + alive));
    }
}
