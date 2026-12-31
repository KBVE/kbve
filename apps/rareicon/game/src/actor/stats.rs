//! A hand-kept twin of `kbve.npc.v1.NpcStats`, so the game need not depend on
//! prost and the registry. Bodies are spawned from it via [`Embody::bundle`];
//! after that the pools, not the sheet, are the truth. Unread fields: [`Stats::UNREAD`].

use bevy::prelude::*;

use crate::actor::blood::Veins;
use crate::actor::vitals::{Armor, Energy, Exertion, Health, Mana, Rage, Temper};
use rareicon_world::sheet::NpcId;

#[cfg(test)]
pub use rareicon_world::sheet::{NEUTRAL, PER_POINT, in_points};
pub use rareicon_world::sheet::{SCALE, Stats};

/// The half of a sheet that is bevy's, which the shared crate cannot carry.
pub trait Embody {
    /// Pools start full except rage, which starts empty. A zero maximum still
    /// makes a pool of one (see `vitals::Pool`).
    fn bundle(self) -> impl Bundle;
}

impl Embody for Stats {
    fn bundle(self) -> impl Bundle {
        (
            self,
            Health::new(self.max_hp.max(0) as u32 * SCALE),
            Mana::new(self.max_mp.max(0) as u32 * SCALE),
            Energy::new(self.max_ep.max(0) as u32 * SCALE),
            Rage::empty(self.max_rage.max(0) as u32 * SCALE),
            Armor::new(self.armor.max(0) as u32 * SCALE),
            Exertion::default(),
            Temper::default(),
        )
    }
}

