//! Thievery: a lock picked, by a short game of timing or a pick steered
//! through its wards, whose every press or nudge the authority plays back to
//! rule on, and a purse lifted, a d20 the authority throws.
//!
//! A client says what the player did and when, never whether it worked. Every
//! number the lock is drawn from is worked out here off the lock, so the
//! client draws the very needle the authority replays. A client that lies
//! about its presses can only claim to have played well, and that claim is
//! held to a human's reaction floor and to the authority's own clock. A lift
//! has nothing to claim: the die is thrown where the client cannot reach it.
//!
//! What ProfessionDB and ItemDB say of an action or a pick is read through
//! [`terms`] and [`PickTier::key`] alone, and a row that has not landed yet
//! asks nothing and pays nothing rather than failing.

use bevy_math::{IVec2, Vec2};
use bevy_skills::Practice;
use kbve_proto::kbve::profession::v1::ProfessionRegistry;
use once_cell::race::OnceBox;
use prost::Message;

use crate::great_doors::{DoorId, doors};
use crate::items::{Heap, ItemKey, Pack};
use crate::noise::hash;
use crate::transport::cart::{CartId, Kind, laid};

/// The profession, by its ProfessionDB ref.
pub const PROFESSION: &str = "thievery";

/// How far a needle travels, end to end. Integers
/// throughout, so a native server and a wasm client replay the same press to
/// the same unit.
pub const SPAN: u32 = 10_000;

/// No press comes sooner than this after the last, nor the first after the
/// game opens: quicker is a script, not a hand.
pub const HUMAN_MS: u16 = 120;

/// The longest a lock is worked, in milliseconds.
pub const LIMIT_MS: u16 = 30_000;

/// How far from a door or a mark a body may stand to work it, in world
/// pixels.
pub const REACH: f32 = 34.0;

/// Levels over an action's requirement past which practice stops helping.
const SURPLUS_MOST: u32 = 20;

/// Where a pin's sweet spot may sit, kept off the needle's turns: a spot by a
/// turn is passed twice in quick succession and would be the easy one.
const SPOT_LOW: u32 = 2_000;
const SPOT_HIGH: u32 = 8_000;

/// The surest a pick ever is to survive a slip, in thousandths.
const LEAST_BREAK: u32 = 25;

/// Faces on the die a lift is thrown on, numbered from one.
pub const D20: u8 = 20;

/// What a lift from stealth has to throw.
pub const HIDDEN_NEEDS: u8 = 15;

/// What a lift in plain sight has to throw: the top face alone.
pub const SEEN_NEEDS: u8 = D20;

/// The face that gets a hand felt, whatever it needed.
pub const FELT: u8 = 1;

/// Levels over a mark's requirement that take one face off what a lift needs.
const LEVELS_A_FACE: u32 = 4;

/// How far a villager sees a lock picked or hears a cry, in tiles.
const SEES_WITHIN: f32 = 8.0;

/// How far a villager sees a body in stealth at a lock, in tiles.
const SEES_HIDDEN_WITHIN: f32 = 3.0;

/// How long a town's watch keeps a thief's name, in seconds of the
/// authority's clock.
pub const WANTED_SECS: f32 = 600.0;

/// How long a body goes between being called out in the street, in seconds.
pub const CALLED_EVERY: f32 = 20.0;

/// How long one player's opening a lock again earns nothing, in seconds: a
/// lock shut behind a thief is not a new lock.
pub const PAYS_AGAIN_SECS: f32 = 1_800.0;

/// The most offences a town's fine counts up to.
const FINED_MOST: u32 = 4;

/// What a villager calls after a thief they recognise.
pub const CALLED_OUT: &str = "say.thief.called_out";

/// What a shop tells a thief its town has named.
pub const NOT_SERVED: &str = "say.thief.not_served";

/// What a witness cries. A face is all they have: the name is the watch's to
/// take, by laying hands on the thief.
pub const CRY: &str = "say.thief.cry";

/// What the watch says over a thief it has caught, with what it gave back
/// to whoever was robbed and the fine it took.
pub fn caught(returned: u64, fined: u64) -> crate::spoken::Line {
    let key = match (returned, fined) {
        (0, 0) => "say.watch.caught",
        (_, 0) => "say.watch.caught_returned",
        (0, _) => "say.watch.caught_fined",
        _ => "say.watch.caught_returned_fined",
    };
    crate::spoken::Line::new(key)
        .with("returned", returned)
        .with("fined", fined)
}

/// What the watch says when a thief has got away from it.
pub const LOST: &str = "say.watch.lost";

/// How long a witness keeps a thief's face, in seconds of the authority's
/// clock: a thief who got away is safe from them only once it has gone.
pub const FACE_SECS: f32 = 300.0;

/// The share of looks on which a witness who sees a face they keep puts a
/// name to it. Not every look: a face in a crowd is not always placed.
pub const KNOWS_AGAIN: f32 = 0.15;

/// How long the watch runs after one thief before it gives up, in seconds.
pub const CHASE_SECS: f32 = 30.0;

/// How far a cry carries to the watch, in tiles.
const CRY_CARRIES: f32 = 16.0;

/// How far from where it set off a chase may take the watch, in tiles.
const CHASE_LEASH: f32 = 20.0;

/// Tiles of start a thief has that weigh as much as one step of stake.
const TILES_A_STAKE: f32 = 6.0;

/// The share of its health under which one of the watch runs after nobody.
const TOO_HURT: f32 = 0.5;

/// The share of daylight under which a chase weighs a step more.
const DARK: f32 = 0.5;

/// What one of the watch weighs, hearing a cry, before running after the
/// thief.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chase {
    /// Whose purse the hand was in, or `None` for a lock picked.
    pub felt: Option<MarkTier>,
    /// How many times its town has named this thief already.
    pub offences: u32,
    /// How far it stands from the thief, in world pixels.
    pub apart: f32,
    /// The share of its health it has left.
    pub health: f32,
    /// The share of daylight, weather counted: see `rule::sight_share`.
    pub sight: f32,
}

impl Chase {
    /// Whether the thief is worth running after: what was taken and who took
    /// it against the start they have, the dark and the watch's own wounds.
    /// A purse on the square is not worth a long run; a merchant's till or a
    /// door forced is; a thief the town already knows always is, within
    /// earshot.
    pub fn worth_it(&self) -> bool {
        let tile = crate::TILE_SIZE as f32;
        if self.apart > CRY_CARRIES * tile || self.health < TOO_HURT {
            return false;
        }
        let stake = match self.felt {
            Some(MarkTier::Commoner) => 1.0,
            Some(MarkTier::Merchant) | None => 2.0,
            Some(MarkTier::Noble) => 3.0,
        } + self.offences.min(FINED_MOST) as f32;
        let cost = self.apart / tile / TILES_A_STAKE + if self.sight < DARK { 1.0 } else { 0.0 };
        stake > cost
    }
}

/// How far from where it set off a chase may take the watch, in world
/// pixels, before it turns back.
pub fn chase_leash() -> f32 {
    CHASE_LEASH * crate::TILE_SIZE as f32
}

const LOCK_SALT: i32 = 6151;
const PIN_SALT: i32 = 3967;
const MECHANISM_SALT: i32 = 7253;
const MAZE_SALT: i32 = 4421;
const CART_SALT: i32 = 8233;
const SHOP_SALT: i32 = 9157;
const VESSEL_SALT: i32 = 6271;

/// The most nudges a maze is worked with, bumps and all.
pub const MAZE_NUDGES: usize = 400;

