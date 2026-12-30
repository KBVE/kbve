//! What a body carries and wears, and the rules for stacking and spending it,
//! so the server and the offline game keep one bag by one rule.

use std::collections::HashMap;

use bevy_math::Vec2;
use kbve_proto::kbve::common::v1::EquipSlot;
use kbve_proto::kbve::item::v1::{
    Item as Row, ItemBonuses, ItemRegistry, ItemTypeFlag, PlaceMount, StatusEffectKind,
    UseEffectType,
};
pub use kbve_registry::{ItemKey, item};
use prost::Message;
use prost_types::value::Kind;

use crate::clock::WorldTime;
use crate::live::{Made, Table};
use crate::spells::{SPELLS, Spell};
use crate::wear::{Stamp, Wear, Where};

/// Squares in a bag.
pub const BAG_SLOTS: usize = 54;

/// Every material, in the order the game lists them.
pub const MATERIALS: [ItemKey; 17] = [
    item::STONE,
    item::LOG,
    item::BARK,
    item::BRANCHES,
    item::MEAT,
    item::FEATHER,
    item::COMPOST,
    item::GRUBS,
    item::MOSSY_STONE,
    item::COPPER_ORE,
    item::TIN_ORE,
    item::IRON_ORE,
    item::CRYSTAL_ORE,
    item::EMERALD,
    item::SAPPHIRE,
    item::RUBY,
    item::DIAMOND,
];

/// Every drink, in the order the game lists them.
pub const DRINKS: [ItemKey; 9] = [
    item::ECTO_COOLER_DRANK_TYPE_95,
    item::POTION,
    item::VITALITY_POTION,
    item::ELIXIR,
    item::ANTIDOTE,
    item::MANA_POTION,
    item::RAGE_DRAUGHT,
    item::IRON_SKIN_POTION,
    item::FIRE_FLASK,
];

/// Every row, read once from the baked `docs/itemdb` registry, at its key.
static ROWS: Table<Vec<Option<Row>>> = Table::new(|| {
    at_keys(ItemRegistry::decode(kbve_registry::ITEMDB).expect("the baked item registry decodes"))
});

fn at_keys(registry: ItemRegistry) -> Vec<Option<Row>> {
    let mut rows = Vec::new();
    for row in registry.items {
        let at = usize::try_from(row.key).expect("kbve-registry keeps keys to a u16");
        if rows.len() <= at {
            rows.resize(at + 1, None);
        }
        rows[at] = Some(row);
    }
    rows
}

/// Puts the rows `registry` holds in place of every row, for every later
/// [`get`] and everything read off the rows.
#[cfg(feature = "dev")]
pub fn swap(registry: ItemRegistry) {
    ROWS.replace(at_keys(registry));
}

/// Each row's key by its ref, for the tables that name items by ref, read once
/// as they decode.
static KEYS: Made<HashMap<&'static str, ItemKey>> = Made::new(|| {
    ROWS.iter()
        .flatten()
        .map(|row| (row.r#ref.as_str(), ItemKey(row.key as u16)))
        .collect()
});

/// Each placeable row's key and turn by every kit piece it is laid as, a
/// two-tile piece's second tile at the turn of its first.
static PIECES: Made<HashMap<&'static str, (ItemKey, usize)>> = Made::new(|| {
    let mut pieces = HashMap::new();
    for row in ROWS.iter().flatten() {
        let Some(place) = row.place.as_ref() else {
            continue;
        };
        let key = ItemKey(row.key as u16);
        pieces.insert(place.piece.as_str(), (key, 0));
        for (turn, name) in place.turned.iter().enumerate() {
            pieces.insert(name.as_str(), (key, turn));
        }
        for (turn, name) in place.tail.iter().enumerate() {
            pieces.insert(name.as_str(), (key, turn));
        }
    }
    pieces
});

/// Every piece a row stands against a wall, by its name against each:
/// north, east, south, west; a two-tile piece's second tile as well.
static AGAINST: Made<Vec<[&'static str; 4]>> = Made::new(|| {
    ROWS.iter()
        .flatten()
        .filter_map(|row| row.place.as_ref())
        .filter(|place| place.mount() == PlaceMount::Against)
        .flat_map(|place| [&place.turned, &place.tail])
        .filter_map(|names| {
            let names: Vec<&'static str> = names.iter().map(String::as_str).collect();
            <[&'static str; 4]>::try_from(names).ok()
        })
        .collect()
});

/// The pieces the rows stand against a wall, each by its name against
/// north, east, south and west.
pub fn against_walls() -> &'static [[&'static str; 4]] {
    &AGAINST
}

/// The row a laid kit piece is, and which of its `place.turned` it is laid
/// as, so a map's bench and a placed one are the one item.
pub fn placed_as(piece: &str) -> Option<(&'static Row, usize)> {
    PIECES.get(piece).map(|(key, turn)| (get(*key), *turn))
}

/// Quarter turns clockwise a piece laid as its `turn`th name is from its
/// first: a long piece's second is along y, a backed piece's go north, east,
/// south and west.
pub fn quarters(turn: usize) -> u8 {
    (turn % 4) as u8
}

/// `v` turned `quarters` quarter turns clockwise.
pub fn turned(v: Vec2, quarters: u8) -> Vec2 {
    (0..quarters).fold(v, |v, _| Vec2::new(v.y, -v.x))
}

/// What a body is kept off round a laid kit piece's origin, in tiles, from
/// its row's `place.footprint` turned the way it was laid.
pub fn footprint_of(piece: &str) -> Option<(Vec2, Vec2)> {
    let (row, turn) = placed_as(piece)?;
    let footprint = row.place.as_ref()?.footprint?;
    let (a, b) = (
        turned(Vec2::new(footprint.low_x, footprint.low_y), quarters(turn)),
        turned(
            Vec2::new(footprint.high_x, footprint.high_y),
            quarters(turn),
        ),
    );
    Some((a.min(b), a.max(b)))
}

/// The `docs/itemdb` row at `key`.
///
/// Panics on a key with no row; every [`kbve_registry::item`] constant has one.
pub fn get(key: ItemKey) -> &'static Row {
    ROWS.get(usize::from(key.0))
        .and_then(Option::as_ref)
        .unwrap_or_else(|| panic!("no row in docs/itemdb at {key:?}"))
}

/// The key of the row whose ref is `slug`.
pub fn key_of(slug: &str) -> Option<ItemKey> {
    KEYS.get(slug).copied()
}

/// What one of `key` costs to buy, in [`item::COIN`]s: at least one, so
/// nothing a shop holds is free for the taking.
pub fn price(key: ItemKey) -> u32 {
    get(key).buy_price.map_or(1, |price| price.max(1) as u32)
}

/// What a stall gives for one of `key`, in [`item::COIN`]s: its row's sell
/// price, else half what it asks, and never more than it asks.
pub fn offer(key: ItemKey) -> u32 {
    let asks = price(key);
    get(key)
        .sell_price
        .map_or(asks / 2, |price| price.max(0) as u32)
        .min(asks)
}

/// Every row's key, in key order.
pub fn keys() -> impl Iterator<Item = ItemKey> {
    ROWS.iter()
        .enumerate()
        .filter(|(_, row)| row.is_some())
        .map(|(at, _)| ItemKey(at as u16))
}

/// Every row tagged `tag`, in key order.
pub fn tagged(tag: &str) -> Vec<ItemKey> {
    ROWS.iter()
        .flatten()
        .filter(|row| row.tags.iter().any(|held| held == tag))
        .map(|row| ItemKey(row.key as u16))
        .collect()
}

/// This game's rows that are only for show, in key order: the ones a player
/// holds on Steam rather than in a save.
pub fn cosmetics() -> Vec<ItemKey> {
    ROWS.iter()
        .flatten()
        .filter(|row| row.type_flags & ItemTypeFlag::Cosmetic as i32 != 0)
        .filter(|row| row.tags.iter().any(|tag| tag == "rareicon"))
        .map(|row| ItemKey(row.key as u16))
        .collect()
}

/// Whether owning `row` changes nothing a rule counts. A cosmetic can be
/// bought and traded outside the game, so one that fought would be a fight
/// somebody paid for.
pub fn powerless(row: &Row) -> bool {
    let plain = row.equipment.as_ref().is_none_or(|worn| {
        worn.special.is_none()
            && worn
                .bonuses
                .as_ref()
                .is_none_or(|bonuses| *bonuses == ItemBonuses::default())
    });
    plain
        && row.use_effects.is_empty()
        && row.consumable != Some(true)
        && row
            .bonuses
            .as_ref()
            .is_none_or(|said| said.fields.is_empty())
        && row.food.is_none()
        && row.weapon.is_none()
        && row.spell.is_none()
        && row.container.is_none()
}

/// Whether `key` shares a square with its kind. A row that does not say
/// does not.
pub fn stacks(key: ItemKey) -> bool {
    get(key).stackable.unwrap_or(false)
}

/// How many of `key` one square holds. A row that does not stack holds one;
/// one that stacks but names no cap goes as high as a count does.
pub fn max_stack(key: ItemKey) -> u16 {
    let row = get(key);
    match row.stackable.unwrap_or(false) {
        true => row
            .max_stack
            .map_or(u16::MAX, |cap| cap.clamp(1, i32::from(u16::MAX)) as u16),
        false => 1,
    }
}

/// The `docs/itemdb` row that casts `spell`: its rune, or for a
/// [wielded](Spell::wielded) spell the wand, which is held and never spent.
pub const fn rune(spell: Spell) -> ItemKey {
    match spell {
        Spell::IceShard => item::ICE_SHARD_WAND,
        Spell::HolyShield => item::HOLY_SHIELD_RUNE,
        Spell::VenomBolt => item::VENOM_BOLT_RUNE,
        Spell::SummonMinion => item::SUMMON_MINION_RUNE,
        Spell::Heal => item::HEAL_RUNE,
    }
}

/// Seconds after using `key` before it can be used again.
pub fn cooldown(key: ItemKey) -> f32 {
    get(key).cooldown.unwrap_or(0) as f32
}

/// The share of its health below which a body nobody steers drinks.
pub const DRINKS_BELOW: f32 = 0.4;

/// Whether a body nobody steers, with `now` of `most` health, reaches for a
/// drink. A player decides for themselves.
pub fn wants_a_drink(now: u32, most: u32) -> bool {
    most > 0 && (now as f32) < most as f32 * DRINKS_BELOW
}

/// Whether a drink gives health back, the one thing a body nobody steers
/// reaches for or pours: an antidote is kept for a player's own say.
pub fn mends(stack: &Stack) -> bool {
    stack.item.drink().is_some_and(|key| restores(key).0 > 0)
}

/// The first square of `pack` holding something that mends.
pub fn first_drink(pack: &Pack<Stack>) -> Option<usize> {
    pack.slots
        .iter()
        .position(|square| square.as_ref().is_some_and(mends))
}

/// The square a hurt body nobody steers reaches into: a drink first, then
/// food that gives health back, at once or as it works.
pub fn first_mend(pack: &Pack<Stack>) -> Option<usize> {
    let feeds = |stack: &Stack| {
        stack
            .item
            .swallowed()
            .is_some_and(|key| restores(key).0 > 0 || lingers(key).is_some())
    };
    first_drink(pack).or_else(|| {
        pack.slots
            .iter()
            .position(|square| square.as_ref().is_some_and(feeds))
    })
}

fn bonus(key: ItemKey, field: &str) -> u32 {
    match get(key)
        .bonuses
        .as_ref()
        .and_then(|bonuses| bonuses.fields.get(field))
        .and_then(|value| value.kind.as_ref())
    {
        Some(Kind::NumberValue(points)) => points.max(0.0) as u32,
        _ => 0,
    }
}

