//! The creature tables' sheets, in the tables' own points.
//!
//! Read from `docs/npcdb` through the baked registry, so the game and the
//! server spawn every creature from the one row that describes it. Here rather
//! than in the game because the server rules on the same numbers: a worm it
//! spawns has the health the client draws, and a bite hurts what the row says.
#![allow(
    clippy::disallowed_types,
    reason = "read by systems on the frame, never from a worker, so nothing races the frame for one"
)]

use std::collections::HashMap;
use std::sync::LazyLock;

#[cfg(feature = "bevy")]
use bevy_ecs::prelude::Component;
use kbve_proto::kbve::npc::v1::{CreatureFamily, Npc, NpcRegistry, NpcStats};

use crate::fight::Fighter;
use crate::status::Blood;
use prost::Message;

/// The adventurer's walk, in world pixels a second. A walk step is 13 px
/// (26 px cycle), so this turns the legs over ~1.6/s; faster skates. Animation
/// advances by distance, so this can move freely. See the game's
/// `character::WALK_STEP_PIXELS`.
pub const WALK_SPEED: f32 = 42.0;

/// The adventurer's run, in world pixels a second. Running is its own LPC
/// cycle with a longer stride and a flight phase, not a faster walk.
pub const RUN_SPEED: f32 = 90.0;

/// The eight-way adventurer's: the sprint is its art's 90 ms a frame, the walk
/// a tad past the old rig's. Only Adventure plays at these.
pub const ADVENTURER_WALK_SPEED: f32 = 48.0;
/// See [`ADVENTURER_WALK_SPEED`].
pub const ADVENTURER_RUN_SPEED: f32 = 128.0;

/// A body in stealth, which neither walks at full pace nor runs.
pub const SNEAK_SPEED: f32 = WALK_SPEED * 0.5;

/// Field order and signed types follow the schema; readers clamp.
#[cfg_attr(feature = "bevy", derive(Component))]
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs, reason = "each field is its `NpcStats` namesake")]
pub struct Stats {
    pub hp: i32,
    pub max_hp: i32,
    pub attack: i32,
    /// Natural defense, separate from worn armour.
    pub defense: i32,
    /// A coarse rank; [`Self::move_speed`] is the speed.
    pub speed: i32,
    pub mp: i32,
    pub max_mp: i32,
    pub ep: i32,
    pub max_ep: i32,
    pub armor: i32,
    pub intelligence: i32,
    pub strength: i32,
    pub agility: i32,
    /// Per second.
    pub hp_regen: f32,
    pub mp_regen: f32,
    pub ep_regen: f32,
    pub special_attack: i32,
    pub special_defense: i32,
    /// 100 is neutral.
    pub accuracy: i32,
    pub evasion: i32,
    pub crit_rate: i32,
    /// Multiplier: 1.5 is half again.
    pub crit_damage: f32,
    /// World units per step, not pixels per second. See [`Stats::UNREAD`].
    pub move_speed: f32,
    pub max_hunger: i32,
    pub max_fatigue: i32,
    /// None where its row says nothing, which is not a will of nought.
    pub will: Option<i32>,
    pub hunger_per_sec: f32,
    pub fatigue_per_sec: f32,
    /// Fills while fighting, so a body is born at zero.
    pub rage: i32,
    pub max_rage: i32,
    /// Drained per second once a fight is over.
    pub rage_decay: f32,
    pub charisma: i32,
}

impl Stats {
    /// Fields carried but not yet read, and what each is waiting for.
    ///
    /// * `speed`, `move_speed` -- the schema's units differ from this game's
    ///   pixels per second and nothing converts yet. See `actor::player::Speeds`.
    /// * `agility`, `intelligence`, `charisma` -- nothing derives from them
    ///   yet; that is a design decision still to make. `will` is where a
    ///   band's heart starts; see `heart::Heart::of_will`.
    /// * `special_attack`, `special_defense` -- no magical damage yet.
    /// * `accuracy`, `evasion` -- every blow lands.
    /// * `crit_rate`, `crit_damage` -- no crits yet.
    /// * `max_hunger`, `hunger_per_sec`, `max_fatigue`, `fatigue_per_sec` --
    ///   no food or sleep yet.
    /// * `ep_regen` -- energy regen is per-situation in `vitals::breathe`
    ///   (sitting beats walking), not a flat per-creature rate.
    #[allow(dead_code, reason = "a note about the fields, not a value")]
    pub const UNREAD: () = ();