/// What ProfessionDB asks of an action and pays for it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Terms {
    /// The level it asks, and what standing past it comes to.
    pub practice: Practice,
    /// The experience it pays when it comes off, before any fade.
    pub xp: u32,
    /// The weakest lockpick among its tools, where it names one.
    pub pick: Option<PickTier>,
    /// How long it takes, in milliseconds.
    pub duration_ms: u32,
}

/// The `thievery` row's terms for `action`, or none asked and nothing paid
/// while the row is missing.
pub fn terms(action: &str) -> Terms {
    static ROWS: OnceBox<Vec<(String, Terms)>> = OnceBox::new();
    ROWS.get_or_init(|| {
        let registry = ProfessionRegistry::decode(kbve_registry::PROFESSIONDB)
            .expect("the baked professiondb decodes");
        Box::new(
            registry
                .professions
                .into_iter()
                .filter(|profession| profession.r#ref == PROFESSION)
                .flat_map(|profession| profession.actions)
                .map(|action| {
                    let terms = Terms {
                        practice: crate::craft::practice_of(&action),
                        xp: action.xp_reward,
                        pick: action
                            .tool_refs
                            .iter()
                            .filter_map(|tool| PickTier::named(tool))
                            .min(),
                        duration_ms: action.duration_ms.unwrap_or(0),
                    };
                    (action.r#ref, terms)
                })
                .collect(),
        )
    })
    .iter()
    .find(|(name, _)| name == action)
    .map_or_else(Terms::default, |(_, terms)| *terms)
}

impl Terms {
    /// What a hand of `level` learns by it, by the rule every action fades by.
    pub fn xp_at(&self, level: u32) -> u32 {
        self.practice.xp(self.xp, level)
    }
}

fn surplus(level: u32, required: u32) -> u32 {
    level.saturating_sub(required).min(SURPLUS_MOST)
}

/// How well a lock is made.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LockTier {
    /// A latch with a keyhole.
    Simple,
    /// A strongroom's.
    Sturdy,
    /// A locksmith's best.
    Masterwork,
}

impl LockTier {
    /// Every tier, weakest first.
    pub const ALL: [LockTier; 3] = [LockTier::Simple, LockTier::Sturdy, LockTier::Masterwork];

    /// Its ProfessionDB action.
    pub const fn action(self) -> &'static str {
        match self {
            LockTier::Simple => "pick-lock-simple",
            LockTier::Sturdy => "pick-lock-sturdy",
            LockTier::Masterwork => "pick-lock-masterwork",
        }
    }

    /// The weakest pick that works it: what its row names, or one of its
    /// own tier while the row is missing. A better pick works it too.
    pub fn least_pick(self) -> PickTier {
        terms(self.action()).pick.unwrap_or(match self {
            LockTier::Simple => PickTier::Crude,
            LockTier::Sturdy => PickTier::Iron,
            LockTier::Masterwork => PickTier::Steel,
        })
    }

    /// Pins to set, one press each.
    pub const fn pins(self) -> u8 {
        match self {
            LockTier::Simple => 3,
            LockTier::Sturdy => 4,
            LockTier::Masterwork => 5,
        }
    }

    /// Milliseconds the needle takes across and back.
    pub const fn sweep_ms(self) -> u32 {
        match self {
            LockTier::Simple => 2_400,
            LockTier::Sturdy => 2_000,
            LockTier::Masterwork => 1_600,
        }
    }

    const fn give(self) -> u32 {
        match self {
            LockTier::Simple => 700,
            LockTier::Sturdy => 500,
            LockTier::Masterwork => 350,
        }
    }

    const fn brittleness(self) -> u32 {
        match self {
            LockTier::Simple => 200,
            LockTier::Sturdy => 350,
            LockTier::Masterwork => 500,
        }
    }

    /// The lock on `door`.
    ///
    /// A stand-in until a door carries its own lock: a great door is a
    /// locksmith's best, and a house's is rolled off where it hangs, so both
    /// ends agree without being told.
    pub fn of(door: DoorId) -> LockTier {
        match door {
            DoorId::Great(_) => LockTier::Masterwork,
            DoorId::House(_) => match lock_seed(door) % 10 {
                0..=5 => LockTier::Simple,
                6..=8 => LockTier::Sturdy,
                _ => LockTier::Masterwork,
            },
        }
    }
}

/// What a lockpick is made of.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PickTier {
    /// Bent wire.
    Crude,
    /// Forged.
    Iron,
    /// Tempered.
    Steel,
}

impl PickTier {
    /// Every tier, weakest first.
    pub const ALL: [PickTier; 3] = [PickTier::Crude, PickTier::Iron, PickTier::Steel];

    /// Its ItemDB ref.
    pub const fn item(self) -> &'static str {
        match self {
            PickTier::Crude => "crude-lockpick",
            PickTier::Iron => "iron-lockpick",
            PickTier::Steel => "steel-lockpick",
        }
    }

    /// The pick whose ItemDB ref is `item`.
    pub fn named(item: &str) -> Option<PickTier> {
        PickTier::ALL.into_iter().find(|pick| pick.item() == item)
    }

    /// Its ItemDB key, once the row is there.
    pub fn key(self) -> Option<ItemKey> {
        crate::items::key_of(self.item())
    }

    /// The pick `key` is, where it is one.
    pub fn of(key: ItemKey) -> Option<PickTier> {
        PickTier::ALL
            .into_iter()
            .find(|pick| pick.key() == Some(key))
    }

    /// The best pick in `bag`, reading each square's key by `key`: the one a
    /// body works a lock with.
    pub fn best<S: Heap>(bag: &Pack<S>, key: impl Fn(&S) -> Option<ItemKey>) -> Option<PickTier> {
        bag.slots
            .iter()
            .flatten()
            .filter(|held| held.count() > 0)
            .filter_map(|held| key(held).and_then(PickTier::of))
            .max()
    }

    const fn widening(self) -> u32 {
        match self {
            PickTier::Crude => 0,
            PickTier::Iron => 120,
            PickTier::Steel => 240,
        }
    }

    /// Milliseconds more it holds out in a maze.
    const fn patience(self) -> u32 {
        match self {
            PickTier::Crude => 0,
            PickTier::Iron => 2_000,
            PickTier::Steel => 4_000,
        }
    }

    const fn toughness(self) -> u32 {
        match self {
            PickTier::Crude => 0,
            PickTier::Iron => 100,
            PickTier::Steel => 200,
        }
    }

    /// In thousandths, the chance a slip on `lock` snaps it. Here rather than in
    /// a row because no row has a field for it yet.
    pub fn break_chance(self, lock: LockTier) -> u32 {
        lock.brittleness()
            .saturating_sub(self.toughness())
            .max(LEAST_BREAK)
    }
}

/// Who a purse is lifted from.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MarkTier {
    /// Anybody on the square.
    Commoner,
    /// Somebody with a trade and a till.
    Merchant,
    /// Somebody with a retinue.
    Noble,
}

impl MarkTier {
    /// Every tier, easiest first.
    pub const ALL: [MarkTier; 3] = [MarkTier::Commoner, MarkTier::Merchant, MarkTier::Noble];

    /// Its ProfessionDB action.
    pub const fn action(self) -> &'static str {
        match self {
            MarkTier::Commoner => "pickpocket-commoner",
            MarkTier::Merchant => "pickpocket-merchant",
            MarkTier::Noble => "pickpocket-noble",
        }
    }

    /// Who `villager` is to a thief, by their row: a `mark-noble` tag, a
    /// trade with something to sell, or anybody else.
    pub fn of(npc: crate::sheet::NpcId) -> MarkTier {
        if crate::villagers::is_noble(npc) {
            MarkTier::Noble
        } else if crate::villagers::sells(npc) {
            MarkTier::Merchant
        } else {
            MarkTier::Commoner
        }
    }

    const fn fined_by(self) -> u64 {
        match self {
            MarkTier::Commoner => 1,
            MarkTier::Merchant => 3,
            MarkTier::Noble => 8,
        }
    }
}

