//! What a spell costs and does, read from the baked `docs/spelldb` registry.
//!
//! Here so the server can be the one that rules on a cast.
#![allow(
    clippy::disallowed_types,
    reason = "read by systems on the frame, never from a worker, so nothing races the frame for one"
)]

use std::collections::HashMap;
use std::sync::LazyLock;

use kbve_proto::kbve::spell::v1::{Spell as Row, SpellEffect, SpellRegistry, SpellTarget};
use prost::Message;

use crate::chunk::TILE_SIZE;
use crate::sheet::SCALE;

/// Every spell a player can cast, in hotbar order.
#[cfg_attr(feature = "bevy", derive(bevy_reflect::Reflect))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Spell {
    /// Ward held over the caster or a friend.
    HolyShield,
    /// Thrown, and the only one of these with something to hit.
    VenomBolt,
    /// What it raises depends on the ground underfoot.
    SummonMinion,
    /// Mends the caster or a friend.
    Heal,
    /// Loosed from a wand rather than read off a rune; see [`Spell::wielded`].
    IceShard,
}

/// In hotbar order.
pub const SPELLS: [Spell; 4] = [
    Spell::HolyShield,
    Spell::VenomBolt,
    Spell::SummonMinion,
    Spell::Heal,
];

/// Every row, read once.
static ROWS: LazyLock<HashMap<String, Row>> = LazyLock::new(|| {
    SpellRegistry::decode(kbve_registry::SPELLDB)
        .expect("the baked spell registry decodes")
        .spells
        .into_iter()
        .map(|row| (row.r#ref.clone(), row))
        .collect()
});

impl Spell {
    /// The key into `docs/spelldb`.
    pub fn slug(self) -> &'static str {
        match self {
            Spell::HolyShield => "holy-shield",
            Spell::VenomBolt => "venom-bolt",
            Spell::SummonMinion => "summon-minion",
            Spell::Heal => "heal",
            Spell::IceShard => "ice-shard",
        }
    }

    /// Panics if the slug names no row; the tests catch that first.
    fn row(self) -> &'static Row {
        ROWS.get(self.slug())
            .unwrap_or_else(|| panic!("no row in docs/spelldb for {}", self.slug()))
    }

    /// Whole points of mana. A row with no `mana_cost` casts for free.
    pub fn mana(self) -> u32 {
        self.row().mana_cost.unwrap_or(0)
    }

    /// [`Self::mana`] in the tenths a pool counts in.
    pub fn draws(self) -> u32 {
        self.mana() * SCALE
    }

    /// Real seconds before it can be cast again.
    pub fn cooldown(self) -> f32 {
        self.row().cooldown_ms.unwrap_or(0) as f32 / 1000.0
    }

    /// Meaning is per spell: Holy Shield's armour, Venom Bolt's venom, Heal's
    /// mending, a minion's blow.
    pub fn power(self) -> i32 {
        self.row().power.unwrap_or(0)
    }

    /// Game minutes, so the duration scales with day length.
    pub fn minutes(self) -> f32 {
        self.row().duration_ms.unwrap_or(0) as f32 / 60_000.0
    }

    /// [`Self::minutes`] in real seconds at the world's day length.
    pub fn seconds(self) -> f32 {
        real_seconds(self.minutes())
    }

    /// Real seconds of gathering before it goes off. For a thrown spell this
    /// is also aiming time.
    pub fn gathering(self) -> f32 {
        self.row().cast_time_ms.unwrap_or(0) as f32 / 1000.0
    }

    /// How far it reaches, in world units; the row states tiles.
    pub fn reach(self) -> f32 {
        self.row().range.unwrap_or(0) as f32 * TILE_SIZE as f32
    }

    /// Its range as the row states it, in tiles.
    pub fn range_tiles(self) -> u32 {
        self.row().range.unwrap_or(0)
    }

    /// Hit radius in world units; the row states tiles.
    pub fn girth(self) -> f32 {
        self.row().radius.unwrap_or(0) as f32 * TILE_SIZE as f32
    }

    /// Thrown along a line, and able to miss.
    pub fn flies(self) -> bool {
        SpellTarget::try_from(self.row().target) == Ok(SpellTarget::Projectile)
    }

    /// Laid on any friendly body, the caster included.
    pub fn lands_on_a_friend(self) -> bool {
        SpellTarget::try_from(self.row().target) == Ok(SpellTarget::Ally)
    }

    /// Raises something.
    pub fn summons(self) -> bool {
        SpellEffect::try_from(self.row().effect) == Ok(SpellEffect::Summon)
    }

    /// Takes [`Self::power`] off what it lands on, as a blow does.
    pub fn hurts(self) -> bool {
        SpellEffect::try_from(self.row().effect) == Ok(SpellEffect::Damage)
    }

    /// Cast by what is held in the sword hand rather than read off a rune:
    /// nothing is spent but mana, and it is never on the hotbar.
    pub const fn wielded(self) -> bool {
        matches!(self, Spell::IceShard)
    }

    /// World units a second it flies at. A thrown spell that hurts states how
    /// long its whole range takes in `duration_ms`, which for it has no other
    /// meaning; the rest fly at [`BOLT_SPEED`].
    pub fn speed(self) -> f32 {
        match self.row().duration_ms {
            Some(ms) if ms > 0 && self.hurts() => self.reach() / (ms as f32 / 1000.0),
            _ => BOLT_SPEED,
        }
    }

    /// What it takes off what it lands on, in tenths.
    pub fn hurt(self) -> u32 {
        match self.hurts() {
            true => self.power().max(0) as u32 * SCALE,
            false => 0,
        }
    }
}