/// What swallowing `key` gives back, in whole points of health and energy:
/// its row's bonuses, or its `food` block where that says more.
pub fn restores(key: ItemKey) -> (u32, u32) {
    let (heals, energy) = get(key).food.as_ref().map_or((0, 0), |food| {
        (
            food.heals.unwrap_or(0).max(0) as u32,
            food.restore_energy.unwrap_or(0).max(0) as u32,
        )
    });
    (
        bonus(key, "health").max(heals),
        bonus(key, "energy").max(energy),
    )
}

/// What swallowing `key` fills past those, in whole points of mana and rage,
/// read as [`restores`] reads health and energy.
pub fn rouses(key: ItemKey) -> (u32, u32) {
    let mana = (get(key).food.as_ref()).and_then(|food| food.restore_mana);
    (
        bonus(key, "mana").max(mana.unwrap_or(0).max(0) as u32),
        bonus(key, "rage"),
    )
}

/// Whether drinking `key` takes every condition off the body.
pub fn cures(key: ItemKey) -> bool {
    get(key)
        .use_effects
        .iter()
        .any(|effect| effect.r#type() == UseEffectType::RemoveAllNegative)
}

/// Whether drinking `key` lays a holy shield on the body.
pub fn shields(key: ItemKey) -> bool {
    get(key).use_effects.iter().any(|effect| {
        effect.r#type() == UseEffectType::ApplyEffect
            && effect.status_effect() == StatusEffectKind::Shielded
    })
}

/// Real seconds one of a row's `turns` lasts: a draught's course runs out as
/// the next can be drunk.
pub const TURN_SECONDS: f32 = 15.0;

/// How far a flask is thrown, in world pixels.
pub const THROWN_REACH: f32 = crate::TILE_SIZE as f32 * 6.0;

/// How far round where it breaks a flask burns, in world pixels.
pub const SPLASH: f32 = crate::TILE_SIZE as f32 * 2.0;

/// The whole points `key` burns what it breaks on for, where it is thrown
/// rather than drunk.
pub fn burns(key: ItemKey) -> Option<u32> {
    get(key)
        .use_effects
        .iter()
        .find(|effect| effect.r#type() == UseEffectType::DamageAndApply)
        .map(|effect| effect.amount.unwrap_or(0).max(0) as u32)
}

/// What drinking `key` adds to every armed blow, in whole points, and for how
/// many seconds.
pub fn sharpens(key: ItemKey) -> Option<(u32, f32)> {
    get(key)
        .use_effects
        .iter()
        .find(|effect| {
            effect.r#type() == UseEffectType::ApplyEffect
                && effect.status_effect() == StatusEffectKind::Sharpened
        })
        .map(|effect| {
            (
                effect.stacks.unwrap_or(1).max(0) as u32,
                effect.turns.unwrap_or(1).max(0) as f32 * TURN_SECONDS,
            )
        })
}

/// What swallowing `key` goes on mending, in whole points a second, and for
/// how many seconds.
pub fn lingers(key: ItemKey) -> Option<(f32, f32)> {
    let food = get(key).food.as_ref()?;
    let (per_second, lasts) = (food.regen_per_second?, food.regen_duration?);
    (per_second > 0.0 && lasts > 0.0).then_some((per_second, lasts))
}

/// Where a garment is worn. One per slot.
#[cfg_attr(feature = "bevy", derive(bevy_reflect::Reflect))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Slot {
    /// A shirt.
    Shirt,
    /// A jacket.
    Jacket,
    /// Trousers.
    Bottoms,
    /// A belt.
    Belt,
    /// Socks.
    Socks,
    /// Shoes.
    Shoes,
    /// Gloves.
    Gloves,
    /// A cloak, a backpack or a pauldron.
    Shoulders,
    /// Wings.
    Wings,
    /// An axe, on its own layers so it is carried beside a pickaxe.
    Axe,
    /// A pickaxe or a hoe.
    Pick,
    /// A scythe, a seed bag or a watering can.
    Farm,
    /// A sword.
    Sword,
    /// Goggles, spectacles, a monocle or an eyepatch.
    Eyes,
    /// A hat. Last, so the slots before it keep the numbers they are sent as.
    Hat,
}

/// The sheet an axe is drawn from.
pub const AXE: u16 = 1;
/// The sheet a pickaxe is drawn from, in the [`Slot::Pick`] hand.
pub const PICKAXE: u16 = 1;
/// The sheet a hoe is drawn from, in the [`Slot::Pick`] hand.
pub const HOE: u16 = 2;
/// The sheet a fishing rod is drawn from, in the [`Slot::Pick`] hand.
pub const ROD: u16 = 3;
/// The plainer of the two swords.
pub const WOODEN_SWORD: u16 = 1;
/// The ice shard wand, held in the sword's hand: the sword rack's third
/// sheet, baked from the training sword's own frames by the game's
/// `tools/wand.py`.
pub const WAND: u16 = 3;
/// The profession a blade in the sword hand practises.
pub const SWORDSMANSHIP: &str = "swordsmanship";
/// The profession a wand in the sword hand practises.
pub const WANDCRAFT: &str = "wandcraft";
/// The wood a tool's haft is dyed.
pub const WOODEN: u8 = 0;

/// One garment.
#[cfg_attr(feature = "bevy", derive(bevy_reflect::Reflect))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Garb {
    /// Where it is worn.
    pub slot: Slot,
    /// Which sheet, from one.
    pub pick: u16,
    /// Which dye.
    pub hue: u8,
    /// What it had worn when last settled, and when; see [`crate::wear`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub worn: Stamp,
    /// The key of the sigil row bound to it; nought for plain.
    #[cfg_attr(feature = "serde", serde(default))]
    pub mark: u16,
}

/// Share of its life a failed binding scorches off a garment.
const SCORCHED: f32 = 0.1;
/// Share of its life no scorching takes it past, so a tool never breaks of it.
const SCORCHED_TO: f32 = 0.99;

impl Garb {
    /// A new garment.
    pub const fn new(slot: Slot, pick: u16, hue: u8) -> Garb {
        Garb {
            slot,
            pick,
            hue,
            worn: Stamp::NEW,
            mark: 0,
        }
    }

    /// The sigil bound to it.
    pub fn sigil(&self) -> Option<ItemKey> {
        (self.mark != 0).then_some(ItemKey(self.mark))
    }

    /// The spell it casts from the hand, where it is a wand.
    pub fn casts(&self) -> Option<Spell> {
        (self.slot == Slot::Sword && self.pick == WAND).then_some(Spell::IceShard)
    }

    /// The profession a blow or a cast with it in hand practises: one per
    /// kind of weapon, none for a tool or a garment.
    pub fn practises(&self) -> Option<&'static str> {
        match (self.slot, self.pick) {
            (Slot::Sword, WAND) => Some(WANDCRAFT),
            (Slot::Sword, _) => Some(SWORDSMANSHIP),
            _ => None,
        }
    }

    /// Whether it is worn by the work done with it, a blow or a cast at a
    /// time: a tool, a sword or a wand.
    pub fn wears_by_use(&self) -> bool {
        self.is_tool() || self.slot == Slot::Sword
    }

    /// Whether a deed is done with it: an axe, a pick or a hoe.
    pub fn is_tool(&self) -> bool {
        matches!(self.slot, Slot::Axe | Slot::Pick | Slot::Farm)
    }

    /// Whether it is dyed a forged metal: a tier, named by its row rather
    /// than by its cut.
    pub fn forged(&self) -> bool {
        match self.wears_by_use() {
            true => self.hue >= FORGED_TOOL,
            false => self.hue >= FORGED_GARMENT,
        }
    }

    /// Whole points of attack, its row's and its sigil's: what a sword adds
    /// to a blow.
    pub fn attack(&self) -> u32 {
        points(bonuses(self), |bonuses| bonuses.attack)
            + points(sigil_bonuses(self), |bonuses| bonuses.attack)
    }

    /// Whole points of armour, its row's and its sigil's.
    pub fn armor(&self) -> u32 {
        points(bonuses(self), |bonuses| bonuses.armor)
            + points(sigil_bonuses(self), |bonuses| bonuses.armor)
    }

    /// What it adds to a blow at stone: a pickaxe's attack, and only a
    /// pickaxe's, for a rod shares the hand.
    pub fn bite(&self) -> u32 {
        match self.slot == Slot::Pick && self.pick == PICKAXE {
            true => self.attack(),
            false => 0,
        }
    }

    /// What wears it out; see [`Wear::of_garb`].
    pub fn wear(&self) -> Wear {
        Wear::of_garb(self)
    }

    /// What it has worn, sitting at `at`, by `now`.
    pub fn worn_at(&self, at: Where, now: WorldTime) -> f32 {
        self.worn.worn(now).at(&self.wear(), at, now)
    }

    /// What is left of it at `now`, sitting at `at`, from 1.0 new to 0.0.
    pub fn left(&self, at: Where, now: WorldTime) -> f32 {
        self.worn.worn(now).left(&self.wear(), at, now)
    }

    /// How worn it looks, from 100 down to 0: rounded up, so one with
    /// anything left never reads 0.
    pub fn percent(&self, at: Where, now: WorldTime) -> u8 {
        match self.left(at, now) {
            left if left <= 0.0 => 0,
            left => (left * 100.0).ceil().min(100.0) as u8,
        }
    }

    /// Worn through: a garment stays on, a tool or a weapon breaks.
    pub fn ruined(&self, at: Where, now: WorldTime) -> bool {
        self.worn.worn(now).ruined(&self.wear(), at, now)
    }

    /// The clock's wear folded in up to `now`, as it leaves `at`.
    pub fn settle(&mut self, at: Where, now: WorldTime) {
        let now = Stamp::second(now);
        let mut worn = self.worn.worn(now);
        worn.settle(&self.wear(), at, now);
        self.worn = Stamp::of(worn);
    }

    /// `times` uses' wear, sitting at `at` as of `now`.
    pub fn used(&mut self, times: u32, at: Where, now: WorldTime) {
        self.settle(at, now);
        let mut worn = self.worn.worn(now);
        worn.used(&self.wear(), times);
        self.worn = Stamp::of(worn);
    }

    /// A failed binding's wear, sitting at `at` as of `now`. Rows that wear
    /// only by the clock have no use to count, so it is a share of its life.
    pub fn scorched(&mut self, at: Where, now: WorldTime) {
        self.settle(at, now);
        let life = self.wear().life;
        let mut worn = self.worn.worn(now);
        worn.wear = (worn.wear + life * SCORCHED)
            .min(life * SCORCHED_TO)
            .max(worn.wear);
        self.worn = Stamp::of(worn);
    }
}

/// Its row's `equipment.bonuses`.
fn bonuses(garb: &Garb) -> Option<&'static ItemBonuses> {
    let row = Item::Garb(*garb).row()?;
    get(row).equipment.as_ref()?.bonuses.as_ref()
}

/// The `equipment.bonuses` of the sigil bound to it.
fn sigil_bonuses(garb: &Garb) -> Option<&'static ItemBonuses> {
    get(garb.sigil()?).equipment.as_ref()?.bonuses.as_ref()
}

fn points(
    bonuses: Option<&'static ItemBonuses>,
    read: impl Fn(&ItemBonuses) -> Option<i32>,
) -> u32 {
    bonuses
        .and_then(read)
        .map_or(0, |points| points.max(0) as u32)
}

/// The slot the sigil row at `key` binds to, by its `equipment.slot`; `None`
/// for a row that is no sigil.
pub fn binds_to(key: ItemKey) -> Option<Slot> {
    let row = get(key);
    if !row.tags.iter().any(|tag| tag == "sigil") {
        return None;
    }
    match row.equipment.as_ref()?.slot() {
        EquipSlot::MainHand => Some(Slot::Sword),
        EquipSlot::Chest => Some(Slot::Jacket),
        EquipSlot::Head => Some(Slot::Hat),
        _ => None,
    }
}

