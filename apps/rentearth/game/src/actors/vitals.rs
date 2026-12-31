//! Health, mana and stamina, each a pool. The player's are npcdb's
//! `adventurer` row.

use bevy::prelude::*;
use kbve_proto::kbve::npc::v1::NpcStats;

const ADVENTURER: &str = "adventurer";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pool {
    pub now: f32,
    pub most: f32,
    /// Gained a second, at rest.
    pub regen: f32,
}

impl Pool {
    fn of(now: i32, most: i32, regen: f32) -> Self {
        let most = most.max(0) as f32;
        Self {
            now: (now as f32).clamp(0.0, most),
            most,
            regen,
        }
    }

    pub fn spend(&mut self, amount: f32) {
        self.now = (self.now - amount).max(0.0);
    }

    pub fn rest(&mut self, dt: f32) {
        self.now = (self.now + self.regen * dt).clamp(0.0, self.most);
    }

    /// Nought empty, one full.
    pub fn share(&self) -> f32 {
        if self.most > 0.0 {
            (self.now / self.most).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Vitals {
    pub health: Pool,
    pub mana: Pool,
    /// The row's energy (`ep`).
    pub stamina: Pool,
}

impl Vitals {
    fn of(stats: &NpcStats) -> Self {
        Self {
            health: Pool::of(stats.hp, stats.max_hp, stats.hp_regen.unwrap_or(0.0)),
            mana: Pool::of(
                stats.mp.unwrap_or(0),
                stats.max_mp.unwrap_or(0),
                stats.mp_regen.unwrap_or(0.0),
            ),
            stamina: Pool::of(
                stats.ep.unwrap_or(0),
                stats.max_ep.unwrap_or(0),
                stats.ep_regen.unwrap_or(0.0),
            ),
        }
    }

    /// An npcdb row's name and pools, by its ref.
    pub fn creature(row: &str) -> Option<(String, Self)> {
        let npc = crate::base::rows::npcs()
            .npcs
            .iter()
            .find(|npc| npc.r#ref == row)?;
        Some((npc.name.clone(), Self::of(npc.stats.as_ref()?)))
    }

    pub fn adventurer() -> Self {
        let stats = crate::base::rows::npcs()
            .npcs
            .iter()
            .find(|npc| npc.r#ref == ADVENTURER)
            .and_then(|npc| npc.stats.as_ref())
            .expect("npcdb has an adventurer with stats");
        Self::of(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_adventurer_starts_full_in_all_three() {
        let vitals = Vitals::adventurer();
        for pool in [vitals.health, vitals.mana, vitals.stamina] {
            assert!(pool.most > 0.0);
            assert_eq!(pool.share(), 1.0);
        }
    }

    #[test]
    fn a_pool_that_holds_nothing_is_empty() {
        assert_eq!(Pool::of(5, 0, 0.0).share(), 0.0);
        assert_eq!(Pool::of(30, 60, 0.0).share(), 0.5);
    }

    #[test]
    fn a_pool_is_spent_to_nothing_and_rests_to_full() {
        let mut pool = Pool::of(10, 10, 4.0);
        pool.spend(25.0);
        assert_eq!(pool.now, 0.0);
        pool.rest(1.0);
        assert_eq!(pool.now, 4.0);
        pool.rest(60.0);
        assert_eq!(pool.now, 10.0);
    }

    #[test]
    fn the_adventurer_gets_its_stamina_back() {
        assert!(Vitals::adventurer().stamina.regen > 0.0);
    }
}