/// Every spell cast from a wand, in no order a bar shows.
pub const WIELDED: [Spell; 1] = [Spell::IceShard];

/// Whether a thrown spell that [hurts](Spell::hurts), loosed at `began` and
/// going from `was` to `now`, breaks on the way. It flies at the level it was
/// loosed from: ground higher than that stops it, as does rock or a wall at
/// that level, but ground lower lets it by, so a shard goes off a height and
/// down past the face and dies at the foot of one shot from below. On one
/// level that is the walking rule's straight line.
pub fn breaks(began: bevy_math::Vec2, was: bevy_math::Vec2, now: bevy_math::Vec2) -> bool {
    use crate::chunk::{TILE_SIZE, world_to_tile};
    let level = |tile| crate::laid::height(tile).unwrap_or_else(|| crate::height::height(tile));
    let walkable =
        |tile| crate::laid::walkable(tile).unwrap_or_else(|| crate::height::walkable(tile));
    let flown = level(world_to_tile(began));
    let step = TILE_SIZE as f32 / 2.0;
    let samples = (was.distance(now) / step).ceil().max(1.0) as usize;
    let mut last = None;
    for nth in 1..=samples {
        let tile = world_to_tile(was.lerp(now, nth as f32 / samples as f32));
        if last == Some(tile) {
            continue;
        }
        last = Some(tile);
        let height = level(tile);
        if height > flown || (height == flown && !walkable(tile)) {
            return true;
        }
    }
    crate::route::crosses_built(was, now) || crate::route::crosses_tower(was, now)
}

/// Real seconds a span of game minutes lasts at the world's day length.
pub fn real_seconds(minutes: f32) -> f32 {
    minutes / ((24.0 * 60.0) / crate::clock::DAY_SECONDS as f32)
}

/// Health a Holy Shield lends on top of the body's own, in tenths.
pub const SHIELD_HEALTH: u32 = 10 * SCALE;

/// Mended on top of the room [`SHIELD_HEALTH`] makes, in tenths.
pub fn shield_mends() -> u32 {
    Spell::HolyShield.row().mend.unwrap_or(0) * SCALE
}

/// Health of `current` out of `max` once a Holy Shield lands, in tenths. A
/// fresh one fills the room it lends, or a hurt body would be no less hurt.
pub fn blessed(current: u32, max: u32, fresh: bool) -> (u32, u32) {
    let (current, max) = match fresh {
        true => (current + SHIELD_HEALTH, max + SHIELD_HEALTH),
        false => (current, max),
    };
    ((current + shield_mends()).min(max), max)
}

/// The worst venom a Holy Shield's ward turns away: a worm's.
pub const WARDED_AGAINST: u8 = 2;

/// Armour a Holy Shield lends, in tenths.
pub fn shield_armor() -> u32 {
    Spell::HolyShield.power().max(0) as u32 * SCALE
}