    /// Base for every sheet, so a new schema field defaults everywhere rather
    /// than breaking every declaration.
    pub const NOTHING: Stats = Stats {
        hp: 0,
        max_hp: 0,
        attack: 0,
        defense: 0,
        speed: 0,
        mp: 0,
        max_mp: 0,
        ep: 0,
        max_ep: 0,
        armor: 0,
        intelligence: 0,
        strength: 0,
        agility: 0,
        hp_regen: 0.0,
        mp_regen: 0.0,
        ep_regen: 0.0,
        special_attack: 0,
        special_defense: 0,
        accuracy: NEUTRAL,
        evasion: 0,
        crit_rate: 0,
        crit_damage: 1.0,
        move_speed: 0.0,
        max_hunger: 0,
        max_fatigue: 0,
        will: None,
        hunger_per_sec: 0.0,
        fatigue_per_sec: 0.0,
        rage: 0,
        max_rage: 0,
        rage_decay: 0.0,
        charisma: 0,
    };

    /// `const` so creatures can derive their stated damage from it
    /// (`worm::BITE_HURTS`).
    ///
    /// Strength is added in steps of [`PER_POINT`] rather than multiplied: the
    /// sheets aren't on one scale (player 10, worm 3), so any multiplier
    /// either guts a worm's bite or makes the player hit for a dozen.
    pub const fn hit(self) -> u32 {
        self.hit_points() * SCALE
    }

    /// [`Self::hit`] in the tables' points, which is what the wire counts.
    pub const fn hit_points(self) -> u32 {
        let from_strength = match self.strength {
            strong if strong > 0 => strong / PER_POINT,
            _ => 0,
        };
        match self.attack + from_strength {
            hit if hit > 0 => hit as u32,
            _ => 0,
        }
    }

    /// What one swing of this body is worth, in tenths: its whole blow with
    /// a weapon drawn, [`BARE_SHARE`] of it without.
    pub fn swing(self, armed: bool) -> u32 {
        let hit = self.hit();
        match armed {
            true => hit,
            false => ((hit as f32 * BARE_SHARE).floor() as u32).max(1),
        }
    }

    /// What of a blow the body turns aside, in tenths, before anything lent:
    /// its hide and its natural defence.
    pub const fn guard(self) -> u32 {
        let worn = match self.armor {
            held if held > 0 => held as u32 * SCALE,
            _ => 0,
        };
        worn + self.toughness()
    }

    /// Scales only the numbers a fight reads, and never below one: a slime
    /// with no health would die the frame it is born.
    pub fn shrunk(self, size: f32) -> Stats {
        if size >= 1.0 {
            return self;
        }
        let scale = |value: i32| ((value as f32 * size).round() as i32).max(1);
        Stats {
            hp: scale(self.hp),
            max_hp: scale(self.max_hp),
            attack: scale(self.attack),
            ..self
        }
    }

    /// Natural defence in the runtime's tenths, as [`Self::hit`] is.
    pub const fn toughness(self) -> u32 {
        match self.defense {
            held if held > 0 => held as u32 * SCALE,
            _ => 0,
        }
    }
}

/// A bare `0` here would make an unfilled field "never hits" once accuracy is read.
pub const NEUTRAL: i32 = 100;

/// Runtime units per table point. Tables stay in readable whole points; the
/// runtime counts tenths so armour shares have room to resolve (a bite of 2
/// can otherwise only be reduced to 2, 1 or 0). Converted only in
/// the game's `Stats::bundle` and [`Stats::hit`]. Attributes, multipliers and speeds
/// are not scaled.
pub const SCALE: u32 = 10;