/// What of a blow everything in `kit` turns aside, in the runtime's tenths,
/// as a sheet's own armour does. Armour worn through turns nothing.
pub fn armor_worn(kit: &[Garb], now: WorldTime) -> u32 {
    let points: u32 = kit
        .iter()
        .filter(|garb| !garb.ruined(Where::Worn, now))
        .map(Garb::armor)
        .sum();
    points * crate::sheet::SCALE
}

/// What everything in `kit` adds to a body's whole health, in whole points.
pub fn health_worn(kit: &[Garb]) -> u32 {
    kit.iter()
        .filter_map(bonuses)
        .filter_map(|bonuses| bonuses.health)
        .map(|points| points.max(0) as u32)
        .sum()
}

/// What one blow did to the tool in a hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Struck {
    /// Nothing that wears by use was in the hand.
    Bare,
    /// It wore, and says whether it now looks different.
    Wore(bool),
    /// It broke, and is gone from the hand.
    Broke(Garb),
}

impl Wardrobe {
    /// One blow struck, or one cast made, at `now` with what is in `slot`.
    pub fn strike(&mut self, slot: Slot, now: WorldTime) -> Struck {
        let Some(tool) = self
            .kit
            .iter_mut()
            .find(|garb| garb.slot == slot && garb.wears_by_use())
        else {
            return Struck::Bare;
        };
        let was = tool.percent(Where::Worn, now);
        tool.used(1, Where::Worn, now);
        if tool.ruined(Where::Worn, now) {
            let broken = *tool;
            self.take_off(slot);
            return Struck::Broke(broken);
        }
        Struck::Wore(tool.percent(Where::Worn, now) != was)
    }

    /// Whether anything worn has not had its clock started, which
    /// [`Wardrobe::stamp`] would start.
    pub fn unstamped(&self) -> bool {
        self.kit.iter().any(|garb| garb.worn.since == 0)
    }

    /// The clock started at `now` on everything worn that has none yet: a
    /// body dressed fresh starts wearing from when it is first seen.
    pub fn stamp(&mut self, now: WorldTime) {
        for garb in self.kit.iter_mut().filter(|garb| garb.worn.since == 0) {
            garb.settle(Where::Worn, now);
        }
    }
}

/// What a body wears: one garment a slot.
#[cfg_attr(feature = "bevy", derive(bevy_reflect::Reflect))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wardrobe {
    /// Each garment worn.
    pub kit: Vec<Garb>,
}

impl Wardrobe {
    /// Dressed in `kit`.
    pub fn of(kit: Vec<Garb>) -> Self {
        let mut wardrobe = Wardrobe::default();
        for garb in kit {
            wardrobe.wear(garb);
        }
        wardrobe
    }

    /// What is worn in `slot`.
    pub fn get(&self, slot: Slot) -> Option<Garb> {
        self.kit.iter().find(|garb| garb.slot == slot).copied()
    }

    /// Puts `garb` on, and gives back what it replaced.
    pub fn wear(&mut self, garb: Garb) -> Option<Garb> {
        let off = self.take_off(garb.slot);
        self.kit.push(garb);
        off
    }

    /// Takes off whatever is in `slot`.
    pub fn take_off(&mut self, slot: Slot) -> Option<Garb> {
        let at = self.kit.iter().position(|garb| garb.slot == slot)?;
        Some(self.kit.remove(at))
    }

    /// What is worn in `slot` changed over with `pack`, by [`Pack::change`]:
    /// taken off, put on from a square, or swapped with one. Says whether
    /// anything moved; with no room it stays on, so nothing ever vanishes.
    /// Each is settled at `now` as it moves, so the clock wears it at the
    /// rate of where it was until then.
    pub fn change(
        &mut self,
        slot: Slot,
        pack: &mut Pack<Stack>,
        into: Option<usize>,
        now: WorldTime,
    ) -> bool {
        let mut worn = self.get(slot).map(|mut garb| {
            garb.settle(Where::Worn, now);
            Stack::new(Item::Garb(garb), 1)
        });
        if !pack.change(slot, &mut worn, into) {
            return false;
        }
        self.take_off(slot);
        if let Some(Stack {
            item: Item::Garb(garb),
            ..
        }) = worn
        {
            self.put_on(garb, now);
        }
        true
    }

    /// Puts `garb` on at `now` out of a bag, settled as it leaves it, and
    /// gives back what it replaced, settled as it comes off.
    pub fn put_on(&mut self, mut garb: Garb, now: WorldTime) -> Option<Garb> {
        garb.settle(Where::Open, now);
        let mut off = self.wear(garb)?;
        off.settle(Where::Worn, now);
        Some(off)
    }

    /// Takes off whatever is in `slot` at `now`, settled as it comes off.
    pub fn take_off_at(&mut self, slot: Slot, now: WorldTime) -> Option<Garb> {
        let mut off = self.take_off(slot)?;
        off.settle(Where::Worn, now);
        Some(off)
    }
}

/// The spell the rune `key` casts, where it is one.
pub fn spell_of(key: ItemKey) -> Option<Spell> {
    SPELLS.into_iter().find(|spell| rune(*spell) == key)
}

/// What one bag square holds, without the count.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    /// A `docs/itemdb` row: one of [`MATERIALS`],
    /// [`FLOWERS`](crate::yields::FLOWERS) or [`DRINKS`], or a [`rune`]. Its
    /// row says whether it stacks.
    Thing(ItemKey),
    /// A garment, which has no row and never stacks.
    Garb(Garb),
}

impl Item {
    /// The rune that casts `spell`.
    pub const fn rune(spell: Spell) -> Item {
        Item::Thing(rune(spell))
    }

    /// Its `docs/itemdb` row's key; a garment has none.
    pub fn key(self) -> Option<ItemKey> {
        match self {
            Item::Thing(key) => Some(key),
            Item::Garb(_) => None,
        }
    }

    /// The spell it casts, where it is a rune.
    pub fn spell(self) -> Option<Spell> {
        self.key().and_then(spell_of)
    }

    /// Its key, where it is one of [`DRINKS`].
    pub fn drink(self) -> Option<ItemKey> {
        self.key().filter(|key| DRINKS.contains(key))
    }

    /// Its key, where a body may swallow it: a drink, or food that gives
    /// something back. A herb has a `food` block and is kept for the still.
    pub fn swallowed(self) -> Option<ItemKey> {
        self.drink().or_else(|| {
            self.key()
                .filter(|key| crate::make::is_food(*key) && restores(*key) != (0, 0))
        })
    }

    /// One of the row `key` as a square holds it: the garment it is worn
    /// as, or else the row itself, as a crafted one lands in a bag.
    pub fn of(key: ItemKey) -> Item {
        garb_of(key).map_or(Item::Thing(key), Item::Garb)
    }

    /// One of the row `key` worn as `worn` says: a tool or garment as it
    /// was, a plain row as itself.
    pub fn worn(key: ItemKey, worn: Stamp) -> Item {
        match garb_of(key) {
            Some(garb) => Item::Garb(Garb { worn, ..garb }),
            None => Item::Thing(key),
        }
    }

    /// Whether it is one of the row `key`, a garment however worn it is.
    pub fn is(self, key: ItemKey) -> bool {
        match self {
            Item::Thing(held) => held == key,
            Item::Garb(garb) => garb_of(key).is_some_and(|new| {
                Garb {
                    worn: garb.worn,
                    ..new
                } == garb
            }),
        }
    }

    /// The row it is one of: a garment's, the first row drawn as it.
    pub fn row(self) -> Option<ItemKey> {
        match self {
            Item::Thing(key) => Some(key),
            Item::Garb(garb) => DRAWN_AS.get(&(garb.slot, garb.pick, garb.hue)).copied(),
        }
    }
}

/// Every row that is a tool a deed is done with, and the garment it is held
/// as, lowest key first.
pub fn tools() -> &'static [(ItemKey, Garb)] {
    static TOOLS: Made<Vec<(ItemKey, Garb)>> = Made::new(|| {
        ROWS.iter()
            .flatten()
            .map(|row| ItemKey(row.key as u16))
            .filter_map(|key| Some((key, garb_of(key)?)))
            .filter(|(_, garb)| garb.wears_by_use())
            .collect()
    });
    &TOOLS
}

/// Each garment's row, by what it is drawn as: the lowest key where several
/// rows look the same.
static DRAWN_AS: Made<HashMap<(Slot, u16, u8), ItemKey>> = Made::new(|| {
    let mut drawn = HashMap::new();
    for key in ROWS.iter().flatten().map(|row| ItemKey(row.key as u16)) {
        if let Some(garb) = garb_of(key) {
            drawn.entry((garb.slot, garb.pick, garb.hue)).or_insert(key);
        }
    }
    drawn
});

/// An item and how many.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stack {
    /// What.
    pub item: Item,
    /// How many; a garment is always one.
    pub count: u16,
    /// What a thing whose row wears had worn when last settled, and when,
    /// shared by all of the square; see [`crate::wear`]. One whose row never
    /// wears keeps [`Stamp::NEW`], and a garment carries its own.
    #[cfg_attr(feature = "serde", serde(default))]
    pub worn: Stamp,
}

impl Stack {
    /// `count` of `item`, never settled.
    pub const fn new(item: Item, count: u16) -> Stack {
        Stack {
            item,
            count,
            worn: Stamp::NEW,
        }
    }

    /// `count` of `item` made, gathered or found at `now`, its clock started
    /// there.
    pub fn fresh(item: Item, count: u16, now: WorldTime) -> Stack {
        let mut stack = Stack::new(item, count);
        stack.settle(Where::Open, now);
        stack
    }

    /// What wears it by the clock: its row's `wear`, for a thing that is
    /// not a garment and has a life to lose.
    pub fn wear(&self) -> Option<Wear> {
        match self.item {
            Item::Thing(key) => Wear::of(key).filter(|wear| wear.life > 0.0),
            Item::Garb(_) => None,
        }
    }

    /// What is left of it at `now`, sitting at `at`, from 1.0 new to 0.0;
    /// none for a thing that never wears.
    pub fn left(&self, at: Where, now: WorldTime) -> Option<f32> {
        let wear = self.wear()?;
        Some(self.worn.worn(now).left(&wear, at, now))
    }

    /// How fresh it looks, from 100 down to 0, rounded up as a garment's is.
    pub fn percent(&self, at: Where, now: WorldTime) -> Option<u8> {
        self.left(at, now).map(|left| match left {
            left if left <= 0.0 => 0,
            left => (left * 100.0).ceil().min(100.0) as u8,
        })
    }

    /// Whether it has spoiled or worn through by `now`, sitting at `at`.
    pub fn ruined(&self, at: Where, now: WorldTime) -> bool {
        self.wear()
            .is_some_and(|wear| self.worn.worn(now).ruined(&wear, at, now))
    }

    /// The clock's wear folded in up to `now`, as it leaves `at`: one never
    /// settled starts its clock here. A thing that never wears is left be.
    pub fn settle(&mut self, at: Where, now: WorldTime) {
        match self.item {
            Item::Garb(mut garb) => {
                garb.settle(at, now);
                self.item = Item::Garb(garb);
            }
            Item::Thing(_) => {
                let Some(wear) = self.wear() else { return };
                let now = Stamp::second(now);
                let mut worn = self.worn.worn(now);
                worn.settle(&wear, at, now);
                self.worn = Stamp::of(worn);
            }
        }
    }

    /// What it is at `now`, having sat at `at`: itself, or once ruined what
    /// it spoils into, as many as a square of that holds and fresh from
    /// `now`, or nothing where it spoils into nothing.
    pub fn spoiled(self, at: Where, now: WorldTime) -> Option<Stack> {
        if !self.ruined(at, now) {
            return Some(self);
        }
        let into = self.wear()?.spoils_into?;
        let mut turned = Stack::new(Item::Thing(into), self.count.min(max_stack(into)));
        turned.settle(at, now);
        Some(turned)
    }
}