/// What a Heal mends, in tenths.
pub fn heal_mends() -> u32 {
    Spell::Heal.power().max(0) as u32 * SCALE
}

/// How fast a thrown spell flies, in world units a second. Slow enough to see
/// a miss.
pub const BOLT_SPEED: f32 = 90.0;

/// How far a minion looks for something to fight, in world units.
pub const MINION_NOTICE: f32 = 90.0;

/// How close a minion has to be to shove what it fights, in world units.
pub const MINION_REACH: f32 = 18.0;

/// A minion's quarry is dropped only beyond this, wider than [`MINION_NOTICE`]
/// so two targets near the edge do not make it jitter between them.
pub const MINION_FORGET: f32 = 140.0;

/// Seconds between a minion's shoves; slow on purpose, a minion is a wall
/// rather than a fighter.
pub const MINION_SHOVES_EVERY: f32 = 1.4;

/// A risen minion's walk, in world units a second.
pub const MINION_WALK: f32 = 18.0;

/// Speed per unit of a minion's remaining gap, capped at [`MINION_WALK`], so it
/// eases in and out instead of starting and stopping hard.
pub const MINION_EAGERNESS: f32 = 2.2;

/// Speeds below this count as standing: the easing never reaches zero.
pub const MINION_CREEP: f32 = 2.5;

/// How near its owner a minion counts as near, for rising. Wider than it walks
/// to, so trailing behind still counts.
pub const MINION_NEAR_ENOUGH: f32 = 140.0;

/// Real seconds near its owner that make a minion full-grown, when it rises to
/// stay for good, however long its row has it stay.
pub const MINION_GROWS: f32 = 45.0;

/// How many minions a party may have at once online, risen or not.
pub const MINIONS_AT_ONCE: usize = 1;

/// How grown a minion is after `near` real seconds near its owner, 0 to 1.
pub fn minion_grown(near: f32) -> f32 {
    (near / MINION_GROWS).clamp(0.0, 1.0)
}

/// What becomes of a minion that has yet to rise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinionFate {
    /// Nothing yet.
    Stays,
    /// Kept for good.
    Rises,
    /// Its hours are up, and it was not kept company enough.
    Crumbles,
}

/// The fate of a minion after `near` real seconds near its owner, its hours
/// `up` or not.
pub fn minion_fate(near: f32, up: bool) -> MinionFate {
    match (minion_grown(near) >= 1.0, up) {
        (true, _) => MinionFate::Rises,
        (false, true) => MinionFate::Crumbles,
        (false, false) => MinionFate::Stays,
    }
}

/// How far a risen minion looks for a tree; nearer than for a fight so it does
/// not wander off from its owner.
pub const MINION_SEES_WOOD: f32 = 110.0;

/// How near the bark a risen minion swings from, in world units.
pub const MINION_CHOPPING_RANGE: f32 = 16.0;

/// Seconds between a risen minion's swings; slower than a player chopping.
pub const MINION_SWINGS_EVERY: f32 = 1.6;

/// How far from its owner a risen minion keeps felling. Inside
/// [`MINION_NEAR_ENOUGH`], so working never costs it the company.
pub const MINION_LEASH: f32 = 120.0;