/// Why the authority would not play an attempt back at all. Nothing in the
/// world changes for one.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// There is no lockpick in the bag.
    NoPick,
    /// The best pick in the bag is too weak for the lock: the one it takes.
    WeakPick(PickTier),
    /// Thievery is not yet high enough: the level asked.
    Unskilled(u32),
    /// Nothing to work is in reach.
    OutOfReach,
    /// Presses faster than a hand, out of order, or past the limit.
    Inhuman,
    /// An attempt claimed more time than has passed since the last.
    TooSoon,
    /// The mark felt a hand lately and is minding their purse.
    Wary,
    /// The door is not locked, or the cart is nobody else's: there is
    /// nothing to pick.
    Unlocked,
}

/// How a lock attempt went.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    /// Every pin set.
    Opened,
    /// A press missed its pin, or a pick tangled or outstayed a maze, after
    /// `set`; the pick may have gone with it.
    Slipped {
        /// Pins set, or cells threaded, before the slip.
        set: u8,
        /// Whether the pick snapped.
        broke: bool,
    },
    /// The player stopped after `set`, with no harm done.
    Left {
        /// Pins set, or cells threaded.
        set: u8,
    },
}

/// How a lift went.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifted {
    /// Out with the purse.
    Took,
    /// Out empty-handed, unfelt.
    Fumbled,
    /// The mark felt the hand.
    Noticed,
}

/// A lift's throw: the face up, and the least face that would have done.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roll {
    /// One to [`D20`].
    pub rolled: u8,
    /// [`HIDDEN_NEEDS`] or [`SEEN_NEEDS`], less what practice takes off.
    pub needed: u8,
}

/// What the authority made of an attempt.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// A lock, and the pick it was worked with.
    Lock(LockTier, PickTier, Picked),
    /// A purse, whose, and the throw it came down to.
    Purse(MarkTier, Roll, Lifted),
    /// Not played back.
    Refused(Refusal),
}

/// Where `door` is nearest to `at`, in world pixels; `None` for a great door
/// the world has no row for.
pub fn door_apart(door: DoorId, at: Vec2) -> Option<f32> {
    let (low, high) = match door {
        DoorId::Great(index) => doors().get(usize::from(index))?.bounds(),
        DoorId::House(hung) => hung.bounds(),
    };
    Some((low - at).max(at - high).max(Vec2::ZERO).length())
}

/// What a lock's pins are rolled off: the door it is hung in, so every end
/// finds the same pins in the same lock and a player can learn one.
pub fn lock_seed(door: DoorId) -> u32 {
    match door {
        DoorId::Great(index) => hash(IVec2::new(i32::from(index), LOCK_SALT)),
        DoorId::House(hung) => {
            let edge = i32::from(hung.storey) * 2 + i32::from(hung.along_x);
            hash(hung.tile + IVec2::new(edge * LOCK_SALT, LOCK_SALT))
        }
    }
}

/// A back-and-forth across [`SPAN`] taking `period` milliseconds, `at`
/// milliseconds in.
fn triangle(at: u32, period: u32) -> u32 {
    let period = period.max(2);
    let phase = u64::from(at % period);
    let half = u64::from(period / 2);
    let up = match phase < half {
        true => phase,
        false => u64::from(period) - phase,
    };
    (up * u64::from(SPAN) / half).min(u64::from(SPAN)) as u32
}

/// Where the needle stands in a `tier` lock, `at` milliseconds in.
pub fn needle(tier: LockTier, at: u32) -> u32 {
    triangle(at, tier.sweep_ms())
}

/// Where pin `pin` of the lock rolled from `seed` gives.
pub fn spot(seed: u32, pin: u8) -> u32 {
    let roll = hash(IVec2::new(seed as i32, PIN_SALT + i32::from(pin)));
    SPOT_LOW + roll % (SPOT_HIGH - SPOT_LOW + 1)
}

/// How far either side of a spot the needle still sets a pin, for a hand of
/// thievery `level` with `pick` on a `tier` lock.
pub fn give(tier: LockTier, pick: PickTier, level: u32) -> u32 {
    let practised = surplus(level, terms(tier.action()).practice.required);
    tier.give() + pick.widening() + practised * 15
}

fn human(presses: impl IntoIterator<Item = u16>) -> bool {
    let mut last: Option<u16> = None;
    for at in presses {
        let floor = last.map_or(HUMAN_MS, |last| last.saturating_add(HUMAN_MS));
        if at < floor || at > LIMIT_MS || last.is_some_and(|last| at <= last) {
            return false;
        }
        last = Some(at);
    }
    true
}

/// How many pins `presses` have set so far, and whether the last of them
/// missed: what the client draws as the player plays, by the rule
/// [`pick_lock`] rules by.
pub fn pins_set(
    tier: LockTier,
    seed: u32,
    pick: PickTier,
    level: u32,
    presses: &[u16],
) -> (u8, bool) {
    let give = give(tier, pick, level);
    let mut set = 0;
    for &at in presses.iter().take(usize::from(tier.pins())) {
        if needle(tier, u32::from(at)).abs_diff(spot(seed, set)) > give {
            return (set, true);
        }
        set += 1;
    }
    (set, false)
}

/// The authority's ruling on a lock: `presses` are milliseconds since the
/// game opened, one a pin, played back against the lock rolled from `seed`.
/// `roll` is the authority's own dice, asked only when a pick slips.
pub fn pick_lock(
    tier: LockTier,
    seed: u32,
    pick: Option<PickTier>,
    level: u32,
    presses: &[u16],
    roll: u32,
) -> Result<Picked, Refusal> {
    let pick = fit(tier, pick, level)?;
    if presses.len() > usize::from(tier.pins()) || !human(presses.iter().copied()) {
        return Err(Refusal::Inhuman);
    }
    Ok(match pins_set(tier, seed, pick, level, presses) {
        (set, true) => Picked::Slipped {
            set,
            broke: roll % 1_000 < pick.break_chance(tier),
        },
        (set, false) if set == tier.pins() => Picked::Opened,
        (set, false) => Picked::Left { set },
    })
}

/// The pick a body works a `tier` lock with, if it may work it at all.
fn fit(tier: LockTier, pick: Option<PickTier>, level: u32) -> Result<PickTier, Refusal> {
    let pick = pick.ok_or(Refusal::NoPick)?;
    if pick < tier.least_pick() {
        return Err(Refusal::WeakPick(tier.least_pick()));
    }
    let needs = terms(tier.action()).practice.required;
    if level < needs {
        return Err(Refusal::Unskilled(needs));
    }
    Ok(pick)
}

/// Which game a lock is worked by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mechanism {
    /// A needle swept across the keyway, pressed on at each pin's spot.
    Tumbler,
    /// A pick steered through the lock's wards to the shear line.
    Maze,
}

impl Mechanism {
    /// The mechanism in `door`'s lock: a stand-in rolled off where it hangs
    /// until a lock has a row of its own, so every end agrees untold.
    pub fn of(door: DoorId) -> Mechanism {
        Mechanism::rolled(lock_seed(door))
    }

    fn rolled(seed: u32) -> Mechanism {
        match hash(IVec2::new(seed as i32, MECHANISM_SALT)) % 2 {
            0 => Mechanism::Tumbler,
            _ => Mechanism::Maze,
        }
    }
}