/// For the game's `docs` joins. Rounds down so a figure the tables cannot state
/// fails the test rather than passing on a remainder.
pub const fn in_points(units: u32) -> u32 {
    units / SCALE
}

/// Strength per point of damage. Coarse on purpose: at 3 a worm's bite goes
/// from 2 to 3; at 5 every creature keeps its old blow. See [`Stats::hit`].
pub const PER_POINT: i32 = 5;

/// A bare hand's share of the body's blow, floored at one unit so a player
/// who never found the draw key can still fight, badly.
pub const BARE_SHARE: f32 = 1.0 / 3.0;

/// What a rage blow is worth against the swing it is made of. Enough to
/// prefer without making the other key a mistake.
pub const RAGE_SHARE: f32 = 1.5;

/// Seconds between a companion's blows, at both ends. Slower than the
/// player, so companions do not outclass the player.
pub const GUARD_EVERY: f32 = 1.4;

/// How near a companion has to be to land a blow, in world pixels. Arm's
/// reach: it has no prediction to forgive, unlike a player's swing.
pub const GUARD_REACH: f32 = 22.0;

/// Rage per tenth of damage taken, and per tenth dealt. Taking outweighs
/// dealing: a fight you are losing should fill it faster.
pub const RAGE_TAKEN: u32 = 4;
/// See [`RAGE_TAKEN`].
pub const RAGE_DEALT: u32 = 2;

/// Seconds after the last blow before rage drains, and the share of the bar
/// lost each second after that. The pause spans ordinary gaps in a fight.
pub const RAGE_CALM: f32 = 4.0;
/// See [`RAGE_CALM`].
pub const RAGE_COOLS: f32 = 0.15;

/// What a rage blow costs, in tenths of rage. Rage starts empty and fills from
/// fighting, so the cost is small; what it buys is [`RAGE_SHARE`].
pub const RAGE_COST: u32 = 5 * SCALE;

/// A swing of `worth` thrown in a rage.
pub fn fury(worth: u32) -> u32 {
    (worth as f32 * RAGE_SHARE).round() as u32
}

/// Whether a body nobody steers throws its next swing in a rage: only on a
/// full bar, which the swing spends whole. A player picks the moment with the
/// rage key and pays [`RAGE_COST`]; a goblin waits until it boils over.
pub fn furious(rage: u32, most: u32) -> bool {
    most > 0 && rage >= most
}

/// Armour that halves a blow, in the runtime's tenths.
///
/// A share rather than a subtraction: subtraction cliffs at its floor and is
/// worth far more against many small hits than one big one, so crowds and
/// duels could not be balanced together. The share never reaches zero; a
/// landed blow is floored at one unit so it still registers. Two points
/// moved the existing matchups least.
pub const SOAKS: u32 = 2 * SCALE;

/// What of `amount` gets through `armor`, both in tenths. Zero stays zero;
/// flooring it would make every harmless brush hurt.
pub fn through(amount: u32, armor: u32) -> u32 {
    match amount {
        0 => 0,
        // `u64` so a big blow against heavy armour cannot overflow before the divide.
        _ => ((amount as u64 * SOAKS as u64) / (armor as u64 + SOAKS as u64)).max(1) as u32,
    }
}

/// Whether `npc`'s row lists this game: its roles (`villager`, `squad`,
/// `crew`, `magi`) count only then.
pub fn ours(npc: &Npc) -> bool {
    npc.games.iter().any(|game| game == crate::quests::GAME)
}

/// A `docs/npcdb` row, named on the wire by a hash of its ref.
///
/// FNV-1a over the ref, the same id `bevy_npc::ProtoNpcId` gives a row, so a
/// number is stable for as long as the ref is and needs no table to agree on.
#[cfg_attr(feature = "bevy", derive(bevy_reflect::Reflect))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NpcId(pub u64);