/// What a bag square can hold: the client's own stacks and [`Stack`] both.
pub trait Heap: Copy {
    /// The same kind of thing, whatever the count.
    fn same_thing(&self, other: &Self) -> bool;
    /// Whether more of it joins this square rather than taking another.
    fn stacks(&self) -> bool;
    /// How many.
    fn count(&self) -> u16;
    /// Sets how many.
    fn set_count(&mut self, count: u16);
    /// How many one square holds, read from its row.
    fn max_stack(&self) -> u16;
    /// The slot it is worn in, if it is a garment.
    fn worn_in(&self) -> Option<Slot>;
    /// `more` of `other`, the same thing, put onto this square: the count,
    /// and whatever else the square shares between them.
    fn join(&mut self, other: &Self, more: u16) {
        let _ = other;
        self.set_count(self.count() + more);
    }
}

impl Heap for Stack {
    fn same_thing(&self, other: &Self) -> bool {
        self.item == other.item
    }

    fn stacks(&self) -> bool {
        match self.item {
            Item::Thing(key) => stacks(key),
            Item::Garb(_) => false,
        }
    }

    fn count(&self) -> u16 {
        match self.item {
            Item::Garb(_) => 1,
            _ => self.count,
        }
    }

    fn set_count(&mut self, count: u16) {
        self.count = count;
    }

    fn max_stack(&self) -> u16 {
        self.item.key().map_or(1, max_stack)
    }

    fn worn_in(&self) -> Option<Slot> {
        match self.item {
            Item::Garb(garb) => Some(garb.slot),
            Item::Thing(_) => None,
        }
    }

    fn join(&mut self, other: &Self, more: u16) {
        if self.worn != other.worn {
            self.worn = self.worn.merge(self.count, other.worn, more);
        }
        self.count += more;
    }
}

/// What one square of `stack`'s kind holds; never less than one, so a square
/// always takes something.
fn cap<S: Heap>(stack: &S) -> u16 {
    match stack.stacks() {
        true => stack.max_stack().max(1),
        false => 1,
    }
}

/// Squares of stacks: a body's bag of [`BAG_SLOTS`], or a cart's bed of as
/// many as its row says.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, PartialEq)]
pub struct Pack<S> {
    /// Each square, empty or holding a stack.
    pub slots: Vec<Option<S>>,
}

impl<S: Heap> Default for Pack<S> {
    fn default() -> Self {
        Self::of(BAG_SLOTS)
    }
}

impl<S: Heap> Pack<S> {
    /// `squares` of them, every one empty.
    pub fn of(squares: usize) -> Self {
        Self {
            slots: vec![None; squares],
        }
    }

    /// [`Pack::fill`], saying whether all of it went in.
    pub fn take_in(&mut self, stack: S) -> bool {
        self.fill(stack) == 0
    }

    /// Tops up squares of its kind to their cap, then opens empty ones, and
    /// gives back how many found no room: the caller decides whether those are
    /// left behind.
    pub fn fill(&mut self, stack: S) -> u16 {
        let cap = cap(&stack);
        let mut left = stack.count();
        if stack.stacks() {
            for held in self.slots.iter_mut().flatten() {
                if left == 0 {
                    break;
                }
                if held.same_thing(&stack) && held.count() < cap {
                    let more = left.min(cap - held.count());
                    held.join(&stack, more);
                    left -= more;
                }
            }
        }
        for slot in self.slots.iter_mut().filter(|slot| slot.is_none()) {
            if left == 0 {
                break;
            }
            let mut part = stack;
            part.set_count(left.min(cap));
            left -= part.count();
            *slot = Some(part);
        }
        left
    }

    /// Takes one of what `want` is out of the first square holding any, and
    /// clears the square when its last one goes.
    pub fn hand_out(&mut self, want: S) -> bool {
        self.spend_one(|held| held.same_thing(&want))
    }

    /// Takes one out of the first square `which` picks.
    pub fn spend_one(&mut self, which: impl Fn(&S) -> bool) -> bool {
        for slot in self.slots.iter_mut() {
            let Some(held) = slot else { continue };
            if !which(held) || held.count() == 0 {
                continue;
            }
            let left = held.count() - 1;
            if left == 0 {
                *slot = None;
            } else {
                held.set_count(left);
            }
            return true;
        }
        false
    }

    /// How many of what `which` picks, across every square.
    pub fn count(&self, which: impl Fn(&S) -> bool) -> u16 {
        self.slots
            .iter()
            .flatten()
            .filter(|held| which(held))
            .map(Heap::count)
            .fold(0, u16::saturating_add)
    }

    /// Squares in use.
    pub fn used(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    /// How many more of what `stack` is would go in.
    pub fn room(&self, stack: &S) -> u32 {
        let cap = cap(stack);
        self.slots
            .iter()
            .map(|slot| match slot {
                None => u32::from(cap),
                Some(held) if stack.stacks() && held.same_thing(stack) => {
                    u32::from(cap.saturating_sub(held.count()))
                }
                Some(_) => 0,
            })
            .sum()
    }

    /// Whether [`Pack::take_in`] would find room for all of `stack`.
    pub fn fits(&self, stack: &S) -> bool {
        self.room(stack) >= u32::from(stack.count())
    }

    /// Whether `square` holds at least `want`'s count of what `want` is.
    pub fn holds(&self, square: usize, want: &S) -> bool {
        matches!(
            self.slots.get(square),
            Some(Some(held)) if held.same_thing(want) && held.count() >= want.count()
        )
    }

    /// Moves `count` of what is in `square` into `to`, all or nothing: a square
    /// holding fewer, or a bag with no room, refuses and nothing moves.
    pub fn pass(&mut self, square: usize, count: u16, to: &mut Pack<S>) -> bool {
        let Some(Some(held)) = self.slots.get(square).copied() else {
            return false;
        };
        if count == 0 || held.count() < count {
            return false;
        }
        let mut moving = held;
        moving.set_count(count);
        if !to.fits(&moving) {
            return false;
        }
        let left = held.count() - count;
        self.slots[square] = (left > 0).then(|| {
            let mut kept = held;
            kept.set_count(left);
            kept
        });
        to.take_in(moving)
    }
}

impl Pack<Stack> {
    /// Everything in it that has spoiled by `now`, sitting at `at`, turned
    /// into what it spoils into or gone; nothing else is touched, so a pack
    /// read where nothing turned is not changed. Says whether anything did.
    pub fn spoil(&mut self, at: Where, now: WorldTime) -> bool {
        let mut turned = false;
        for slot in &mut self.slots {
            if let Some(held) = *slot
                && held.ruined(at, now)
            {
                *slot = held.spoiled(at, now);
                turned = true;
            }
        }
        turned
    }

    /// Everything in it brought up to `now` as it leaves `at`, and whatever
    /// has spoiled turned: what a pack is given as anything crosses into or
    /// out of it, so every stamp in it is as of the moment it was left.
    pub fn settle(&mut self, at: Where, now: WorldTime) {
        self.spoil(at, now);
        for held in self.slots.iter_mut().flatten() {
            held.settle(at, now);
        }
    }
}

/// `count` of `from` dropped on `onto`: into it empty, onto more of the same
/// up to its cap -- as much as fits, or all or nothing where `whole` -- or
/// swapped with something else when the whole of `from` is moved.
fn drop_onto<S: Heap>(from: &mut Option<S>, onto: &mut Option<S>, count: u16, whole: bool) -> bool {
    let Some(held) = *from else { return false };
    if count == 0 || held.count() < count {
        return false;
    }
    let left = held.count() - count;
    let rest = |n: u16| {
        (n > 0).then(|| {
            let mut kept = held;
            kept.set_count(n);
            kept
        })
    };
    match *onto {
        None if count <= cap(&held) => {
            *onto = rest(count);
            *from = rest(left);
            true
        }
        Some(mut there) if held.stacks() && there.same_thing(&held) => {
            let room = cap(&held).saturating_sub(there.count());
            let moved = count.min(room);
            if moved == 0 || (whole && moved < count) {
                return false;
            }
            there.join(&held, moved);
            *onto = Some(there);
            *from = rest(held.count() - moved);
            true
        }
        Some(there) if left == 0 => {
            *onto = Some(held);
            *from = Some(there);
            true
        }
        _ => false,
    }
}

/// A worn slot and a square changed over: what is worn goes into the square,
/// empty or holding a garment for the same slot, which goes on in its place.
/// Which way it was dragged does not matter, so putting on and taking off are
/// one rule; nothing ends up worn where it does not fit.
fn change_over<S: Heap>(slot: Slot, worn: &mut Option<S>, square: &mut Option<S>) -> bool {
    let fits = square
        .as_ref()
        .is_none_or(|there| there.worn_in() == Some(slot));
    if !fits || (worn.is_none() && square.is_none()) {
        return false;
    }
    std::mem::swap(worn, square);
    true
}

impl<S: Heap> Pack<S> {
    /// What is `worn` in `slot` changed over with square `into`, as
    /// [`change_over`]; with no square aimed at it comes off into the first
    /// with room, or stays on.
    pub fn change(&mut self, slot: Slot, worn: &mut Option<S>, into: Option<usize>) -> bool {
        match into {
            Some(into) => self
                .slots
                .get_mut(into)
                .is_some_and(|square| change_over(slot, worn, square)),
            None => match *worn {
                Some(off) if self.fits(&off) => {
                    *worn = None;
                    self.take_in(off)
                }
                _ => false,
            },
        }
    }

    /// `count` of `square` moved to `into` of the same pack, as [`drop_onto`]:
    /// onto more of its kind, as much as fits.
    pub fn shift(&mut self, square: usize, into: usize, count: u16) -> bool {
        if square == into || square.max(into) >= self.slots.len() {
            return false;
        }
        let (low, high) = self.slots.split_at_mut(square.max(into));
        let (from, onto) = match square < into {
            true => (&mut low[square], &mut high[0]),
            false => (&mut high[0], &mut low[into]),
        };
        drop_onto(from, onto, count, false)
    }

    /// `count` of `square` moved to `into` of another pack, as [`drop_onto`]:
    /// onto more of its kind, as much as fits.
    pub fn drop_into(&mut self, square: usize, count: u16, to: &mut Pack<S>, into: usize) -> bool {
        match (self.slots.get_mut(square), to.slots.get_mut(into)) {
            (Some(from), Some(onto)) => drop_onto(from, onto, count, false),
            _ => false,
        }
    }