/// What a lock is fitted to: a door, or a cart's bed.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lock {
    /// A door's, as it hangs.
    Door(DoorId),
    /// A cart's, on the lid of its bed.
    Cart(CartId),
    /// A shop's, on what it keeps: by its house's south-west inside tile.
    Shop(IVec2),
    /// A barrel's, or another laid piece's that holds things.
    Vessel(crate::vessel::Vessel),
}

impl Lock {
    /// How well it is made: a hand cart's is a latch, a wagon's a
    /// strongbox's.
    pub fn tier(self) -> LockTier {
        match self {
            Lock::Door(door) => LockTier::of(door),
            Lock::Cart(cart) => match laid().get(usize::from(cart.0)).map(|laid| laid.kind) {
                Some(Kind::Wagon) => LockTier::Sturdy,
                _ => LockTier::Simple,
            },
            Lock::Shop(_) => LockTier::Sturdy,
            Lock::Vessel(_) => LockTier::Simple,
        }
    }

    /// What its pins are rolled off.
    pub fn seed(self) -> u32 {
        match self {
            Lock::Door(door) => lock_seed(door),
            Lock::Cart(cart) => hash(IVec2::new(i32::from(cart.0), CART_SALT)),
            Lock::Shop(house) => hash(house + IVec2::new(SHOP_SALT, -SHOP_SALT)),
            Lock::Vessel(vessel) => hash(
                vessel.tile + IVec2::new(VESSEL_SALT, i32::from(vessel.storey.0) - VESSEL_SALT),
            ),
        }
    }

    /// Which game it is worked by.
    pub fn mechanism(self) -> Mechanism {
        match self {
            Lock::Door(door) => Mechanism::of(door),
            Lock::Cart(_) | Lock::Shop(_) | Lock::Vessel(_) => Mechanism::rolled(self.seed()),
        }
    }
}

/// What a client did at a lock, by its mechanism.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Worked {
    /// A [`Mechanism::Tumbler`]: milliseconds since the game opened, one a
    /// pin, in order.
    Pressed(Vec<u16>),
    /// A [`Mechanism::Maze`]: every nudge given, and when the hand came off
    /// it, in milliseconds since the game opened.
    Threaded {
        /// In the order given, bumps and all.
        nudges: Vec<Nudge>,
        /// When the hand came off.
        ended: u16,
    },
}

impl Worked {
    /// How long it claims to have taken, in seconds: the authority holds a
    /// body's attempts to at least this much of its own clock apart.
    pub fn claimed_secs(&self) -> f32 {
        match self {
            Worked::Pressed(presses) => claimed_secs(presses.iter().copied()),
            Worked::Threaded { ended, .. } => f32::from(*ended) / 1_000.0,
        }
    }
}

/// The authority's ruling on `worked` at a `tier` lock of `mechanism`,
/// rolled from `seed`. A game that is not the lock's own is refused, as
/// nothing a hand did would make it.
pub fn work_lock(
    mechanism: Mechanism,
    tier: LockTier,
    seed: u32,
    pick: Option<PickTier>,
    level: u32,
    worked: &Worked,
    roll: u32,
) -> Result<Picked, Refusal> {
    match (mechanism, worked) {
        (Mechanism::Tumbler, Worked::Pressed(presses)) => {
            pick_lock(tier, seed, pick, level, presses, roll)
        }
        (Mechanism::Maze, Worked::Threaded { nudges, ended }) => {
            pick_maze(tier, seed, pick, level, nudges, *ended)
        }
        _ => Err(Refusal::Inhuman),
    }
}

/// One way a pick is nudged, a cell at a time.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    /// A row up the board.
    Up,
    /// A row down.
    Down,
    /// Back toward the keyhole.
    Left,
    /// On toward the shear line.
    Right,
}

impl Step {
    /// Rows count down the board, as it is drawn.
    pub const fn delta(self) -> IVec2 {
        match self {
            Step::Up => IVec2::new(0, -1),
            Step::Down => IVec2::new(0, 1),
            Step::Left => IVec2::new(-1, 0),
            Step::Right => IVec2::new(1, 0),
        }
    }
}

/// A step, and when it was given in milliseconds since the game opened.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nudge {
    /// Milliseconds since the game opened.
    pub at: u16,
    /// Which way.
    pub step: Step,
}

/// A lock's wards: a board of cells, some blocked, entered at the left edge
/// and left through the right onto the shear line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Maze {
    /// Columns.
    pub width: i32,
    /// Rows.
    pub height: i32,
    /// The row the pick enters on, in the first column.
    pub entry: i32,
    /// The row the shear line lies past, beyond the last column.
    pub exit: i32,
    blocked: Vec<bool>,
}

impl Maze {
    /// The wards in a `tier` lock rolled from `seed`, always with a way
    /// through.
    pub fn of(tier: LockTier, seed: u32) -> Maze {
        let (width, height, crowded) = match tier {
            LockTier::Simple => (7, 5, 22),
            LockTier::Sturdy => (9, 7, 28),
            LockTier::Masterwork => (11, 9, 32),
        };
        let roll = |salt: i32, at: i32| hash(IVec2::new(seed as i32 ^ salt, at));
        let entry = (roll(MAZE_SALT, -1) % height as u32) as i32;
        let exit = (roll(MAZE_SALT, -2) % height as u32) as i32;
        let mut maze = Maze {
            width,
            height,
            entry,
            exit,
            blocked: vec![false; (width * height) as usize],
        };
        for attempt in 0..64 {
            for (index, cell) in maze.blocked.iter_mut().enumerate() {
                *cell = roll(MAZE_SALT + attempt, index as i32) % 100 < crowded;
            }
            let (start, last) = (maze.start(), maze.out() - IVec2::X);
            let ends = [maze.index(start), maze.index(last)];
            for end in ends {
                maze.blocked[end] = false;
            }
            if maze.through(start, last) {
                return maze;
            }
        }
        maze.blocked.fill(false);
        maze
    }

    /// Where the pick goes in.
    pub fn start(&self) -> IVec2 {
        IVec2::new(0, self.entry)
    }

    /// The shear line: the cell past the right edge that opens the lock.
    pub fn out(&self) -> IVec2 {
        IVec2::new(self.width, self.exit)
    }

    /// Whether `at` is a ward or off the board; the shear line is neither.
    pub fn blocked(&self, at: IVec2) -> bool {
        if at == self.out() {
            return false;
        }
        let inside = at.x >= 0 && at.y >= 0 && at.x < self.width && at.y < self.height;
        !inside || self.blocked[self.index(at)]
    }

    fn index(&self, at: IVec2) -> usize {
        (at.y * self.width + at.x) as usize
    }

    fn through(&self, from: IVec2, to: IVec2) -> bool {
        let mut seen = vec![false; self.blocked.len()];
        let mut open = vec![from];
        seen[self.index(from)] = true;
        while let Some(at) = open.pop() {
            if at == to {
                return true;
            }
            for step in [Step::Up, Step::Down, Step::Left, Step::Right] {
                let next = at + step.delta();
                if !self.blocked(next) && next != self.out() && !seen[self.index(next)] {
                    seen[self.index(next)] = true;
                    open.push(next);
                }
            }
        }
        false
    }
}

/// Where a pick's run through a maze stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Threading {
    /// Still in the wards.
    Going,
    /// Onto the shear line: the lock gives.
    Through,
    /// Nudged into its own length: the pick snaps.
    Tangled,
}