/// A row's sheet, and what its body bleeds.
impl Embody for NpcId {
    fn bundle(self) -> impl Bundle {
        (self.sheet().bundle(), Veins(self.blood()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_sheet_is_neutral_rather_than_hopeless() {
        // Accuracy 0 would mean "never hits" once accuracy is read.
        assert_eq!(Stats::NOTHING.accuracy, NEUTRAL);
        assert_eq!(
            Stats::NOTHING.crit_damage,
            1.0,
            "a crit for no extra damage is the neutral multiplier"
        );
    }

    #[test]
    fn a_sheet_with_no_numbers_still_makes_a_body_that_works() {
        let mut app = App::new();
        let who = app.world_mut().spawn(Stats::NOTHING.bundle()).id();
        let body = app.world().entity(who);
        assert!(body.get::<Health>().unwrap().most() >= 1);
        assert_eq!(body.get::<Rage>().unwrap().now(), 0, "born furious");
    }

    #[test]
    fn a_body_is_born_full_of_everything_but_rage() {
        let sheet = Stats {
            max_hp: 20,
            max_mp: 30,
            max_ep: 60,
            max_rage: 100,
            armor: 2,
            ..Stats::NOTHING
        };
        let mut app = App::new();
        let who = app.world_mut().spawn(sheet.bundle()).id();
        let body = app.world().entity(who);

        // Sheets are in points, pools in tenths.
        assert_eq!(body.get::<Health>().unwrap().now(), 20 * SCALE);
        assert_eq!(body.get::<Mana>().unwrap().now(), 30 * SCALE);
        assert_eq!(body.get::<Energy>().unwrap().now(), 60 * SCALE);
        assert_eq!(body.get::<Rage>().unwrap().most(), 100 * SCALE);
        assert_eq!(body.get::<Rage>().unwrap().now(), 0);
        assert_eq!(body.get::<Armor>().unwrap().total(), 2 * SCALE);
    }

    /// Written out rather than derived from the struct, which would only prove
    /// the struct equals itself.
    const SCHEMA: [&str; 32] = [
        "hp",
        "max_hp",
        "attack",
        "defense",
        "speed",
        "mp",
        "max_mp",
        "ep",
        "max_ep",
        "armor",
        "intelligence",
        "strength",
        "agility",
        "hp_regen",
        "mp_regen",
        "ep_regen",
        "special_attack",
        "special_defense",
        "accuracy",
        "evasion",
        "crit_rate",
        "crit_damage",
        "move_speed",
        "max_hunger",
        "max_fatigue",
        "will",
        "hunger_per_sec",
        "fatigue_per_sec",
        "rage",
        "max_rage",
        "rage_decay",
        "charisma",
    ];

    #[test]
    fn the_sheet_carries_every_field_the_schema_has() {
        // `Debug` prints field names: the only macro-free way to list them.
        let said = format!("{:?}", Stats::NOTHING);
        for field in SCHEMA {
            assert!(
                said.contains(&format!("{field}:")),
                "the sheet has no {field}, which the schema has"
            );
        }
    }

    #[test]
    fn strength_counts_towards_a_blow_without_moving_anything_today() {
        use crate::actor::fauna::turtle::TURTLE_STATS;
        use crate::actor::fauna::worm::WORM_STATS;
        use crate::actor::player::PLAYER_STATS;

        let mut brute = Stats::NOTHING;
        brute.strength = PER_POINT * 3;
        assert_eq!(brute.hit(), 3 * SCALE, "strength is not counted at all");

        // Guards the strength change: every creature still hits for what it
        // did before, now in `SCALE` units.
        assert_eq!(PLAYER_STATS.hit(), 5 * SCALE, "the player's blow moved");
        assert_eq!(WORM_STATS.hit(), 2 * SCALE, "the worm's bite moved");
        assert_eq!(TURTLE_STATS.hit(), SCALE, "the turtle's snap moved");
    }

    /// A design limit: the player's whole blow is 5 points, so a beer's single
    /// point of strength has nowhere to land.
    #[test]
    fn a_small_drink_is_not_worth_a_point_of_damage() {
        use crate::actor::player::PLAYER_STATS;

        let lent = |by: i32| {
            let mut drunk = *PLAYER_STATS;
            drunk.strength += by;
            drunk.hit()
        };
        assert_eq!(lent(1), PLAYER_STATS.hit(), "a beer now hits harder");
        assert_eq!(lent(3), PLAYER_STATS.hit(), "a vodka now hits harder");
        assert_eq!(lent(PER_POINT), PLAYER_STATS.hit() + SCALE);
    }

    #[test]
    fn the_sheet_carries_nothing_the_schema_does_not() {
        // Catches a field invented here that the registry has nowhere to put.
        let said = format!("{:?}", Stats::NOTHING);
        let held = said.matches(": ").count();
        assert_eq!(
            held,
            SCHEMA.len(),
            "the sheet has {held} fields and the schema has {}",
            SCHEMA.len()
        );
    }

    #[test]
    fn a_nonsense_sheet_is_clamped_rather_than_trusted() {
        let sheet = Stats {
            attack: -5,
            defense: -1,
            ..Stats::NOTHING
        };
        assert_eq!(sheet.hit(), 0);
        assert_eq!(sheet.toughness(), 0);
    }
}

/// Tuning relationships (worm is two swings, a sprint is ~8 seconds, ...)
/// that no single constant shows, checked against the creature tables.
#[cfg(test)]
mod scale {
    use super::*;
    use crate::actor::fauna::bird::SPECIES;
    use crate::actor::fauna::worm::WORM_STATS;
    use crate::actor::player::PLAYER_STATS;

    #[test]
    fn the_player_sits_where_the_tables_put_a_starting_adventurer() {
        // Between the scout (35 life, 3 attack) and the archer (50 and 6).
        assert!(
            (35..=50).contains(&PLAYER_STATS.max_hp),
            "a player of {} life is not a level-one adventurer",
            PLAYER_STATS.max_hp
        );
        assert!((3..=6).contains(&PLAYER_STATS.attack));
        // A knight, the best-armoured thing in the tables, wears four.
        assert!(PLAYER_STATS.armor <= 4 && PLAYER_STATS.defense <= 4);
    }

    #[test]
    fn a_worm_is_still_two_swings_armed() {
        // The armed/bare gap is what `R` is for. Blows in tenths, sheet health
        // in points.
        let armed = PLAYER_STATS.hit();
        let swings = (WORM_STATS.max_hp as u32 * SCALE).div_ceil(armed);
        assert_eq!(swings, 2, "a worm now takes {swings} swings");

        let bare = ((armed as f32) / 3.0).floor().max(1.0) as u32;
        let bare_swings = (WORM_STATS.max_hp as u32 * SCALE).div_ceil(bare);
        assert!(
            bare_swings >= 5,
            "a bare hand kills a worm in {bare_swings}, so drawing a weapon is pointless"
        );
    }

    #[test]
    fn a_worm_is_worth_walking_away_from_and_not_worth_fearing() {
        // A quarter or so of a player: enough to notice, not a fight.
        use crate::actor::ailment::ticks_per_level;
        use crate::actor::fauna::worm::WORM_VENOM;

        let worst = WORM_STATS.hit() + *WORM_VENOM as u32 * ticks_per_level() * SCALE;
        let share = worst as f32 / (PLAYER_STATS.max_hp as u32 * SCALE) as f32;
        assert!(
            (0.2..=0.4).contains(&share),
            "one worm is {:.0}% of a player",
            share * 100.0
        );
    }

    #[test]
    fn a_bird_is_smaller_than_anything_that_fights() {
        // The tables' small things: a butterfly is 1, a chicken 5. Every
        // species is checked so a stronger bird is a decision, not a typo.
        for species in SPECIES {
            let sheet = species.stats();
            assert!(
                (1..=6).contains(&sheet.max_hp),
                "{} has {} life",
                species.name(),
                sheet.max_hp
            );
            assert_eq!(sheet.attack, 0, "{} has learned to fight", species.name());
        }
    }

    #[test]
    fn a_sprint_is_about_as_long_as_it_ever_was() {
        use crate::actor::vitals::SPRINT_COST;

        let seconds = (PLAYER_STATS.max_ep as u32 * SCALE) as f32 / SPRINT_COST;
        assert!(
            (7.0..=10.0).contains(&seconds),
            "a full pool is {seconds:.1} seconds of running"
        );
    }

    #[test]
    fn a_full_pool_is_a_fight_rather_than_one_swing_or_forty() {
        use crate::actor::combat::SWING_COST;

        let swings = PLAYER_STATS.max_ep as u32 * SCALE / SWING_COST;
        assert!((5..=10).contains(&swings), "a full pool is {swings} swings");
    }

    #[test]
    fn a_spell_is_a_third_of_a_pool_and_refills_at_the_tables_rate() {
        use crate::actor::spell::Spell;

        let cost = Spell::HolyShield.mana();
        let share = cost as f32 / PLAYER_STATS.max_mp as f32;
        assert!(
            (0.25..=0.4).contains(&share),
            "a casting is {:.0}% of a full player",
            share * 100.0
        );
        // Casters in `docs/npcdb` refill in roughly 38-80 seconds.
        let refill = PLAYER_STATS.max_mp as f32 / PLAYER_STATS.mp_regen;
        assert!(
            (35.0..=85.0).contains(&refill),
            "a dry player waits {refill:.0} seconds; the tables say 38 to 80"
        );
    }

    #[test]
    fn a_blessing_is_worth_about_a_quarter_of_the_body_it_is_cast_on() {
        use crate::actor::blessing::SHIELD_HEALTH;
        use rareicon_world::spells::shield_mends;

        let share =
            (SHIELD_HEALTH + shield_mends()) as f32 / (PLAYER_STATS.max_hp as u32 * SCALE) as f32;
        assert!(
            (0.3..=0.6).contains(&share),
            "the shield is worth {:.0}% of a player",
            share * 100.0
        );
    }

    #[test]
    fn no_blessing_puts_more_armour_on_a_body_than_the_world_has() {
        // A knight wears four; above that, with a median table attack of six,
        // nearly every creature is floored to one point of damage. The value
        // comes from `docs/spelldb`, so this caps the row.
        use crate::actor::spell::Spell;

        const HEAVIEST_IN_THE_TABLES: i32 = 4;
        let lent = Spell::HolyShield.power();
        assert!(
            lent <= HEAVIEST_IN_THE_TABLES,
            "the shield lends {lent}, and the toughest thing in the \
             world wears {HEAVIEST_IN_THE_TABLES}"
        );
    }

    #[test]
    fn the_ward_is_built_against_the_venom_that_exists() {
        use crate::actor::blessing::WARDED_AGAINST;
        use crate::actor::fauna::worm::WORM_VENOM;

        assert_eq!(
            WARDED_AGAINST, *WORM_VENOM,
            "the shield and the only venom in the world disagree"
        );
    }
}