    /// [`Pack::drop_into`], all of `count` or nothing: what is paid for by
    /// the count moves whole.
    pub fn drop_all_into(
        &mut self,
        square: usize,
        count: u16,
        to: &mut Pack<S>,
        into: usize,
    ) -> bool {
        match (self.slots.get_mut(square), to.slots.get_mut(into)) {
            (Some(from), Some(onto)) => drop_onto(from, onto, count, true),
            _ => false,
        }
    }
}

/// How far apart two bodies can stand, in world pixels, and still hand each
/// other something. Wide enough for a whole party's line, see
/// [`crate::line::FORMATION`].
pub const HAND_REACH: f32 = 96.0;

/// Whether bodies standing at `one` and `other` can hand each other something.
pub fn in_hand_reach(one: Vec2, other: Vec2) -> bool {
    one.distance(other) <= HAND_REACH
}

/// Seconds an offer to another player stands unanswered before it lapses.
pub const OFFER_LASTS: f32 = 30.0;

/// Runes of each spell a character starts with, until they scribe their own.
pub const STARTING_RUNES: u16 = 5;

/// Drinks every body starts with.
pub const STARTING_DRINKS: u16 = 3;

/// Sheets on each rack the starting clothes are drawn from: shirts, trousers
/// and shoes, and the cloth dyes. Held to the art by the game's tests.
pub const SHIRTS: u16 = 16;
/// See [`SHIRTS`].
pub const TROUSERS: u16 = 7;
/// See [`SHIRTS`].
pub const SHOES: u16 = 4;
/// See [`SHIRTS`].
pub const CLOTH_DYES: u8 = 11;
/// The first leather hue on a garment rack; the leathers follow the cloths.
pub const LEATHER: u8 = CLOTH_DYES;
/// See [`LEATHER`].
pub const LEATHER_DYES: u8 = 3;
/// The forged hues by the name a row dyes in, after a tool's woods and a
/// garment's leathers.
pub const FORGED_NAMES: [&str; 4] = ["bronze", "iron", "crystal", "diamond"];
/// The first forged hue of a tool's dyes, past the two woods.
pub const FORGED_TOOL: u8 = 2;
/// The first forged hue of a garment's dyes, past the leathers.
pub const FORGED_GARMENT: u8 = LEATHER + LEATHER_DYES;
/// The metal hues, on a rack dyed in metal rather than cloth.
pub const IRON: u8 = 0;
/// See [`IRON`].
pub const BRASS: u8 = 1;

/// The cloth hues by the name a row dyes in, in the game's `CLOTHS` order.
pub const CLOTH_DYE_NAMES: [&str; CLOTH_DYES as usize] = [
    "homespun", "moss", "heather", "rust", "slate", "olive", "plum", "ash", "ochre", "teal", "woad",
];

fn forged(dye: &str) -> Option<u8> {
    FORGED_NAMES
        .iter()
        .position(|name| *name == dye)
        .map(|at| at as u8)
}

/// What wearing the row at `key` puts on, read from its `equipment.garment`.
/// `None` for a row that is not drawn as one, or names a rack or dye this game
/// does not have.
pub fn garb_of(key: ItemKey) -> Option<Garb> {
    let garment = get(key).equipment.as_ref()?.garment.as_ref()?;
    let slot = match garment.slot.as_str() {
        "shirt" => Slot::Shirt,
        "jacket" => Slot::Jacket,
        "bottoms" => Slot::Bottoms,
        "belt" => Slot::Belt,
        "socks" => Slot::Socks,
        "shoes" => Slot::Shoes,
        "gloves" => Slot::Gloves,
        "shoulders" => Slot::Shoulders,
        "wings" => Slot::Wings,
        "eyes" => Slot::Eyes,
        "hat" => Slot::Hat,
        "axe" => Slot::Axe,
        "pick" => Slot::Pick,
        "farm" => Slot::Farm,
        "sword" => Slot::Sword,
        _ => return None,
    };
    let tool = matches!(slot, Slot::Axe | Slot::Pick | Slot::Farm | Slot::Sword);
    let hue = match (slot, garment.dye.as_deref()) {
        (_, None) => 0,
        (_, Some("wood")) if tool => WOODEN,
        (_, Some(metal)) if tool => FORGED_TOOL + forged(metal)?,
        (Slot::Eyes, Some("iron")) => IRON,
        (Slot::Eyes, Some("brass")) => BRASS,
        (Slot::Eyes, Some(_)) => return None,
        (_, Some("tan")) => LEATHER,
        (_, Some("oiled")) => LEATHER + 1,
        (_, Some("rawhide")) => LEATHER + 2,
        (_, Some(dye)) => match forged(dye) {
            Some(metal) => FORGED_GARMENT + metal,
            None => CLOTH_DYE_NAMES.iter().position(|name| *name == dye)? as u8,
        },
    };
    Some(Garb::new(slot, u16::try_from(garment.pick).ok()?, hue))
}

/// What a body of row `npc` wears: each item its row equips that is drawn as
/// a garment, and nothing the row does not name.
pub fn worn_by(npc: crate::sheet::NpcId) -> Vec<Garb> {
    let mut worn = Wardrobe::of(Vec::new());
    for garb in npc
        .equipped()
        .iter()
        .filter_map(|slug| key_of(slug))
        .filter_map(garb_of)
    {
        worn.wear(garb);
    }
    worn.kit
}

/// The whole points of mana each garment adds while worn, by what it is
/// drawn as, off its row's `equipment.bonuses`: a body carries what it wears
/// as garments, not as the rows they came from.
static ATTUNED: Made<HashMap<(Slot, u16, u8), u32>> = Made::new(|| {
    ROWS.iter()
        .flatten()
        .filter_map(|row| {
            let mana = row.equipment.as_ref()?.bonuses.as_ref()?.mana?;
            let garb = garb_of(ItemKey(row.key as u16))?;
            (mana > 0).then_some(((garb.slot, garb.pick, garb.hue), mana as u32))
        })
        .collect()
});

/// The whole points of mana everything in `kit` adds while worn.
pub fn mana_worn(kit: &[Garb]) -> u32 {
    kit.iter()
        .map(|garb| {
            let row = ATTUNED.get(&(garb.slot, garb.pick, garb.hue));
            row.copied().unwrap_or(0) + points(sigil_bonuses(garb), |bonuses| bonuses.mana)
        })
        .sum()
}

/// What body number `who` starts wearing: wooden tools and a sword, and
/// clothes that differ between neighbouring numbers.
pub fn kit_worn(who: usize) -> Vec<Garb> {
    let mut worn = vec![
        Garb::new(Slot::Axe, AXE, WOODEN),
        Garb::new(Slot::Pick, PICKAXE, WOODEN),
        Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN),
    ];
    // Per-slot strides keep neighbouring numbers from changing in step, and a
    // different one for the dye keeps a shared shirt from sharing its colour.
    for (slot, last, stride) in [
        (Slot::Shirt, SHIRTS, 5usize),
        (Slot::Bottoms, TROUSERS, 7),
        (Slot::Shoes, SHOES, 2),
    ] {
        worn.push(Garb::new(
            slot,
            1 + (who.wrapping_mul(stride) % usize::from(last)) as u16,
            (who.wrapping_mul(stride + 1) % usize::from(CLOTH_DYES)) as u8,
        ));
    }
    worn
}

/// What a character's own bag starts with: a hoe, a wand, a few runes of each spell
/// and its drinks.
pub fn kit_bag() -> Pack<Stack> {
    let mut pack = Pack::default();
    pack.take_in(Stack::new(
        Item::Garb(Garb::new(Slot::Pick, HOE, WOODEN)),
        1,
    ));
    pack.take_in(Stack::new(
        Item::Garb(Garb::new(Slot::Sword, WAND, WOODEN)),
        1,
    ));
    for spell in SPELLS {
        pack.take_in(Stack::new(Item::rune(spell), STARTING_RUNES));
    }
    drinks(&mut pack);
    pack
}

/// What a companion's bag starts with: its drinks.
pub fn kit_companion() -> Pack<Stack> {
    let mut pack = Pack::default();
    drinks(&mut pack);
    pack
}

fn drinks(pack: &mut Pack<Stack>) {
    for _ in 0..STARTING_DRINKS {
        pack.take_in(Stack::new(Item::Thing(DRINKS[0]), 1));
    }
}

#[cfg(test)]
mod table_tests {
    use super::*;