impl NpcId {
    /// The id of the row whose ref is `slug`.
    pub const fn of(slug: &str) -> NpcId {
        let bytes = slug.as_bytes();
        let mut hash: u64 = 0xcbf29ce484222325;
        let mut at = 0;
        while at < bytes.len() {
            hash ^= bytes[at] as u64;
            hash = hash.wrapping_mul(0x100000001b3);
            at += 1;
        }
        NpcId(hash)
    }

    fn row(self) -> &'static Row {
        ROWS.get(&self)
            .unwrap_or_else(|| panic!("docs/npcdb has no row {self:?}"))
    }

    /// Its row's ref. Panics on an id no row has, for [`of`]'s reason.
    pub fn slug(self) -> &'static str {
        &self.row().slug
    }

    /// Its row's ref, or none for an id no row has.
    pub fn slug_if_known(self) -> Option<&'static str> {
        ROWS.get(&self).map(|row| row.slug.as_str())
    }

    /// Its row's name, or none for an id no row has.
    pub fn name_if_known(self) -> Option<&'static str> {
        ROWS.get(&self).map(|row| row.name.as_str())
    }

    /// Its row's sheet.
    pub fn sheet(self) -> Stats {
        self.row().sheet
    }

    /// The will its row says it has; none for a row that says nothing, or for
    /// an id no row has.
    pub fn will(self) -> Option<i32> {
        ROWS.get(&self).and_then(|row| row.sheet.will)
    }

    /// The behaviours its row's tags give it.
    pub fn traits(self) -> &'static [Trait] {
        &self.row().traits
    }

    /// Whether its row's `routs` tag lets it break and run as a band does,
    /// rather than fight to the last.
    pub fn routs(self) -> bool {
        ROWS.get(&self).is_some_and(|row| row.routs)
    }

    /// How it heals others, as its row's tags say; by no means for an id no
    /// row has, which a body's own id never is but a stale one may be.
    pub fn heals(self) -> crate::heal::Heals {
        ROWS.get(&self)
            .map_or(crate::heal::Heals::empty(), |row| row.heals)
    }

    /// Whether its row gives it `trait_`.
    pub fn has(self, trait_: Trait) -> bool {
        self.traits().contains(&trait_)
    }

    /// The venom its bite carries, as the level a tick takes: its row's first
    /// ability that poisons, by that ability's power.
    pub fn venom(self) -> Option<u8> {
        self.row().venom
    }

    /// How it fights, if its row says it does.
    pub fn fighter(self) -> Option<Fighter> {
        self.row().fighter
    }

    /// Whether it is a foe to a party: its row's faction is the hostile one.
    pub fn is_foe(self) -> bool {
        self.row().faction == FOES
    }

    /// Whether the realm's watch and its guardians go for it: not the realm's
    /// own nor the players', and either of a faction the realm's row is at war
    /// with or one that strikes first.
    pub fn is_realms_enemy(self) -> bool {
        if self.sides_with_players() || self.faction() == PARTY {
            return false;
        }
        let at_war = crate::faction::factions()
            .iter()
            .find(|faction| faction.slug == REALM)
            .is_some_and(|realm| realm.hostile.iter().any(|them| them == self.faction()));
        at_war || self.fighter().is_some_and(|fighter| fighter.first_strike)
    }

    /// Whether it is a traveller who is nobody's: of [`STRANGERS`], and folk
    /// rather than a creature, as a gate's warden lets in for a toll.
    pub fn is_stranger(self) -> bool {
        self.faction() == STRANGERS && self.kin().is_some()
    }

    /// Its row's faction, as the row names it; empty where it names none.
    pub fn faction(self) -> &'static str {
        &self.row().faction
    }

    /// Whether it serves the realm the players do, and so is not theirs to
    /// strike: its row's faction is [`REALM`].
    pub fn sides_with_players(self) -> bool {
        self.row().faction == REALM
    }

    /// The folk its row says it is born as, e.g. `"goblin"`. `None` too for
    /// a row with no sheet, as a villager's is, rather than a panic: every
    /// body the server names is asked.
    pub fn kin(self) -> Option<&'static str> {
        ROWS.get(&self)?.kin.as_deref()
    }

    /// The conversation it answers from: its row's first `dialogue_graph_refs`.
    pub fn graph(self) -> Option<&'static str> {
        ROWS.get(&self)?.graph.as_deref()
    }

    /// What its row says it is raised to do, e.g. a scout; `None` for a
    /// creature, which has no calling, as for a row with no sheet.
    pub fn calling(self) -> Option<&'static crate::calling::Calling> {
        ROWS.get(&self)?
            .calling
            .as_deref()
            .and_then(crate::calling::of)
    }

    /// The item refs its row says it wears; none for a row with no sheet.
    pub fn equipped(self) -> &'static [String] {
        ROWS.get(&self).map_or(&[], |row| row.equipped.as_slice())
    }

    /// The bleed its bite opens, as the level a cut adds: its row's first
    /// ability that cuts, by that ability's power. Nothing for a row whose
    /// ability cuts at nought.
    pub fn bleed(self) -> Option<u8> {
        self.row().bleed
    }

    /// What it bleeds, if anything. A row with no sheet is townsfolk, who
    /// bleed as anybody does.
    pub fn blood(self) -> Option<Blood> {
        ROWS.get(&self).map_or(Some(Blood::Red), |row| row.blood)
    }
}