/// The cells a pick lies along after `steps`, its tip last, and how it
/// stands: what the client draws as the player plays, by the rule
/// [`pick_maze`] rules by. A ward or the edge stops a step without harm, and
/// a pick never doubles straight back on itself; any other cell it already
/// lies along tangles it.
pub fn thread(maze: &Maze, steps: impl IntoIterator<Item = Step>) -> (Vec<IVec2>, Threading) {
    let mut trail = vec![maze.start()];
    for step in steps {
        let next = trail[trail.len() - 1] + step.delta();
        if next == maze.out() {
            return (trail, Threading::Through);
        }
        if maze.blocked(next) || (trail.len() >= 2 && next == trail[trail.len() - 2]) {
            continue;
        }
        if trail.contains(&next) {
            return (trail, Threading::Tangled);
        }
        trail.push(next);
    }
    (trail, Threading::Going)
}

/// Milliseconds a pick may spend in a `tier` maze before it gives, for a
/// hand of thievery `level` with `pick`.
pub fn maze_ms(tier: LockTier, pick: PickTier, level: u32) -> u16 {
    let base = match tier {
        LockTier::Simple => 15_000,
        LockTier::Sturdy => 13_000,
        LockTier::Masterwork => 11_000,
    };
    let practised = surplus(level, terms(tier.action()).practice.required);
    (base + pick.patience() + practised * 250).min(u32::from(LIMIT_MS)) as u16
}

/// The authority's ruling on a maze: `nudges` played back against the wards
/// rolled from `seed`, and `ended` when the hand came off the pick. A pick
/// tangled or held in past its time snaps; one taken out in time is whole.
pub fn pick_maze(
    tier: LockTier,
    seed: u32,
    pick: Option<PickTier>,
    level: u32,
    nudges: &[Nudge],
    ended: u16,
) -> Result<Picked, Refusal> {
    let pick = fit(tier, pick, level)?;
    let last = nudges.last().map_or(0, |nudge| nudge.at);
    if nudges.len() > MAZE_NUDGES
        || !human(nudges.iter().map(|nudge| nudge.at))
        || ended < last
        || ended > LIMIT_MS
    {
        return Err(Refusal::Inhuman);
    }
    let limit = maze_ms(tier, pick, level);
    let steps = nudges
        .iter()
        .take_while(|nudge| nudge.at <= limit)
        .map(|nudge| nudge.step);
    let (trail, threading) = thread(&Maze::of(tier, seed), steps);
    let set = (trail.len() - 1).min(usize::from(u8::MAX)) as u8;
    Ok(match threading {
        Threading::Through => Picked::Opened,
        Threading::Tangled => Picked::Slipped { set, broke: true },
        Threading::Going if ended >= limit => Picked::Slipped { set, broke: true },
        Threading::Going => Picked::Left { set },
    })
}

/// A body in stealth: drawn as a ghost, and held to
/// [`crate::sheet::SNEAK_SPEED`] by the walk rule both ends run. Replicated, so
/// every client draws it and the owner predicts the pace.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sneaking;

/// A player named by a town's watch: the town whose name runs longest, and
/// the whole minutes left on it. Replicated, so its owner is shown it.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wanted {
    /// Who, by the wire's player id: every client is sent every mark.
    pub player: u64,
    /// The town whose watch names them.
    pub town: crate::estate::Town,
    /// Whole minutes until the name lapses, counted up.
    pub minutes: u16,
}

impl Wanted {
    /// `player` named by `town` with `left` seconds to run, counted up to
    /// the minute.
    pub fn for_secs(player: u64, town: crate::estate::Town, left: f32) -> Self {
        Wanted {
            player,
            town,
            minutes: (left / 60.0).ceil().clamp(1.0, f32::from(u16::MAX)) as u16,
        }
    }
}

/// A mark who felt a hand in their purse and minds it for [`WARY_SECS`]:
/// nobody's hand is offered it meanwhile. Replicated, so a client offers no
/// lift the authority would refuse.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wary;

/// How long a mark stays [`Wary`], in seconds of the authority's clock.
pub const WARY_SECS: f32 = 90.0;

/// A face of the [`D20`] off a hash.
pub fn d20(hashed: u32) -> u8 {
    (hashed % u32::from(D20)) as u8 + 1
}

/// The least face a lift from a `tier` mark needs of a hand of thievery
/// `level`, hidden or in plain sight.
pub fn needed(tier: MarkTier, level: u32, hidden: bool) -> u8 {
    let base = if hidden { HIDDEN_NEEDS } else { SEEN_NEEDS };
    let practised = surplus(level, terms(tier.action()).practice.required) / LEVELS_A_FACE;
    base.saturating_sub(practised as u8)
}

/// The authority's ruling on a lift from a `tier` mark by a hand of thievery
/// `level`, `hidden` or not, that threw `rolled`.
pub fn lift_purse(
    tier: MarkTier,
    level: u32,
    hidden: bool,
    rolled: u8,
) -> Result<(Roll, Lifted), Refusal> {
    let needs = terms(tier.action()).practice.required;
    if level < needs {
        return Err(Refusal::Unskilled(needs));
    }
    let roll = Roll {
        rolled,
        needed: needed(tier, level, hidden),
    };
    let lifted = match rolled {
        FELT => Lifted::Noticed,
        rolled if rolled >= roll.needed => Lifted::Took,
        _ => Lifted::Fumbled,
    };
    Ok((roll, lifted))
}

/// The copper of what a lifted purse yields, taken out of `items`: the coin
/// a row names is the most a hand comes away with, and it comes out of the
/// mark's household, which never gives more than it `held`.
pub fn coins_lifted(items: &mut Vec<crate::yields::Item>, held: u64) -> u64 {
    let coin = crate::items::item::COIN;
    let named: u64 = items
        .iter()
        .filter(|(key, _)| *key == coin)
        .map(|(_, count)| u64::from(*count))
        .sum();
    items.retain(|(key, _)| *key != coin);
    named.min(held)
}

/// What a shop's picked lock gives up of the `held` copper in its till.
pub fn till_share(held: u64) -> u64 {
    held / 2
}

/// How far from a lock a villager sees it worked by a body `hidden` or not,
/// in world pixels.
pub fn seen_within(hidden: bool) -> f32 {
    let tiles = if hidden {
        SEES_HIDDEN_WITHIN
    } else {
        SEES_WITHIN
    };
    tiles * crate::TILE_SIZE as f32
}

/// The copper a watch takes for a hand felt in a `tier` mark's purse, the
/// `offences`th time its town has named the thief: the town charter row's
/// `fine-<n>`.
pub fn fine(tier: MarkTier, offences: u32) -> u64 {
    crate::treasury::rate("fine-") * tier.fined_by() * u64::from(offences.clamp(1, FINED_MOST))
}

/// How long an attempt claims to have taken, in seconds: the authority holds
/// a body's attempts to at least this much of its own clock apart.
pub fn claimed_secs(presses: impl IntoIterator<Item = u16>) -> f32 {
    f32::from(presses.into_iter().max().unwrap_or(0)) / 1_000.0
}

#[cfg(feature = "bevy")]
pub use ecs::*;

#[cfg(feature = "bevy")]
mod ecs {
    use bevy_app::{App, Plugin};
    use bevy_ecs::prelude::*;

    use crate::great_doors::DoorId;

    /// A lock the authority ruled picked. The door system's to act on: what
    /// opening a picked lock means is the door's business, not the thief's.
    #[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
    pub struct LockPicked {
        /// The door.
        pub door: DoorId,
        /// The body that picked it.
        pub by: Entity,
    }