    #[test]
    fn each_kind_of_weapon_practises_its_own_skill() {
        let sword = Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN);
        let wand = Garb::new(Slot::Sword, WAND, WOODEN);
        let axe = Garb::new(Slot::Axe, AXE, WOODEN);
        assert_eq!(sword.practises(), Some(SWORDSMANSHIP));
        assert_eq!(wand.practises(), Some(WANDCRAFT));
        assert_eq!(axe.practises(), None);
    }

    #[test]
    fn a_flask_is_thrown_and_never_reached_for() {
        assert_eq!(burns(item::FIRE_FLASK), Some(8));
        assert_eq!(burns(item::POTION), None);
        assert!(Item::Thing(item::FIRE_FLASK).swallowed().is_some());
        assert!(!mends(&Stack::new(Item::Thing(item::FIRE_FLASK), 1)));
    }

    #[test]
    fn a_rage_draught_sharpens_until_the_next_can_be_drunk() {
        let (points, lasts) = sharpens(item::RAGE_DRAUGHT).expect("sharpens");
        assert_eq!(points, 2);
        assert_eq!(lasts, cooldown(item::RAGE_DRAUGHT));
    }

    #[test]
    fn a_cooked_meal_lingers_and_a_raw_one_does_not() {
        assert!(lingers(item::STEW).is_some());
        assert!(lingers(item::GRILLED_TROUT).is_some());
        assert_eq!(lingers(item::SALMON), None);
    }

    #[test]
    fn a_hauberk_adds_to_whole_health() {
        let kit: Vec<Garb> = [item::CHAIN_MAIL, item::LEATHER_BOOTS]
            .into_iter()
            .filter_map(garb_of)
            .collect();
        assert_eq!(health_worn(&kit), 5);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mage's hat and both halves of its vestment add what their rows say,
    /// eighty mana in all, dyed woad; a scout's leather adds nothing.
    #[test]
    fn a_mage_is_dressed_for_mana() {
        let kit = worn_by(crate::sheet::NpcId::of("goblin-mage"));
        assert_eq!(mana_worn(&kit), 80);
        let woad = CLOTH_DYE_NAMES
            .iter()
            .position(|name| *name == "woad")
            .unwrap() as u8;
        for slot in [Slot::Hat, Slot::Shirt, Slot::Bottoms] {
            let garb = kit.iter().find(|garb| garb.slot == slot).unwrap();
            assert_eq!(garb.hue, woad, "{slot:?}");
        }
        assert_eq!(
            mana_worn(&worn_by(crate::sheet::NpcId::of("goblin-scout"))),
            0
        );
    }
    use crate::yields::FLOWERS;

    #[test]
    fn a_cosmetic_is_worth_nothing_in_a_fight() {
        for key in cosmetics() {
            assert!(
                powerless(get(key)),
                "{} is for show and does more",
                get(key).r#ref
            );
        }
        let mut armed = get(item::SIGIL_OF_THE_BULWARK).clone();
        assert!(!powerless(&armed));
        armed.equipment = None;
        assert!(powerless(&armed));
    }

    #[test]
    fn the_leather_kit_is_drawn_in_leather() {
        for (key, slot) in [
            (item::LEATHER_GLOVES, Slot::Gloves),
            (item::LEATHER_BOOTS, Slot::Shoes),
            (item::LEATHER_PAULDRON, Slot::Shoulders),
        ] {
            let garb = garb_of(key).unwrap_or_else(|| panic!("{key:?} is not drawn"));
            assert_eq!(garb.slot, slot);
            assert!((LEATHER..LEATHER + LEATHER_DYES).contains(&garb.hue));
        }
        assert_eq!(garb_of(item::LEATHER), None, "a material is not worn");
    }

    /// A tool wears by the blows struck with it, as many as its row lasts,
    /// and breaks out of the hand; the clock wears clothes and leaves it be.
    #[test]
    fn a_tool_wears_by_its_blows_and_breaks() {
        let start = WorldTime::from_days(2.0);
        let axe = Garb::new(Slot::Axe, AXE, WOODEN);
        let lasts = axe.wear().life as u32;
        assert_eq!(lasts, 400, "the felling axe row's wear.life");
        let mut hands = Wardrobe::of(vec![axe, Garb::new(Slot::Shirt, 1, 0)]);
        hands.stamp(start);
        let later = WorldTime::from_days(3.0);
        let held = |hands: &Wardrobe, slot| hands.get(slot).unwrap().percent(Where::Worn, later);
        assert_eq!(held(&hands, Slot::Axe), 100);
        assert!(held(&hands, Slot::Shirt) < 100, "a day worn wore nothing");
        for _ in 1..lasts {
            assert!(matches!(hands.strike(Slot::Axe, later), Struck::Wore(_)));
        }
        assert_eq!(held(&hands, Slot::Axe), 1);
        assert!(matches!(hands.strike(Slot::Axe, later), Struck::Broke(_)));
        assert_eq!(hands.get(Slot::Axe), None, "a broken axe still in hand");
        assert_eq!(hands.strike(Slot::Axe, later), Struck::Bare);
        assert_eq!(
            hands.strike(Slot::Shirt, later),
            Struck::Bare,
            "a shirt swung"
        );
    }

    /// A sword wears by the blows it lands and a wand by its casts, each
    /// breaking out of the hand at the last of its life.
    #[test]
    fn a_sword_and_a_wand_wear_by_use_and_break() {
        let now = WorldTime::from_days(4.0);
        for weapon in [
            Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN),
            Garb::new(Slot::Sword, WAND, WOODEN),
        ] {
            let lasts = weapon.wear().life as u32;
            assert!(lasts > 1, "{weapon:?} lasts {lasts}");
            let mut hands = Wardrobe::of(vec![weapon]);
            for _ in 1..lasts {
                assert!(matches!(hands.strike(Slot::Sword, now), Struck::Wore(_)));
            }
            assert!(matches!(hands.strike(Slot::Sword, now), Struck::Broke(_)));
            assert_eq!(hands.get(Slot::Sword), None, "{weapon:?} still in hand");
        }
    }

    /// A garment is worn by the clock at its worn rate while on and its
    /// resting rate in a bag, read from its stamp without ever being ticked,
    /// and keeps what it wore through being taken off and put on again.
    #[test]
    fn a_garment_wears_by_the_clock_at_where_it_is() {
        let shirt = Garb::new(Slot::Shirt, 1, 0);
        let wear = shirt.wear();
        let mut body = Wardrobe::of(vec![shirt]);
        body.stamp(WorldTime::from_days(10.0));
        let half = f64::from(wear.life / wear.worn_per_day / 2.0);
        let midway = WorldTime::from_days(10.0 + half);
        let left = |garb: Garb, at, now| garb.left(at, now);
        assert!((left(body.get(Slot::Shirt).unwrap(), Where::Worn, midway) - 0.5).abs() < 1e-3);
        let mut bag = Pack::<Stack>::default();
        assert!(body.change(Slot::Shirt, &mut bag, None, midway));
        let Some(Stack {
            item: Item::Garb(off),
            ..
        }) = bag.slots.iter().flatten().next().copied()
        else {
            panic!("the shirt went nowhere");
        };
        let a_day_off = WorldTime::from_days(11.0 + half);
        let rested = 0.5 - wear.per_day / wear.life;
        assert!((left(off, Where::Open, a_day_off) - rested).abs() < 1e-3);
        body.put_on(off, a_day_off);
        let through = f64::from(rested * wear.life / wear.worn_per_day);
        let ruined = WorldTime::from_days(11.0 + half + through + 0.01);
        assert!(body.get(Slot::Shirt).unwrap().ruined(Where::Worn, ruined));
        assert!(
            !body
                .get(Slot::Shirt)
                .unwrap()
                .ruined(Where::Worn, a_day_off)
        );
    }

    /// A stamp read back is what was settled into it, to the thousandth.
    #[test]
    fn a_stamp_keeps_what_it_was_given() {
        let mut shirt = Garb::new(Slot::Shirt, 1, 0);
        let now = WorldTime::from_days(1.25);
        shirt.settle(Where::Worn, now);
        let later = WorldTime::from_days(1.75);
        let read = shirt.worn_at(Where::Worn, later);
        shirt.settle(Where::Worn, later);
        assert!((shirt.worn_at(Where::Worn, later) - read).abs() < 1e-3);
        assert_eq!(
            Garb::new(Slot::Shirt, 1, 0).percent(Where::Worn, later),
            100
        );
    }

    /// A made or bought tool is the one held in hand: the same garment the
    /// starting kit holds, known again as its row however worn.
    #[test]
    fn a_tool_row_is_the_tool_held() {
        let pickaxe = key_of("pickaxe").expect("a pickaxe row");
        assert_eq!(
            Item::of(pickaxe),
            Item::Garb(Garb::new(Slot::Pick, PICKAXE, WOODEN))
        );
        let worn = Garb {
            worn: Stamp {
                milli: 200_000,
                since: 90,
            },
            ..Garb::new(Slot::Pick, PICKAXE, WOODEN)
        };
        assert!(Item::Garb(worn).is(pickaxe));
        assert!(!Item::Garb(worn).is(key_of("hoe").expect("a hoe row")));
        assert_eq!(Item::Garb(worn).row(), Some(pickaxe));
        let bound = Garb {
            mark: item::SIGIL_OF_THE_EDGE.0,
            ..worn
        };
        assert!(
            !Item::Garb(bound).is(pickaxe),
            "a stall took enchanted gear"
        );
        assert_eq!(Item::Garb(bound).row(), Some(pickaxe));
        assert_eq!(Item::of(item::LEATHER), Item::Thing(item::LEATHER));
    }

    #[test]
    fn a_squads_and_a_crews_kit_is_drawn_as_its_rows_say() {
        assert_eq!(
            garb_of(item::LEATHER_BELT),
            Some(Garb::new(Slot::Belt, 2, LEATHER))
        );
        assert_eq!(
            garb_of(item::TRAINING_SWORD),
            Some(Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN))
        );
        assert_eq!(
            garb_of(item::ICE_SHARD_WAND),
            Some(Garb::new(Slot::Sword, WAND, WOODEN))
        );
        assert_eq!(
            garb_of(item::GREEN_LINEN_SHIRT),
            Some(Garb::new(Slot::Shirt, 1, 1))
        );
        assert_eq!(
            garb_of(item::PEASANT_TROUSERS),
            Some(Garb::new(Slot::Bottoms, 1, 0))
        );
    }

    /// A trade is dressed in the realm's plain garments, the same rows a
    /// scout or an engineer wears, and every one of them is drawn.
    #[test]
    fn every_trade_wears_its_rows_garments() {
        assert_eq!(
            garb_of(item::HEATHER_WOOL_JACKET),
            Some(Garb::new(Slot::Jacket, 1, 2))
        );
        for (shirt, dye) in [
            (item::ASH_LINEN_SHIRT, "ash"),
            (item::OCHRE_LINEN_SHIRT, "ochre"),
            (item::TEAL_LINEN_SHIRT, "teal"),
        ] {
            let hue = CLOTH_DYE_NAMES
                .iter()
                .position(|name| *name == dye)
                .unwrap() as u8;
            assert_eq!(garb_of(shirt), Some(Garb::new(Slot::Shirt, 1, hue)));
        }
        for trade in [
            "baker",
            "innkeeper",
            "priest",
            "shopkeeper",
            "smith",
            "villager",
        ] {
            let npc = crate::sheet::NpcId::of(trade);
            let worn = worn_by(npc);
            assert!(!worn.is_empty(), "the {trade} wears nothing");
            assert_eq!(
                worn.len(),
                npc.equipped().len(),
                "the {trade} lost a garment"
            );
            assert!(
                worn.iter().any(|garb| garb.slot == Slot::Shirt),
                "the {trade} has no shirt"
            );
        }
    }

    /// An item a creature's row equips that the registry does not hold is
    /// dropped without a word by `worn_by`; this is where it is said.
    #[test]
    fn every_item_a_creature_equips_is_a_row() {
        use prost::Message;
        let npcs = kbve_proto::kbve::npc::v1::NpcRegistry::decode(kbve_registry::NPCDB)
            .expect("the baked creature registry decodes");
        for npc in &npcs.npcs {
            for slug in crate::sheet::NpcId::of(&npc.r#ref).equipped() {
                assert!(
                    key_of(slug).is_some(),
                    "{} equips {slug}, which is no row",
                    npc.r#ref
                );
            }
        }
    }

    #[test]
    fn goggles_are_brass_over_the_eyes() {
        assert_eq!(
            garb_of(item::GOGGLES),
            Some(Garb::new(Slot::Eyes, 1, BRASS))
        );
    }

    #[test]
    fn a_sigil_adds_its_row_to_the_garment_it_is_bound_to() {
        let sword = garb_of(item::IRON_SWORD).expect("a sword is held");
        let edged = Garb {
            mark: item::SIGIL_OF_THE_EDGE.0,
            ..sword
        };
        assert_eq!(edged.attack(), sword.attack() + 2);
        let hat = Garb::new(Slot::Hat, 1, 0);
        let well = Garb {
            mark: item::SIGIL_OF_THE_WELL.0,
            ..hat
        };
        assert_eq!(mana_worn(&[well]), mana_worn(&[hat]) + 15);
        let jacket = Garb::new(Slot::Jacket, 1, 0);
        let ward = Garb {
            mark: item::SIGIL_OF_THE_WARD.0,
            ..jacket
        };
        assert_eq!(ward.armor(), jacket.armor() + 2);
    }

    #[test]
    fn every_sigil_names_a_slot_and_nothing_else_does() {
        assert_eq!(binds_to(item::SIGIL_OF_THE_EDGE), Some(Slot::Sword));
        assert_eq!(binds_to(item::SIGIL_OF_THE_WARD), Some(Slot::Jacket));
        assert_eq!(binds_to(item::SIGIL_OF_THE_WELL), Some(Slot::Hat));
        assert_eq!(binds_to(item::GRIM_SIGIL), None);
        assert_eq!(binds_to(item::IRON_SWORD), None);
    }

    #[test]
    fn a_bound_garment_keeps_its_sigil_off_and_on_the_body() {
        let now = WorldTime::default();
        let bound = Garb {
            mark: item::SIGIL_OF_THE_EDGE.0,
            ..Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN)
        };
        let mut hands = Wardrobe::of(vec![bound]);
        let mut bag = Pack::default();
        assert!(hands.change(Slot::Sword, &mut bag, None, now));
        assert!(hands.get(Slot::Sword).is_none());
        let square = bag
            .slots
            .iter()
            .position(Option::is_some)
            .expect("it came off into the bag");
        assert!(hands.change(Slot::Sword, &mut bag, Some(square), now));
        assert_eq!(
            hands.get(Slot::Sword).map(|garb| garb.mark),
            Some(item::SIGIL_OF_THE_EDGE.0)
        );
    }

    #[test]
    fn scorching_never_wears_a_thing_through() {
        let now = WorldTime::default();
        for mut garb in [
            Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN),
            Garb::new(Slot::Shirt, 1, 0),
        ] {
            let life = garb.left(Where::Open, now);
            garb.scorched(Where::Open, now);
            assert!(garb.left(Where::Open, now) < life, "{garb:?} took no wear");
            for _ in 0..40 {
                garb.scorched(Where::Open, now);
            }
            assert!(!garb.ruined(Where::Open, now), "{garb:?} was destroyed");
        }
    }

    fn runes(spell: Spell, count: u16) -> Stack {
        Stack::new(Item::rune(spell), count)
    }

    #[test]
    fn like_joins_like_and_a_garment_takes_its_own_square() {
        let mut pack = Pack::default();
        pack.take_in(runes(Spell::Heal, 2));
        pack.take_in(runes(Spell::Heal, 3));
        assert_eq!(pack.used(), 1);
        assert_eq!(pack.count(|held| held.item == Item::rune(Spell::Heal)), 5);

        let hoe = Stack::new(Item::Garb(Garb::new(Slot::Pick, HOE, WOODEN)), 1);
        pack.take_in(hoe);
        pack.take_in(hoe);
        assert_eq!(pack.used(), 3);
    }

    #[test]
    fn spending_the_last_one_clears_the_square() {
        let mut pack = Pack::default();
        pack.take_in(runes(Spell::Heal, 1));
        assert!(pack.hand_out(runes(Spell::Heal, 1)));
        assert_eq!(pack.used(), 0);
        assert!(!pack.hand_out(runes(Spell::Heal, 1)));
    }

    #[test]
    fn a_full_bag_loses_what_does_not_fit() {
        let mut pack = Pack::default();
        for _ in 0..BAG_SLOTS {
            assert!(pack.take_in(Stack::new(Item::Thing(DRINKS[0]), 1)));
        }
        assert!(!pack.take_in(Stack::new(Item::Thing(DRINKS[0]), 1)));
    }

    #[test]
    fn a_pass_moves_part_of_a_square_and_leaves_the_rest() {
        let mut from = Pack::default();
        let mut to = Pack::default();
        from.take_in(runes(Spell::Heal, 5));
        assert!(from.pass(0, 2, &mut to));
        assert_eq!(from.count(|held| held.item == Item::rune(Spell::Heal)), 3);
        assert_eq!(to.count(|held| held.item == Item::rune(Spell::Heal)), 2);
        assert!(from.pass(0, 3, &mut to));
        assert_eq!(from.used(), 0, "an emptied square was left holding none");
    }

    #[test]
    fn a_pass_of_more_than_is_there_moves_nothing() {
        let mut from = Pack::default();
        let mut to = Pack::default();
        from.take_in(runes(Spell::Heal, 2));
        assert!(!from.pass(0, 3, &mut to));
        assert!(!from.pass(0, 0, &mut to));
        assert!(!from.pass(1, 1, &mut to));
        assert_eq!(from.count(|held| held.item == Item::rune(Spell::Heal)), 2);
        assert_eq!(to.used(), 0);
    }

    #[test]
    fn a_pass_into_a_full_bag_loses_nothing() {
        let mut from = Pack::default();
        let mut to = Pack::default();
        from.take_in(runes(Spell::Heal, 2));
        for _ in 0..BAG_SLOTS {
            to.take_in(Stack::new(Item::Thing(DRINKS[0]), 1));
        }
        assert!(!from.pass(0, 1, &mut to));
        assert_eq!(from.count(|held| held.item == Item::rune(Spell::Heal)), 2);

        to.slots[0] = Some(runes(Spell::Heal, 1));
        assert!(
            from.pass(0, 1, &mut to),
            "a stackable joins its kind in a full bag"
        );
    }

    fn rubies(count: u16) -> Stack {
        Stack::new(Item::Thing(item::RUBY), count)
    }

    #[test]
    fn a_square_dropped_on_empty_ground_on_its_kind_or_on_something_else() {
        let cap = max_stack(item::RUBY);
        let mut pack = Pack::of(4);
        pack.slots[0] = Some(rubies(5));
        assert!(pack.shift(0, 2, 2), "part of a stack opens an empty square");
        assert_eq!(pack.slots[0], Some(rubies(3)));
        assert_eq!(pack.slots[2], Some(rubies(2)));

        assert!(pack.shift(2, 0, 2), "and joins its kind");
        assert_eq!(pack.slots[0], Some(rubies(5)));
        assert_eq!(pack.slots[2], None);

        pack.slots[1] = Some(rubies(cap));
        assert!(!pack.shift(0, 1, 5), "a full square of its kind takes none");
        assert_eq!(pack.slots[0], Some(rubies(5)));

        pack.slots[1] = Some(rubies(cap - 2));
        let mut shelf = pack.clone();
        let refused = shelf.drop_all_into(0, 5, &mut pack.clone(), 1);
        assert!(!refused, "what is paid for moves whole or not at all");
        assert!(pack.shift(0, 1, 5), "a square of its kind is topped up");
        assert_eq!(pack.slots[1], Some(rubies(cap)));
        assert_eq!(
            pack.slots[0],
            Some(rubies(3)),
            "the rest stays where it was"
        );
        pack.slots[0] = Some(rubies(5));

        let mut bed = Pack::of(2);
        bed.slots[1] = Some(Stack::new(Item::Thing(DRINKS[0]), 1));
        assert!(
            !pack.drop_into(0, 2, &mut bed, 1),
            "part of a stack swaps nothing"
        );
        assert!(pack.drop_into(0, 5, &mut bed, 1), "the whole of one swaps");
        assert_eq!(bed.slots[1], Some(rubies(5)));
        assert_eq!(
            pack.slots[0].map(|held| held.item),
            Some(Item::Thing(DRINKS[0]))
        );
    }

    fn bottles(pack: &mut Pack<Stack>, count: usize) {
        for _ in 0..count {
            pack.take_in(Stack::new(Item::Thing(DRINKS[0]), 1));
        }
    }

    #[test]
    fn a_stack_fills_to_its_cap_then_spills_into_a_new_square() {
        let cap = max_stack(item::RUBY);
        let mut pack = Pack::default();
        assert!(pack.take_in(rubies(cap - 1)));
        assert!(pack.take_in(rubies(3)));
        assert_eq!(pack.slots[0], Some(rubies(cap)));
        assert_eq!(pack.slots[1], Some(rubies(2)));
        assert_eq!(pack.used(), 2);

        assert!(pack.take_in(rubies(2 * cap)));
        assert_eq!(pack.used(), 4, "a heap past one cap opens as many squares");
        assert_eq!(pack.count(|held| held.item == rubies(0).item), 3 * cap + 2);
    }

    #[test]
    fn a_bag_of_capped_stacks_gives_back_what_does_not_fit() {
        let cap = max_stack(item::RUBY);
        let mut pack = Pack::default();
        for slot in &mut pack.slots {
            *slot = Some(rubies(cap));
        }
        assert_eq!(pack.fill(rubies(3)), 3);
        assert!(!pack.fits(&rubies(1)));

        pack.slots[0] = Some(rubies(cap - 2));
        assert_eq!(
            pack.fill(rubies(5)),
            3,
            "what fits goes in, the rest is left"
        );
        assert_eq!(pack.slots[0], Some(rubies(cap)));
    }

    #[test]
    fn a_pass_the_caps_would_overflow_moves_nothing() {
        let cap = max_stack(item::RUBY);
        let mut from = Pack::default();
        let mut to = Pack::default();
        from.take_in(rubies(2));
        to.take_in(rubies(cap - 1));
        bottles(&mut to, BAG_SLOTS - 1);
        assert_eq!(to.used(), BAG_SLOTS);

        assert!(!from.pass(0, 2, &mut to));
        assert_eq!(from.slots[0], Some(rubies(2)));
        assert_eq!(to.slots[0], Some(rubies(cap - 1)));

        assert!(from.pass(0, 1, &mut to));
        assert_eq!(to.slots[0], Some(rubies(cap)));
        assert_eq!(from.slots[0], Some(rubies(1)));
    }

    #[test]
    fn what_does_not_stack_never_shares_a_square() {
        let drink = Stack::new(Item::Thing(DRINKS[0]), 1);
        assert_eq!(drink.max_stack(), 1);
        let mut pack = Pack::default();
        assert!(pack.take_in(drink));
        assert!(pack.take_in(drink));
        assert_eq!(pack.used(), 2);

        let hoe = Stack::new(Item::Garb(Garb::new(Slot::Pick, HOE, WOODEN)), 1);
        assert_eq!(hoe.max_stack(), 1);
        bottles(&mut pack, BAG_SLOTS - 3);
        assert!(pack.fits(&hoe));
        assert!(pack.take_in(hoe));
        assert!(
            !pack.fits(&hoe),
            "a second hoe would share the last one's square"
        );
    }

    #[test]
    fn every_stackable_the_world_names_says_how_high_it_stacks() {
        let runes = SPELLS.map(rune);
        for key in MATERIALS
            .iter()
            .chain(&DRINKS)
            .chain(&FLOWERS)
            .chain(&runes)
        {
            if stacks(*key) {
                assert!(
                    get(*key).max_stack.is_some(),
                    "{} names no max_stack",
                    get(*key).r#ref
                );
            }
        }
        assert!(STARTING_RUNES <= max_stack(runes[0]));
    }

    #[test]
    fn a_garment_taken_off_into_a_full_bag_stays_on() {
        let mut wardrobe = Wardrobe::of(kit_worn(0));
        let mut bag = Pack::default();
        for _ in 0..BAG_SLOTS {
            bag.take_in(Stack::new(Item::Thing(DRINKS[0]), 1));
        }
        assert!(!wardrobe.change(Slot::Sword, &mut bag, None, WorldTime::default()));
        assert!(wardrobe.get(Slot::Sword).is_some());

        bag.slots[0] = None;
        assert!(wardrobe.change(Slot::Sword, &mut bag, None, WorldTime::default()));
        assert!(wardrobe.get(Slot::Sword).is_none());
        assert!(
            matches!(bag.slots[0], Some(Stack { item: Item::Garb(garb), .. }) if garb.slot == Slot::Sword)
        );
        assert!(
            !wardrobe.change(Slot::Wings, &mut bag, None, WorldTime::default()),
            "nothing on"
        );
    }

    fn garb(slot: Slot, pick: u16) -> Stack {
        Stack::new(Item::Garb(Garb::new(slot, pick, WOODEN)), 1)
    }

    /// Whether `square` holds the garment drawn as `slot` and `pick`, however
    /// worn it was settled as it moved.
    fn holds(square: Option<Stack>, slot: Slot, pick: u16) -> bool {
        matches!(square, Some(Stack { item: Item::Garb(garb), .. }) if garb.slot == slot && garb.pick == pick)
    }

    #[test]
    fn a_garment_dragged_off_lands_where_it_is_dropped_or_swaps_with_its_kind() {
        let mut wardrobe = Wardrobe::of(vec![Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN)]);
        let mut bag = Pack::default();
        bag.slots[3] = Some(Stack::new(Item::Thing(DRINKS[0]), 1));
        bag.slots[4] = Some(garb(Slot::Sword, WAND));
        bag.slots[5] = Some(garb(Slot::Hat, 1));

        assert!(
            !wardrobe.change(Slot::Sword, &mut bag, Some(3), WorldTime::default()),
            "onto a drink"
        );
        assert!(
            !wardrobe.change(Slot::Sword, &mut bag, Some(5), WorldTime::default()),
            "onto a hat"
        );
        assert!(!wardrobe.change(Slot::Sword, &mut bag, Some(BAG_SLOTS), WorldTime::default()));
        assert_eq!(
            wardrobe.get(Slot::Sword).map(|on| on.pick),
            Some(WOODEN_SWORD)
        );

        assert!(wardrobe.change(Slot::Sword, &mut bag, Some(4), WorldTime::default()));
        assert_eq!(wardrobe.get(Slot::Sword).map(|on| on.pick), Some(WAND));
        assert!(holds(bag.slots[4], Slot::Sword, WOODEN_SWORD));

        assert!(wardrobe.change(Slot::Sword, &mut bag, Some(9), WorldTime::default()));
        assert!(wardrobe.get(Slot::Sword).is_none());
        assert!(holds(bag.slots[9], Slot::Sword, WAND));
    }

    #[test]
    fn a_garment_dragged_on_fits_its_slot_and_leaves_what_it_replaced_behind() {
        let mut wardrobe = Wardrobe::of(vec![Garb::new(Slot::Hat, 2, WOODEN)]);
        let mut bag = Pack::default();
        bag.slots[0] = Some(garb(Slot::Hat, 1));
        bag.slots[1] = Some(garb(Slot::Shoes, 1));

        assert!(
            !wardrobe.change(Slot::Hat, &mut bag, Some(1), WorldTime::default()),
            "shoes on a head"
        );
        assert!(
            !wardrobe.change(Slot::Eyes, &mut bag, Some(2), WorldTime::default()),
            "nothing either side"
        );
        assert!(wardrobe.change(Slot::Hat, &mut bag, Some(0), WorldTime::default()));
        assert_eq!(wardrobe.get(Slot::Hat).map(|on| on.pick), Some(1));
        assert!(holds(bag.slots[0], Slot::Hat, 2));

        assert!(wardrobe.change(Slot::Shoes, &mut bag, Some(1), WorldTime::default()));
        assert_eq!(wardrobe.get(Slot::Shoes).map(|on| on.pick), Some(1));
        assert_eq!(bag.slots[1], None);
    }

    #[test]
    fn a_whole_line_is_in_hand_reach_of_itself() {
        use crate::line::FORMATION;
        for one in FORMATION {
            for other in FORMATION {
                assert!(in_hand_reach(one, other));
            }
        }
        assert!(!in_hand_reach(Vec2::ZERO, Vec2::new(HAND_REACH + 1.0, 0.0)));
    }

    #[test]
    fn only_the_wand_casts_from_the_hand() {
        assert_eq!(
            Garb::new(Slot::Sword, WAND, WOODEN).casts(),
            Some(Spell::IceShard)
        );
        assert_eq!(Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN).casts(), None);
        assert_eq!(Garb::new(Slot::Pick, WAND, WOODEN).casts(), None);
    }

    #[test]
    fn the_kit_is_lean() {
        let bag = kit_bag();
        for spell in SPELLS {
            assert_eq!(
                bag.count(|held| held.item == Item::rune(spell)),
                STARTING_RUNES
            );
        }
        assert_eq!(
            bag.count(|held| held.item == Item::Thing(DRINKS[0])),
            STARTING_DRINKS
        );
        assert_eq!(bag.used(), 2 + SPELLS.len() + usize::from(STARTING_DRINKS));
        assert_eq!(
            bag.count(|held| matches!(held.item, Item::Garb(garb) if garb.casts().is_some())),
            1,
            "no wand to start with"
        );
        assert!(kit_worn(3).iter().all(|garb| garb.casts().is_none()));
        assert!(kit_worn(3).iter().any(|garb| garb.slot == Slot::Sword));
    }

    /// The slugs these tables held before they held keys, so the switch is
    /// provably the same items.
    #[test]
    fn every_key_the_world_names_is_the_row_it_named_by_slug() {
        let named = |keys: &[ItemKey]| -> Vec<&str> {
            keys.iter().map(|key| get(*key).r#ref.as_str()).collect()
        };
        assert_eq!(
            named(&MATERIALS),
            [
                "stone",
                "log",
                "bark",
                "branches",
                "meat",
                "feather",
                "compost",
                "grubs",
                "mossy-stone",
                "copper-ore",
                "tin-ore",
                "iron-ore",
                "crystal-ore",
                "emerald",
                "sapphire",
                "ruby",
                "diamond",
            ]
        );
        assert_eq!(
            named(&DRINKS),
            [
                "ecto-cooler-drank-type-95",
                "potion",
                "vitality-potion",
                "elixir",
                "antidote",
                "mana-potion",
                "rage-draught",
                "iron-skin-potion",
                "fire-flask"
            ]
        );
        assert_eq!(
            named(&FLOWERS),
            [
                "daisy",
                "buttercup",
                "field-poppy",
                "cornflower",
                "red-clover"
            ]
        );
        assert_eq!(
            named(&SPELLS.map(rune)),
            [
                "holy-shield-rune",
                "venom-bolt-rune",
                "summon-minion-rune",
                "heal-rune"
            ]
        );
        for key in MATERIALS.iter().chain(&DRINKS).chain(&FLOWERS) {
            assert_eq!(key_of(&get(*key).r#ref), Some(*key));
        }
    }

    #[test]
    fn every_rune_casts_its_spell() {
        for spell in SPELLS {
            assert_eq!(
                get(rune(spell))
                    .spell
                    .as_ref()
                    .map(|cast| cast.spell_ref.as_str()),
                Some(spell.slug()),
                "no rune in docs/itemdb casts {}",
                spell.slug()
            );
        }
    }

    #[test]
    fn a_body_drinks_only_when_hurt_and_only_what_drinks() {
        assert!(!wants_a_drink(100, 100));
        assert!(wants_a_drink(30, 100));
        assert!(!wants_a_drink(0, 0));
        let mut pack = Pack::<Stack>::default();
        assert_eq!(first_drink(&pack), None);
        pack.slots[3] = Some(Stack::new(Item::Thing(DRINKS[0]), 1));
        assert_eq!(first_drink(&pack), Some(3));
    }

    #[test]
    fn a_body_nobody_steers_eats_once_it_has_no_drink() {
        let mut pack = Pack::<Stack>::default();
        pack.slots[1] = Some(Stack::new(Item::Thing(item::HERB), 1));
        assert_eq!(first_mend(&pack), None, "a herb is kept for the still");
        pack.slots[2] = Some(Stack::new(Item::Thing(item::MEAT), 1));
        assert_eq!(first_mend(&pack), Some(2));
        assert_eq!(first_drink(&pack), None, "food is not poured");
        pack.slots[3] = Some(Stack::new(Item::Thing(DRINKS[0]), 1));
        assert_eq!(first_mend(&pack), Some(3));
    }

    #[test]
    fn a_body_nobody_steers_passes_over_a_drink_that_does_not_mend() {
        let mut pack = Pack::<Stack>::default();
        pack.slots[1] = Some(Stack::new(Item::Thing(item::ANTIDOTE), 1));
        pack.slots[2] = Some(Stack::new(Item::Thing(item::MANA_POTION), 1));
        assert_eq!(first_drink(&pack), None);
        pack.slots[4] = Some(Stack::new(Item::Thing(item::POTION), 1));
        assert_eq!(first_drink(&pack), Some(4));
    }

    #[test]
    fn every_drink_does_something_and_waits_after() {
        for key in DRINKS {
            let (health, energy) = restores(key);
            let (mana, rage) = rouses(key);
            assert!(
                health + energy + mana + rage > 0
                    || cures(key)
                    || shields(key)
                    || burns(key).is_some(),
                "{} does nothing",
                get(key).r#ref
            );
            assert!(cooldown(key) > 0.0, "{} never cools", get(key).r#ref);
        }
        assert!(cures(item::ANTIDOTE) && !cures(item::POTION));
        assert!(shields(item::IRON_SKIN_POTION) && !shields(item::RAGE_DRAUGHT));
    }

    #[test]
    fn the_drink_is_its_row() {
        let ecto = DRINKS[0];
        assert_eq!(restores(ecto), (20, 10));
        assert!(!stacks(ecto));
        assert_eq!(cooldown(ecto), 60.0);
        assert!(!Stack::new(Item::Thing(DRINKS[0]), 1).stacks());
    }

    #[test]
    fn a_thing_says_what_it_is_by_its_key() {
        assert_eq!(Item::rune(Spell::Heal).spell(), Some(Spell::Heal));
        assert_eq!(Item::Thing(item::LOG).spell(), None);
        assert_eq!(Item::Thing(DRINKS[0]).drink(), Some(DRINKS[0]));
        assert_eq!(Item::rune(Spell::Heal).drink(), None);
        let hoe = Item::Garb(Garb::new(Slot::Pick, HOE, WOODEN));
        assert_eq!((hoe.key(), hoe.spell(), hoe.drink()), (None, None, None));
    }

    /// The bag stacks materials, flowers and runes, and the game's own bag
    /// assumes they do; their rows have to agree.
    #[test]
    fn every_material_flower_and_rune_stacks_by_its_row() {
        for key in MATERIALS.iter().chain(&FLOWERS).chain(&SPELLS.map(rune)) {
            assert!(stacks(*key), "{} does not stack", get(*key).r#ref);
        }
    }

    fn meat(count: u16, now: WorldTime) -> Stack {
        Stack::fresh(Item::Thing(item::MEAT), count, now)
    }

    /// Meat left in a pack has turned by the next day; in a barrel, which
    /// keeps it at half the rate, it lasts two.
    #[test]
    fn meat_turns_in_a_day_in_a_pack_and_two_in_a_barrel() {
        let barrel = Where::inside(item::BARREL);
        assert_eq!(barrel, Where::Kept(0.5));
        let start = WorldTime::from_days(3.0);
        let mut pack = Pack::of(4);
        let mut kept = Pack::of(4);
        pack.take_in(meat(3, start));
        kept.take_in(meat(3, start));
        let day = WorldTime::from_days(3.99);
        assert!(!pack.spoil(Where::Open, day));
        assert_eq!(pack.slots[0].unwrap().percent(Where::Open, day), Some(1));
        let next = WorldTime::from_days(4.0);
        assert!(pack.spoil(Where::Open, next));
        assert!(!kept.spoil(barrel, next));
        let turned = pack.slots[0].unwrap();
        assert_eq!(
            (turned.item, turned.count),
            (Item::Thing(item::ROTTEN_MEAT), 3)
        );
        assert_eq!(turned.worn, Stamp::NEW, "rotten meat rots no further");
        assert!(!kept.spoil(barrel, WorldTime::from_days(4.99)));
        assert!(kept.spoil(barrel, WorldTime::from_days(5.0)));
        assert_eq!(kept.slots[0].unwrap().item, Item::Thing(item::ROTTEN_MEAT));
    }

    /// One stale and three fresh put in one square share a wear weighed by
    /// how many of each, read the same as Worn::merge at any later moment.
    #[test]
    fn a_stale_one_and_three_fresh_share_their_wear() {
        let wear = Wear::of(item::MEAT).unwrap();
        let mut pack = Pack::of(1);
        pack.take_in(meat(1, WorldTime::from_days(0.0)));
        let now = WorldTime::from_days(0.5);
        pack.take_in(meat(3, now));
        let both = pack.slots[0].unwrap();
        assert_eq!(both.count, 4);
        let merged = crate::wear::Worn::new(WorldTime::from_days(0.0)).merge(
            1,
            crate::wear::Worn::new(now),
            3,
            &wear,
            Where::Open,
            now,
        );
        for later in [0.5, 0.6, 0.8] {
            let later = WorldTime::from_days(later);
            let read = both.worn.worn(later).at(&wear, Where::Open, later);
            assert!((read - merged.at(&wear, Where::Open, later)).abs() < 1e-3);
        }
        assert!((both.left(Where::Open, now).unwrap() - 0.875).abs() < 1e-3);
    }

    /// Half a square moved off keeps the age of the whole on both halves.
    #[test]
    fn a_split_keeps_its_stamp_on_both_halves() {
        let mut pack = Pack::of(2);
        let stale = meat(4, WorldTime::from_days(1.0));
        pack.take_in(stale);
        assert!(pack.shift(0, 1, 2));
        assert_eq!(pack.slots[0].unwrap().worn, stale.worn);
        assert_eq!(pack.slots[1].unwrap().worn, stale.worn);
        let mut other = Pack::of(1);
        assert!(pack.pass(0, 1, &mut other));
        assert_eq!(other.slots[0].unwrap().worn, stale.worn);
    }

    /// Stone and coin have no wear block: they keep a new stamp through any
    /// clock and still stack as they always did.
    #[test]
    fn a_thing_that_never_wears_never_changes_and_still_stacks() {
        for key in [item::STONE, item::COIN] {
            let mut pack = Pack::of(1);
            let one = Stack::fresh(Item::Thing(key), 2, WorldTime::from_days(1.0));
            assert_eq!(one.worn, Stamp::NEW);
            pack.take_in(one);
            pack.take_in(Stack::new(Item::Thing(key), 3));
            let far = WorldTime::from_days(400.0);
            assert!(!pack.spoil(Where::Open, far));
            pack.settle(Where::Open, far);
            assert_eq!(pack.slots[0], Some(Stack::new(Item::Thing(key), 5)));
            assert_eq!(pack.slots[0].unwrap().percent(Where::Open, far), None);
        }
    }

    /// Two squares of the same thing at different ages are one kind: more
    /// of it tops either up, however stale.
    #[test]
    fn stacks_of_one_thing_at_different_ages_are_the_same_thing() {
        let stale = meat(1, WorldTime::from_days(1.0));
        let fresh = meat(1, WorldTime::from_days(1.5));
        assert_ne!(stale.worn, fresh.worn);
        assert!(stale.same_thing(&fresh));
        let mut pack = Pack::of(1);
        pack.take_in(stale);
        assert!(pack.take_in(fresh));
        assert_eq!(pack.slots[0].unwrap().count, 2);
    }
}