/// Every row that keeps a post, and where: its spawn rules' zones that name a
/// settlement and a ground in it, `settlement/ground`.
pub fn posted() -> impl Iterator<Item = (NpcId, &'static str)> {
    ROWS.iter()
        .flat_map(|(id, row)| row.posts.iter().map(move |post| (*id, post.as_str())))
}

/// The faction every party fights.
pub const FOES: &str = "hostile";

/// The faction a party's own bodies are of: an adventurer, an archer, a
/// companion. They strike first, and are nobody's enemy for it.
pub const PARTY: &str = "player";

/// The faction of a traveller who is nobody's: let in by a gate at night
/// for its toll.
pub const STRANGERS: &str = "neutral";

/// The kingdom the players hold for: `docs/mapdb/rareicon.mdx`, whose capital
/// is Rareford.
pub const REALM: &str = "rareicon";

/// What a running game needs of a row, decoded once.
struct Row {
    slug: String,
    name: String,
    sheet: Stats,
    traits: Vec<Trait>,
    routs: bool,
    heals: crate::heal::Heals,
    faction: String,
    venom: Option<u8>,
    bleed: Option<u8>,
    fighter: Option<Fighter>,
    /// Where it keeps a post, if anywhere; see [`posted`].
    posts: Vec<String>,
    kin: Option<String>,
    graph: Option<String>,
    calling: Option<String>,
    equipped: Vec<String>,
    blood: Option<Blood>,
}