/// What a minion's shove takes off, in tenths: the summoning's power.
pub fn minion_hits() -> u32 {
    Spell::SummonMinion.power().max(0) as u32 * SCALE
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_bolt_flies_off_a_height_and_dies_at_the_foot_of_one_shot_from_below() {
        use crate::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
        use bevy_math::IVec2;
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * TILE_SIZE as f32;
        let span = CHUNK_TILES as i32;
        for way in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
            let lip = (0..64)
                .flat_map(|n| {
                    let at = ChunkCoord(IVec2::new(n % 8 - 4, n / 8 - 4) * 3);
                    crate::work_out_levels(at);
                    (0..span * span).map(move |k| at.origin_tile() + IVec2::new(k % span, k / span))
                })
                .find(|top| {
                    let h = crate::height::height(*top);
                    let run = |d: i32| *top + way * d;
                    (0..2).all(|d| {
                        crate::height::height(run(-d)) == h && crate::height::walkable(run(-d))
                    }) && (1..6).all(|d| crate::height::height(run(d)) < h)
                        && !crate::route::crosses_built(centre(run(-1)), centre(run(5)))
                        && !crate::route::crosses_tower(centre(run(-1)), centre(run(5)))
                })
                .unwrap_or_else(|| panic!("no lip falling {way} near the origin"));
            let (high, low) = (centre(lip - way), centre(lip + way * 5));
            assert!(
                !breaks(high, high, low),
                "a bolt from the height broke on the way down {way}"
            );
            assert!(
                breaks(low, low, high),
                "a bolt from below went up the face {way}"
            );
            assert!(
                crate::route::blocked(high, low, &crate::route::Unknown),
                "a walker crossed the lip {way}"
            );
            let (top, foot) = (centre(lip), centre(lip + way * 2));
            assert!(
                crate::route::steel_stopped(top, foot),
                "a blade reached over the lip {way}"
            );
            assert!(
                !crate::route::steel_stopped(high, top),
                "a blade on the height was stopped {way}"
            );
            let flat = high - way.as_vec2() * TILE_SIZE as f32;
            assert_eq!(
                breaks(flat, flat, high),
                crate::route::blocked(flat, high, &crate::route::Unknown),
                "the flat changed {way}"
            );
        }
    }
    use super::*;

    #[test]
    fn every_spell_has_a_row() {
        for spell in SPELLS.into_iter().chain(WIELDED) {
            assert_eq!(spell.row().r#ref, spell.slug());
        }
    }

    #[test]
    fn the_bolt_flies_the_shield_and_heal_land_on_friends_and_the_minion_rises() {
        assert!(Spell::VenomBolt.flies());
        assert!(Spell::HolyShield.lands_on_a_friend() && Spell::Heal.lands_on_a_friend());
        assert!(Spell::SummonMinion.summons());
        assert!(!Spell::Heal.flies() && !Spell::Heal.summons());
    }

    #[test]
    fn a_minion_rises_at_45_seconds_of_company_or_crumbles_after_a_quarter_of_an_hour() {
        assert_eq!(Spell::SummonMinion.seconds(), 15.0 * 60.0);
        assert_eq!(minion_fate(44.0, false), MinionFate::Stays);
        assert_eq!(minion_fate(44.0, true), MinionFate::Crumbles);
        assert_eq!(minion_fate(45.0, false), MinionFate::Rises);
        assert_eq!(minion_fate(45.0, true), MinionFate::Rises);
        assert_eq!(
            [0.0, 22.5, 45.0, 900.0].map(minion_grown),
            [0.0, 0.5, 1.0, 1.0]
        );
    }

    #[test]
    fn a_shield_mends_what_its_row_says_and_fills_the_room_it_lends() {
        assert_eq!(shield_mends(), 10 * SCALE);
        assert_eq!(
            blessed(500, 1000, true),
            (500 + SHIELD_HEALTH + shield_mends(), 1000 + SHIELD_HEALTH)
        );
        assert_eq!(
            blessed(990, 1000, true),
            (1000 + SHIELD_HEALTH, 1000 + SHIELD_HEALTH)
        );
        assert_eq!(blessed(500, 1100, false), (500 + shield_mends(), 1100));
    }

    #[test]
    fn a_shard_flies_hurts_and_is_cast_from_the_hand_alone() {
        let shard = Spell::IceShard;
        assert!(shard.flies() && shard.hurts() && shard.wielded());
        assert!(!SPELLS.contains(&shard), "a wand's spell went on the bar");
        assert!(
            SPELLS
                .iter()
                .all(|spell| !spell.wielded() && !spell.hurts())
        );
        assert_eq!(shard.mana(), 5);
        assert_eq!(shard.range_tiles(), 14, "the wand reaches as its row says");
        assert!(shard.reach() > Spell::VenomBolt.reach());
        assert_eq!(shard.gathering(), 0.0, "a shard waits to be loosed");
        assert!(shard.hurt() > 0);
        assert!(
            shard.speed() > BOLT_SPEED,
            "a shard is no quicker than the bolt"
        );
        let seconds = shard.reach() / shard.speed();
        assert!((0.3..2.0).contains(&seconds), "{seconds}s in the air");
        assert_eq!(Spell::VenomBolt.speed(), BOLT_SPEED);
    }
}