    /// A mark that caught a hand in their purse, or a villager who saw a lock
    /// picked, for whatever answers that.
    #[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Noticed {
        /// The body whose hand it was.
        pub thief: Entity,
        /// The body that noticed.
        pub mark: Entity,
        /// Who the hand was felt on, where it was a purse and not a lock.
        pub felt: Option<super::MarkTier>,
    }

    /// The messages the authority rules into.
    pub struct ThieveryPlugin;

    impl Plugin for ThieveryPlugin {
        fn build(&self, app: &mut App) {
            app.add_message::<LockPicked>().add_message::<Noticed>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::great_doors::Hung;

    #[test]
    fn a_lifted_purse_takes_the_households_coin_and_no_more() {
        let coin = crate::items::item::COIN;
        let cheese = crate::items::item::CHEESE;
        let mut items = vec![(coin, 10), (cheese, 1)];
        assert_eq!(coins_lifted(&mut items, 4), 4);
        assert_eq!(items, vec![(cheese, 1)]);
        let mut rich = vec![(coin, 10)];
        assert_eq!(coins_lifted(&mut rich, 500), 10);
        let mut every = crate::yields::action(MarkTier::Merchant.action(), || 1.0);
        assert!(
            coins_lifted(&mut every, u64::MAX) > 0,
            "a merchant's row names coin"
        );
    }

    #[test]
    fn a_hand_cart_has_a_latch_and_a_wagon_a_strongbox() {
        use crate::transport::cart::{CartId, Kind, laid};
        let of = |kind: Kind| {
            laid()
                .iter()
                .position(|cart| cart.kind == kind)
                .map(|n| Lock::Cart(CartId(n as u16)))
        };
        let hand = of(Kind::HandCart).expect("a hand cart is laid");
        assert_eq!(hand.tier(), LockTier::Simple);
        if let Some(wagon) = of(Kind::Wagon) {
            assert_eq!(wagon.tier(), LockTier::Sturdy);
        }
        assert_ne!(
            Lock::Cart(CartId(0)).seed(),
            Lock::Cart(CartId(1)).seed(),
            "two carts share their pins"
        );
    }

    fn house(x: i32) -> DoorId {
        DoorId::House(Hung {
            storey: 0,
            tile: IVec2::new(x, 3),
            along_x: true,
        })
    }

    /// The first moment from `from` the needle stands on `want`, to the
    /// millisecond.
    fn when(tier: LockTier, want: u32, from: u16) -> u16 {
        (from..LIMIT_MS)
            .find(|at| needle(tier, u32::from(*at)).abs_diff(want) <= 10)
            .expect("the needle passes every spot")
    }

    fn needs(action: &str) -> u32 {
        terms(action).practice.required
    }

    fn perfect(tier: LockTier, seed: u32) -> Vec<u16> {
        let mut presses = Vec::new();
        let mut from = HUMAN_MS;
        for pin in 0..tier.pins() {
            let at = when(tier, spot(seed, pin), from);
            presses.push(at);
            from = at + HUMAN_MS;
        }
        presses
    }

    #[test]
    fn the_needle_sweeps_the_span_and_back() {
        let tier = LockTier::Sturdy;
        assert_eq!(needle(tier, 0), 0);
        assert_eq!(needle(tier, tier.sweep_ms() / 2), SPAN);
        assert_eq!(needle(tier, tier.sweep_ms()), 0);
        assert_eq!(needle(tier, tier.sweep_ms() / 4), SPAN / 2);
    }

    #[test]
    fn every_spot_is_off_the_turns() {
        for seed in 0..500 {
            for pin in 0..5 {
                assert!((SPOT_LOW..=SPOT_HIGH).contains(&spot(seed, pin)));
            }
        }
    }

    #[test]
    fn presses_on_every_spot_open_every_lock() {
        for tier in LockTier::ALL {
            for door in [house(1), house(2), DoorId::Great(0)] {
                let seed = lock_seed(door);
                let presses = perfect(tier, seed);
                assert_eq!(
                    pick_lock(
                        tier,
                        seed,
                        Some(tier.least_pick()),
                        needs(tier.action()),
                        &presses,
                        0
                    ),
                    Ok(Picked::Opened),
                    "{tier:?} at {door:?}"
                );
            }
        }
    }

    #[test]
    fn a_press_off_its_spot_slips_and_a_pick_can_break() {
        let tier = LockTier::Simple;
        let seed = lock_seed(house(4));
        let mut presses = perfect(tier, seed);
        let far = if spot(seed, 1) > SPAN / 2 { 0 } else { SPAN };
        presses[1] = when(tier, far, presses[0] + HUMAN_MS);
        presses.truncate(2);
        let level = needs(tier.action());
        assert_eq!(
            pick_lock(tier, seed, Some(PickTier::Crude), level, &presses, 0),
            Ok(Picked::Slipped {
                set: 1,
                broke: true
            })
        );
        assert_eq!(
            pick_lock(tier, seed, Some(PickTier::Crude), level, &presses, 999),
            Ok(Picked::Slipped {
                set: 1,
                broke: false
            })
        );
    }

    #[test]
    fn stopping_short_breaks_nothing() {
        let tier = LockTier::Sturdy;
        let seed = lock_seed(house(5));
        let presses = perfect(tier, seed);
        assert_eq!(
            pick_lock(
                tier,
                seed,
                Some(PickTier::Steel),
                needs(tier.action()),
                &presses[..2],
                0
            ),
            Ok(Picked::Left { set: 2 })
        );
    }

    #[test]
    fn no_pick_no_attempt() {
        let seed = lock_seed(house(6));
        let presses = perfect(LockTier::Simple, seed);
        assert_eq!(
            pick_lock(
                LockTier::Simple,
                seed,
                None,
                needs(LockTier::Simple.action()),
                &presses,
                0
            ),
            Err(Refusal::NoPick)
        );
    }

    #[test]
    fn a_pick_too_weak_for_the_lock_is_refused_and_a_better_one_works_it() {
        let tier = LockTier::Masterwork;
        let seed = lock_seed(house(8));
        let presses = perfect(tier, seed);
        let level = needs(tier.action());
        assert_eq!(
            pick_lock(tier, seed, Some(PickTier::Crude), level, &presses, 0),
            Err(Refusal::WeakPick(tier.least_pick()))
        );
        assert_eq!(
            pick_lock(
                LockTier::Simple,
                lock_seed(house(8)),
                Some(PickTier::Steel),
                needs(LockTier::Simple.action()),
                &perfect(LockTier::Simple, seed),
                0
            ),
            Ok(Picked::Opened)
        );
    }

    #[test]
    fn too_little_thievery_is_refused() {
        let tier = LockTier::Sturdy;
        let level = needs(tier.action());
        if level == 0 {
            return;
        }
        let seed = lock_seed(house(8));
        assert_eq!(
            pick_lock(
                tier,
                seed,
                Some(PickTier::Steel),
                level - 1,
                &perfect(tier, seed),
                0
            ),
            Err(Refusal::Unskilled(level))
        );
    }

    #[test]
    fn presses_quicker_than_a_hand_are_refused() {
        let tier = LockTier::Simple;
        let seed = lock_seed(house(7));
        let refused = |presses: &[u16]| {
            pick_lock(
                tier,
                seed,
                Some(PickTier::Steel),
                needs(tier.action()),
                presses,
                0,
            ) == Err(Refusal::Inhuman)
        };
        assert!(refused(&[10]));
        assert!(refused(&[500, 550]));
        assert!(refused(&[500, 400]));
        assert!(refused(&[500, 900, 1300, 1700]));
        assert!(refused(&[LIMIT_MS + 1]));
    }

    #[test]
    fn a_better_pick_and_practice_widen_the_spot_and_harden_the_pick() {
        let tier = LockTier::Masterwork;
        assert!(give(tier, PickTier::Steel, 0) > give(tier, PickTier::Crude, 0));
        let level = needs(tier.action());
        assert!(give(tier, PickTier::Crude, level + 10) > give(tier, PickTier::Crude, level));
        assert!(give(LockTier::Simple, PickTier::Crude, 0) > give(tier, PickTier::Crude, 0));
        assert!(PickTier::Steel.break_chance(tier) < PickTier::Crude.break_chance(tier));
        assert!(
            PickTier::Crude.break_chance(LockTier::Simple) < PickTier::Crude.break_chance(tier)
        );
        assert!(
            PickTier::ALL
                .iter()
                .all(|pick| pick.break_chance(LockTier::Simple) >= LEAST_BREAK)
        );
    }

    #[test]
    fn the_same_presses_are_ruled_the_same_every_time() {
        let tier = LockTier::Sturdy;
        let seed = lock_seed(house(9));
        let presses = [300, 900, 1500, 2100];
        let level = needs(tier.action()) + 3;
        let once = pick_lock(tier, seed, Some(PickTier::Steel), level, &presses, 77);
        for _ in 0..10 {
            assert_eq!(
                pick_lock(tier, seed, Some(PickTier::Steel), level, &presses, 77),
                once
            );
        }
    }

    /// The steps of a shortest way through `maze`, onto the shear line.
    fn solve(maze: &Maze) -> Vec<Step> {
        let mut came = std::collections::HashMap::new();
        let mut open = std::collections::VecDeque::from([maze.start()]);
        came.insert(maze.start(), None);
        while let Some(at) = open.pop_front() {
            for step in [Step::Up, Step::Down, Step::Left, Step::Right] {
                let next = at + step.delta();
                if maze.blocked(next) || came.contains_key(&next) {
                    continue;
                }
                came.insert(next, Some((at, step)));
                if next == maze.out() {
                    let mut steps = Vec::new();
                    let mut back = next;
                    while let Some(Some((from, step))) = came.get(&back) {
                        steps.push(*step);
                        back = *from;
                    }
                    steps.reverse();
                    return steps;
                }
                open.push_back(next);
            }
        }
        panic!("no way through");
    }

    fn nudged(steps: &[Step]) -> Vec<Nudge> {
        steps
            .iter()
            .enumerate()
            .map(|(index, step)| Nudge {
                at: 200 + index as u16 * 200,
                step: *step,
            })
            .collect()
    }

    fn maze_at(tier: LockTier, seed: u32, nudges: &[Nudge], ended: u16) -> Result<Picked, Refusal> {
        pick_maze(
            tier,
            seed,
            Some(tier.least_pick()),
            needs(tier.action()),
            nudges,
            ended,
        )
    }

    #[test]
    fn every_maze_has_wards_and_a_way_through() {
        for tier in LockTier::ALL {
            for seed in 0..300 {
                let maze = Maze::of(tier, seed);
                assert!(maze.blocked.iter().any(|ward| *ward), "{tier:?} {seed}");
                assert!(!solve(&maze).is_empty());
            }
        }
    }

    #[test]
    fn the_way_through_opens_every_maze() {
        for tier in LockTier::ALL {
            for door in [house(1), house(2), DoorId::Great(0)] {
                let seed = lock_seed(door);
                let nudges = nudged(&solve(&Maze::of(tier, seed)));
                let ended = nudges.last().unwrap().at;
                assert_eq!(maze_at(tier, seed, &nudges, ended), Ok(Picked::Opened));
            }
        }
    }

    #[test]
    fn a_ward_or_doubling_back_stops_a_step_and_crossing_itself_tangles_it() {
        let maze = Maze {
            width: 3,
            height: 3,
            entry: 0,
            exit: 2,
            blocked: vec![false; 9],
        };
        let (trail, threading) = thread(&maze, [Step::Up, Step::Left, Step::Right, Step::Left]);
        assert_eq!(trail, [IVec2::new(0, 0), IVec2::new(1, 0)]);
        assert_eq!(threading, Threading::Going);
        let (_, threading) = thread(&maze, [Step::Right, Step::Down, Step::Left, Step::Up]);
        assert_eq!(threading, Threading::Tangled);
        let (_, threading) = thread(
            &maze,
            [
                Step::Down,
                Step::Down,
                Step::Right,
                Step::Right,
                Step::Right,
            ],
        );
        assert_eq!(threading, Threading::Through);
    }

    #[test]
    fn a_tangle_or_outstaying_snaps_the_pick_and_stopping_in_time_does_not() {
        let tier = LockTier::Simple;
        let seed = lock_seed(house(3));
        let steps = solve(&Maze::of(tier, seed));
        let mut nudges = nudged(&steps[..1]);
        let at = nudges[0].at;
        assert_eq!(
            maze_at(tier, seed, &nudges, at + 500),
            Ok(Picked::Left { set: 1 })
        );
        let limit = maze_ms(tier, tier.least_pick(), needs(tier.action()));
        assert_eq!(
            maze_at(tier, seed, &nudges, limit),
            Ok(Picked::Slipped {
                set: 1,
                broke: true
            })
        );
        nudges.push(Nudge {
            at: limit + 200,
            step: steps[1],
        });
        assert_eq!(
            maze_at(tier, seed, &nudges, limit + 200),
            Ok(Picked::Slipped {
                set: 1,
                broke: true
            }),
            "a nudge past the time counts for nothing"
        );
    }

    #[test]
    fn a_better_pick_and_practice_hold_out_longer_in_a_maze() {
        let tier = LockTier::Sturdy;
        let level = needs(tier.action());
        assert!(maze_ms(tier, PickTier::Steel, level) > maze_ms(tier, PickTier::Iron, level));
        assert!(maze_ms(tier, PickTier::Iron, level + 10) > maze_ms(tier, PickTier::Iron, level));
        assert!(
            maze_ms(LockTier::Simple, PickTier::Steel, level)
                > maze_ms(LockTier::Masterwork, PickTier::Steel, level)
        );
    }

    #[test]
    fn nudges_quicker_than_a_hand_or_a_game_not_the_locks_are_refused() {
        let tier = LockTier::Simple;
        let seed = lock_seed(house(5));
        let quick = [
            Nudge {
                at: 300,
                step: Step::Right,
            },
            Nudge {
                at: 320,
                step: Step::Right,
            },
        ];
        assert_eq!(maze_at(tier, seed, &quick, 400), Err(Refusal::Inhuman));
        assert_eq!(maze_at(tier, seed, &quick[..1], 100), Err(Refusal::Inhuman));
        let level = needs(tier.action());
        let pick = Some(PickTier::Steel);
        assert_eq!(
            work_lock(
                Mechanism::Tumbler,
                tier,
                seed,
                pick,
                level,
                &Worked::Threaded {
                    nudges: Vec::new(),
                    ended: 0,
                },
                0
            ),
            Err(Refusal::Inhuman)
        );
        assert_eq!(
            work_lock(
                Mechanism::Maze,
                tier,
                seed,
                pick,
                level,
                &Worked::Pressed(Vec::new()),
                0
            ),
            Err(Refusal::Inhuman)
        );
    }

    #[test]
    fn doors_hold_both_mechanisms() {
        let held: std::collections::HashSet<_> =
            (0..100).map(|x| Mechanism::of(house(x))).collect();
        assert_eq!(held.len(), 2);
        assert_eq!(Mechanism::of(house(11)), Mechanism::of(house(11)));
    }

    #[test]
    fn a_lock_is_the_doors_own() {
        assert_eq!(LockTier::of(DoorId::Great(3)), LockTier::Masterwork);
        let tiers: Vec<_> = (0..200).map(|x| LockTier::of(house(x))).collect();
        assert!(LockTier::ALL.iter().all(|tier| tiers.contains(tier)));
        assert_eq!(LockTier::of(house(11)), LockTier::of(house(11)));
    }

    #[test]
    fn a_mark_is_who_their_row_says() {
        use crate::sheet::NpcId;
        assert_eq!(MarkTier::of(NpcId::of("villager")), MarkTier::Commoner);
        assert_eq!(MarkTier::of(NpcId::of("ironmonger")), MarkTier::Merchant);
        assert_eq!(MarkTier::of(NpcId::of("banker")), MarkTier::Noble);
    }

    #[test]
    fn every_pick_is_forged_at_an_anvil() {
        for pick in PickTier::ALL {
            let made = crate::craft::recipes().iter().any(|recipe| {
                crate::yields::action(&recipe.action, || 0.0)
                    .iter()
                    .any(|(key, _)| Some(*key) == pick.key())
            });
            assert!(made, "nothing forges {}", pick.item());
        }
    }

    #[test]
    fn practice_takes_faces_off_a_lift_but_never_the_felt_one() {
        let tier = MarkTier::Commoner;
        let green = needs(tier.action());
        assert_eq!(needed(tier, green, true), HIDDEN_NEEDS);
        assert_eq!(needed(tier, green + 8, true), HIDDEN_NEEDS - 2);
        assert_eq!(needed(tier, green + 99, true), HIDDEN_NEEDS - 5);
        assert_eq!(needed(tier, green + 99, false), SEEN_NEEDS - 5);
        let (_, lifted) = lift_purse(tier, green + 99, true, FELT).unwrap();
        assert_eq!(lifted, Lifted::Noticed);
    }

    /// A commoner's purse and a simple lock stop teaching past their rows,
    /// and neither locks nor purses leave a level with nothing to learn from.
    #[test]
    fn a_thief_outgrows_a_row_and_is_never_left_with_nothing_to_learn() {
        for action in [MarkTier::Commoner.action(), LockTier::Simple.action()] {
            let row = terms(action);
            let outgrown = row.practice.outgrown.expect("a first rung is outgrown");
            assert_eq!(row.xp_at(row.practice.required), row.xp, "{action}");
            assert_eq!(row.xp_at(outgrown), 0, "{action}");
        }
        let locks = LockTier::ALL.map(LockTier::action);
        let purses = MarkTier::ALL.map(MarkTier::action);
        for actions in [locks, purses] {
            for level in 0..=99 {
                assert!(
                    actions.iter().any(|action| {
                        let row = terms(action);
                        level >= row.practice.required && row.xp_at(level) > 0
                    }),
                    "{actions:?} teach nothing at {level}"
                );
            }
        }
    }

    #[test]
    fn a_fine_climbs_by_the_mark_and_the_offence_and_stops() {
        let one = fine(MarkTier::Commoner, 1);
        assert!(one > 0, "the charter row names no fine");
        assert_eq!(fine(MarkTier::Noble, 1), one * 8);
        assert_eq!(fine(MarkTier::Commoner, 2), one * 2);
        assert_eq!(fine(MarkTier::Commoner, 99), fine(MarkTier::Commoner, 4));
    }

    #[test]
    fn the_watch_runs_after_what_is_worth_the_run() {
        let tile = crate::TILE_SIZE as f32;
        let chase = |felt, offences, tiles: f32| Chase {
            felt,
            offences,
            apart: tiles * tile,
            health: 1.0,
            sight: 1.0,
        };
        assert!(chase(Some(MarkTier::Commoner), 0, 4.0).worth_it());
        assert!(!chase(Some(MarkTier::Commoner), 0, 8.0).worth_it());
        assert!(chase(Some(MarkTier::Merchant), 0, 8.0).worth_it());
        assert!(chase(None, 0, 8.0).worth_it(), "a door forced");
        assert!(chase(Some(MarkTier::Commoner), 2, 12.0).worth_it());
        assert!(
            !chase(Some(MarkTier::Noble), 4, 17.0).worth_it(),
            "out of earshot"
        );
        let dark = Chase {
            sight: 0.2,
            ..chase(Some(MarkTier::Merchant), 0, 8.0)
        };
        assert!(!dark.worth_it());
        let hurt = Chase {
            health: 0.3,
            ..chase(Some(MarkTier::Noble), 4, 1.0)
        };
        assert!(!hurt.worth_it());
    }

    #[test]
    fn a_d20_has_twenty_faces_from_one() {
        let faces: std::collections::BTreeSet<u8> =
            (0..2_000).map(|n| d20(hash(IVec2::new(n, 3)))).collect();
        assert_eq!(faces, (1..=D20).collect());
    }

    #[test]
    fn hidden_a_fifteen_takes_the_purse_and_a_fourteen_does_not() {
        let tier = MarkTier::Commoner;
        let level = needs(tier.action());
        for rolled in 1..=D20 {
            let (roll, lifted) = lift_purse(tier, level, true, rolled).unwrap();
            assert_eq!(
                roll,
                Roll {
                    rolled,
                    needed: HIDDEN_NEEDS
                }
            );
            let want = match rolled {
                FELT => Lifted::Noticed,
                2..=14 => Lifted::Fumbled,
                _ => Lifted::Took,
            };
            assert_eq!(lifted, want, "{rolled}");
        }
    }

    #[test]
    fn in_plain_sight_only_a_twenty_takes_it() {
        let tier = MarkTier::Commoner;
        let level = needs(tier.action());
        let took: Vec<u8> = (1..=D20)
            .filter(|rolled| lift_purse(tier, level, false, *rolled).unwrap().1 == Lifted::Took)
            .collect();
        assert_eq!(took, [D20]);
    }

    #[test]
    fn a_lift_beyond_the_hand_is_refused_whatever_it_throws() {
        let tier = MarkTier::Noble;
        let level = needs(tier.action());
        if level == 0 {
            return;
        }
        assert_eq!(
            lift_purse(tier, level - 1, true, D20),
            Err(Refusal::Unskilled(level))
        );
    }

    #[test]
    fn a_lift_takes_as_long_as_its_row_says() {
        for tier in MarkTier::ALL {
            let terms = terms(tier.action());
            if terms == Terms::default() {
                continue;
            }
            assert!(terms.duration_ms > 0, "{tier:?}");
        }
    }

    #[test]
    fn a_door_is_reached_from_beside_it() {
        let door = house(10);
        let DoorId::House(hung) = door else {
            unreachable!()
        };
        assert_eq!(door_apart(door, hung.middle()), Some(0.0));
        assert!(door_apart(door, hung.middle() + Vec2::new(0.0, REACH * 2.0)).unwrap() > REACH);
    }

    #[test]
    fn a_pick_with_a_row_is_found_by_its_key() {
        for pick in PickTier::ALL {
            if let Some(key) = pick.key() {
                assert_eq!(PickTier::of(key), Some(pick));
            }
            assert_eq!(PickTier::named(pick.item()), Some(pick));
        }
    }

    #[test]
    fn a_missing_row_asks_nothing_and_pays_nothing() {
        assert_eq!(terms("no-such-action"), Terms::default());
    }

    #[test]
    fn an_attempt_claims_its_last_press() {
        assert_eq!(claimed_secs([300, 1_500, 900]), 1.5);
        assert_eq!(claimed_secs([]), 0.0);
    }
}