/// Every creature with a sheet, read once from the baked `docs/npcdb` registry.
static ROWS: LazyLock<HashMap<NpcId, Row>> = LazyLock::new(|| {
    NpcRegistry::decode(kbve_registry::NPCDB)
        .expect("the baked creature registry decodes")
        .npcs
        .iter()
        .filter_map(|npc| {
            let row = Row {
                posts: npc
                    .spawn_rules
                    .iter()
                    .filter_map(|rule| rule.zone.clone())
                    .filter(|zone| zone.contains('/'))
                    .collect(),
                slug: npc.r#ref.clone(),
                name: npc.name.clone(),
                kin: npc.kin.clone(),
                graph: npc.dialogue_graph_refs.first().cloned(),
                calling: npc.calling.clone(),
                equipped: npc
                    .equipment
                    .iter()
                    .flat_map(|loadout| &loadout.equipped)
                    .map(|entry| entry.item_ref.clone())
                    .collect(),
                blood: match npc.status_immunities.iter().any(|immune| immune == "bleed") {
                    true => None,
                    false => CreatureFamily::try_from(npc.family)
                        .ok()
                        .and_then(Blood::of),
                },
                sheet: Stats::from(npc.stats.as_ref()?),
                traits: npc.tags.iter().filter_map(|tag| Trait::of(tag)).collect(),
                routs: npc.tags.iter().any(|tag| tag == "routs"),
                heals: crate::heal::Heals::of_tags(npc.tags.iter().map(String::as_str)),
                faction: npc
                    .faction
                    .as_ref()
                    .map(|faction| faction.faction_id.clone())
                    .unwrap_or_default(),
                venom: npc
                    .abilities
                    .iter()
                    .find(|ability| ability.status_effect.as_deref() == Some("poison"))
                    .and_then(|ability| ability.status_power)
                    .map(|power| power.max(0) as u8),
                bleed: npc
                    .abilities
                    .iter()
                    .find(|ability| ability.status_effect.as_deref() == Some("bleed"))
                    .and_then(|ability| ability.status_power)
                    .map(|power| power.max(0) as u8)
                    .filter(|power| *power > 0),
                fighter: npc.behavior.as_ref().and_then(|traits| {
                    let art = npc
                        .sprites
                        .iter()
                        .find(|sprite| sprite.form.is_none())
                        .and_then(crate::art::art);
                    let windup = art.as_ref().and_then(|art| art.windup()).unwrap_or(0.0);
                    let blow = art.and_then(|art| art.blow()).unwrap_or(windup);
                    Some(Fighter {
                        aggro: traits.aggro_range?,
                        leash: traits.leash_distance?,
                        reach: traits.reach?,
                        every: traits.attack_every?,
                        chase: traits.chase_speed,
                        riled_for: traits.riled_for,
                        first_strike: traits.first_strike.unwrap_or(false),
                        windup,
                        blow,
                        misses_past: crate::fight::misses_past(&npc.r#ref),
                    })
                }),
            };
            Some((NpcId::of(&npc.r#ref), row))
        })
        .collect()
});

/// A behaviour a row's tags give a creature. A tag that is not one of these
/// is the site's, and is left alone.
#[cfg_attr(feature = "bevy", derive(bevy_reflect::Reflect))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Trait {
    /// Stands, hops and flies.
    Flies,
    /// Comes apart into a smaller pair when it dies.
    Splits,
    /// Lives underground, and is in reach only while it is up.
    Burrows,
    /// Tucks into a shell, and sleeps in it through the night.
    Shell,
    /// Walks the ground with wings folded; turned on a turntable rather than
    /// drawn, so it faces more ways than four.
    Soars,
    /// Runs in a pack that shares one heart.
    Packs,
}

impl Trait {
    /// Every one, for a game that marks a body with each it has.
    pub const ALL: [Trait; 6] = [
        Trait::Flies,
        Trait::Splits,
        Trait::Burrows,
        Trait::Shell,
        Trait::Soars,
        Trait::Packs,
    ];

    fn of(tag: &str) -> Option<Trait> {
        match tag {
            "flies" => Some(Trait::Flies),
            "splits" => Some(Trait::Splits),
            "burrows" => Some(Trait::Burrows),
            "shell" => Some(Trait::Shell),
            "soars" => Some(Trait::Soars),
            "packs" => Some(Trait::Packs),
            _ => None,
        }
    }
}

/// The sheet of the `docs/npcdb` row `slug`.
///
/// Panics on a slug with no row: the registry is baked and tested, so a miss
/// is a typo in code, and a default sheet would be a creature that quietly has
/// no health.
pub fn of(slug: &str) -> Stats {
    NpcId::of(slug).sheet()
}

/// The adventurer, which is every player and every companion.
pub static PLAYER: LazyLock<Stats> = LazyLock::new(|| of("adventurer"));
/// The garden worm.
pub static WORM: LazyLock<Stats> = LazyLock::new(|| of("garden-worm"));
/// The box turtle.
pub static TURTLE: LazyLock<Stats> = LazyLock::new(|| of("box-turtle"));
/// What Summon Minion raises.
pub static MINION: LazyLock<Stats> = LazyLock::new(|| of("minion"));

/// In `slime::KINDS` order, which is the order a roll picks from.
pub const SLIMES: [&str; 3] = ["poison-slime", "demonic-slime", "volcanic-slime"];

/// Which slime a `fauna::slime_at` roll is.
pub fn slime(roll: u32) -> Stats {
    of(SLIMES[roll as usize % SLIMES.len()])
}

/// In `bird::SPECIES` order, which is the order a roll picks from.
pub const BIRDS: [&str; 12] = [
    "blue-jay",
    "cardinal",
    "cedar-waxwing",
    "chickadee",
    "crow",
    "house-finch",
    "hummingbird",
    "magpie",
    "red-robin",
    "stellers-jay",
    "white-dove",
    "wood-thrush",
];

/// Which bird a `fauna::bird_at` roll is.
pub fn bird(roll: u32) -> Stats {
    of(BIRDS[roll as usize % BIRDS.len()])
}

/// A field a row omits becomes zero rather than a rejection, except the
/// neutral-100 and multiplier fields.
impl From<&NpcStats> for Stats {
    fn from(row: &NpcStats) -> Self {
        Stats {
            hp: row.hp,
            max_hp: row.max_hp,
            attack: row.attack,
            defense: row.defense,
            speed: row.speed,
            mp: row.mp.unwrap_or_default(),
            max_mp: row.max_mp.unwrap_or_default(),
            ep: row.ep.unwrap_or_default(),
            max_ep: row.max_ep.unwrap_or_default(),
            armor: row.armor.unwrap_or_default(),
            intelligence: row.intelligence.unwrap_or_default(),
            strength: row.strength.unwrap_or_default(),
            agility: row.agility.unwrap_or_default(),
            hp_regen: row.hp_regen.unwrap_or_default(),
            mp_regen: row.mp_regen.unwrap_or_default(),
            ep_regen: row.ep_regen.unwrap_or_default(),
            special_attack: row.special_attack.unwrap_or_default(),
            special_defense: row.special_defense.unwrap_or_default(),
            // Unfilled means ordinary, not "can never hit".
            accuracy: row.accuracy.unwrap_or(NEUTRAL),
            evasion: row.evasion.unwrap_or_default(),
            crit_rate: row.crit_rate.unwrap_or_default(),
            crit_damage: row.crit_damage.unwrap_or(1.0),
            move_speed: row.move_speed.unwrap_or_default(),
            max_hunger: row.max_hunger.unwrap_or_default(),
            max_fatigue: row.max_fatigue.unwrap_or_default(),
            will: row.will,
            hunger_per_sec: row.hunger_per_sec.unwrap_or_default(),
            fatigue_per_sec: row.fatigue_per_sec.unwrap_or_default(),
            rage: row.rage.unwrap_or_default(),
            max_rage: row.max_rage.unwrap_or_default(),
            rage_decay: row.rage_decay.unwrap_or_default(),
            charisma: row.charisma.unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The realm goes for what it is at war with and for what bites first,
    /// never for its own or a party's own, nor for what keeps to itself.
    #[test]
    fn the_realm_knows_its_enemies() {
        let enemy = |row: &str| NpcId::of(row).is_realms_enemy();
        assert!(enemy("demonic-slime"), "at war with the hostile");
        assert!(enemy("poison-slime"));
        assert!(enemy("garden-worm"));
        assert!(!enemy("dragon"), "the realm's own");
        assert!(!enemy("adventurer"), "a party's own strikes first too");
        assert!(!enemy("glass-slime"), "keeps to itself");
    }

    #[test]
    fn a_scout_boils_over_into_a_swing_that_cuts() {
        let scout = NpcId::of("goblin-scout");
        let most = scout.sheet().max_rage.max(0) as u32 * SCALE;
        assert!(most > 0, "a scout has no rage to fill");
        assert!(!furious(most - 1, most));
        assert!(furious(most, most));
        assert!(!furious(0, 0), "nothing to fill is never full");
        assert_eq!(scout.bleed(), Some(2));
    }

    #[test]
    fn a_goblin_is_born_a_goblin_and_raised_a_scout_or_an_engineer() {
        let calling = |row: &str| {
            NpcId::of(row)
                .calling()
                .map(|calling| calling.r#ref.as_str())
        };
        assert_eq!(calling("goblin-scout"), Some("scout"));
        assert_eq!(calling("goblin-engineer"), Some("engineer"));
        assert_eq!(
            NpcId::of("goblin-scout").kin(),
            NpcId::of("goblin-engineer").kin()
        );
        assert_eq!(calling("garden-worm"), None, "a creature has no calling");
    }

    #[test]
    fn what_bleeds_is_its_family() {
        let blood = |row: &str| NpcId::of(row).blood();
        assert_eq!(blood("adventurer"), Some(Blood::Red));
        assert_eq!(blood("garden-worm"), Some(Blood::Red));
        assert_eq!(blood("poison-slime"), Some(Blood::Ichor));
        assert_eq!(blood("demonic-slime"), Some(Blood::Black));
        assert_eq!(blood("volcanic-slime"), None, "an elemental");
        assert_eq!(blood("minion"), None, "a construct");
    }

    /// The simulation gives every body it puts up health off its row, so a
    /// townsperson's row without a sheet would be a server that will not start.
    #[test]
    fn everybody_the_simulation_puts_up_has_a_sheet() {
        let registry =
            NpcRegistry::decode(kbve_registry::NPCDB).expect("the baked creature registry decodes");
        for npc in &registry.npcs {
            if ours(npc)
                && npc
                    .tags
                    .iter()
                    .any(|tag| tag == "villager" || tag == "squad")
            {
                assert!(
                    ROWS.contains_key(&NpcId::of(&npc.r#ref)),
                    "{} has no stats",
                    npc.r#ref
                );
            }
        }
    }

    #[test]
    fn every_named_sheet_has_a_row() {
        for slug in BIRDS.iter().chain(&SLIMES) {
            assert!(of(slug).max_hp > 0, "{slug} has no health");
        }
        assert_eq!((PLAYER.max_hp, PLAYER.max_ep), (45, 120));
        assert_eq!(WORM.hit(), 2 * SCALE);
        assert_eq!(MINION.defense, 2);
        assert!(TURTLE.max_hp > 0);
    }

    /// The id has to be the one `bevy_npc` gives the same row, or a game and a
    /// tool reading one registry name its creatures differently.
    #[test]
    fn an_id_is_the_hash_of_its_ref() {
        assert_eq!(NpcId::of(""), NpcId(0xcbf29ce484222325));
        assert_eq!(NpcId::of("garden-worm").slug(), "garden-worm");
        assert_eq!(NpcId::of("garden-worm").sheet(), *WORM);
    }

    #[test]
    fn a_row_carries_its_behaviour_and_its_side() {
        let worm = NpcId::of("garden-worm");
        assert!(worm.has(Trait::Burrows));
        assert!(worm.is_foe());
        assert!(NpcId::of("poison-slime").has(Trait::Splits));
        assert!(NpcId::of("poison-slime").is_foe());
        assert!(NpcId::of("box-turtle").has(Trait::Shell));
        for bird in BIRDS {
            assert_eq!(NpcId::of(bird).traits(), [Trait::Flies], "{bird}");
        }
        assert!(NpcId::of("adventurer").traits().is_empty());
        assert_eq!(worm.venom(), Some(2));
        assert_eq!(NpcId::of("box-turtle").venom(), None);
    }

    #[test]
    fn a_row_that_says_nothing_is_ordinary_rather_than_hopeless() {
        let bare = NpcStats {
            hp: 5,
            max_hp: 5,
            attack: 1,
            ..Default::default()
        };
        let sheet = Stats::from(&bare);
        assert_eq!(sheet.max_hp, 5);
        assert_eq!(sheet.max_mp, 0, "a chicken was given mana");
        assert_eq!(sheet.accuracy, NEUTRAL);
        assert_eq!(sheet.crit_damage, 1.0);
    }
}
