//! The world's state as records in the [`Vault`], and back.
//!
//! JSON, so a save can be read by eye and Postgres can take the rows as they
//! are. A saved form's fields are this file's and not the wire's: changing one
//! is a new version on its [`Scope`] and nothing on the protocol.
//!
//! A row newer than this build, or one it cannot parse, is held: nothing here
//! writes over it. A row older is brought forward, dropped or held, as its
//! [`Older`] says, and the file is copied beside itself before any of that.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::prelude::*;
use lightyear::prelude::{ControlledBy, MessageSender};
use mmorpg_net::dim2::{Companion, Gathered, Position, Stance, Wearing};
use mmorpg_net::{GameChannel, Health, Mana, PlayerId, PlayerName, Rage};
use rareicon_world::WorldTime;
use rareicon_world::chamfer::walkable_at;
use rareicon_world::chunk::ChunkCoord;
use rareicon_world::deed::{Deed, Holding};
use rareicon_world::estate::{
    LotKey, Stand, Style, Swap, Swapped, Town, change_growth, house_keys, house_on,
};
use rareicon_world::faction::{Fallen, faction};
use rareicon_world::farming::Sown;
use rareicon_world::figures::{Thriving, Waning};
use rareicon_world::items::{Garb, Item, ItemKey, Pack, Slot, Stack, WAND, WOODEN, WOODEN_SWORD};
use rareicon_world::make::{Eaten, Made};
use rareicon_world::money::Purse;
use rareicon_world::overlay::{Bucket, Placed, PlacedId, Worked};
use rareicon_world::quests::{Journal, QuestLog, quest};
use rareicon_world::settle_gen::Tier;
use rareicon_world::settlement::{Lay, RowId, settlements};
use rareicon_world::stock::{Stall, Stock};
use rareicon_world::structures::{House, HouseKey, Storey, baked_house_at, houses};
use rareicon_world::transport::cart::{self, Cargo, CartId, CartPose};
use rareicon_world::vessel::{Laid, Vessel, squares};
use rareicon_world::wear::Stamp;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::converse::{Lines, Memories};
use crate::ground::{Ground, Telling, grow_back};
use crate::hours::Hours;
use crate::identity::{PlayerKey, seed_of};
use crate::pack::{Carrying, kit_out};
use crate::payout::Ledger as Earned;
use crate::places::Places;
use crate::purse::{Purses, Till};
use crate::quests::Journals;
use crate::session::{Claim, HostKey};
use crate::stow::{Beds, Household, Left, Stalls, Working};
use crate::tools::put_all_down;
use crate::upkeep::Stocks;
use crate::vault::{Flushing, Record, Vault};
use crate::villagers::Lives;
use crate::vitals::{attune, outfit};

/// What a kind of record is called, the format its bodies are in, and what
/// becomes of a row in the format before.
#[derive(Clone, Copy)]
struct Scope(&'static str, u32, Older);

/// Raising a [`Scope`]'s version does not build until this names the one
/// before it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Older {
    First,
    /// Brought forward by its loader, which reads the version before itself.
    Read(u32),
    /// Rows of this version or before go.
    #[cfg_attr(not(test), expect(dead_code, reason = "no scope drops its rows yet"))]
    Dropped(u32),
    /// No reader: rows of this version or before are left as they are.
    Held(u32),
}

impl Scope {
    const fn first(name: &'static str) -> Self {
        Scope(name, 1, Older::First)
    }

    const fn new(name: &'static str, version: u32, older: Older) -> Self {
        let before = match older {
            Older::First => 0,
            Older::Read(was) | Older::Dropped(was) | Older::Held(was) => was,
        };
        assert!(
            before + 1 == version,
            "a scope's Older names the version before it"
        );
        Scope(name, version, older)
    }
}

const CLOCK: Scope = Scope::first("clock");
const CHUNK: Scope = Scope::first("chunk");
const PLAYER: Scope = Scope::new("player", 2, Older::Held(1));
const DEED: Scope = Scope::new("deed", 2, Older::Held(1));
const TILLS: Scope = Scope::new("tills", 2, Older::Held(1));
const VAULT: Scope = Scope::first("vault");
const CARGO: Scope = Scope::new("cargo", 2, Older::Held(1));
const STALL: Scope = Scope::first("stall");
/// A store's drinks, by its building's corner.
const STOCK: Scope = Scope::first("stock");
const SKILLS: Scope = Scope::first("skills");
const HOUSE: Scope = Scope::first("house");
const BARREL: Scope = Scope::first("barrel");
const LAID: Scope = Scope::first("laid");
const GROWTH: Scope = Scope::first("growth");
const COMPANION: Scope = Scope::first("companion");
const CART: Scope = Scope::first("cart");
const SOWN: Scope = Scope::first("sown");
const SWAP: Scope = Scope::first("swap");
const FALLEN: Scope = Scope::first("fallen");
/// An inn's food, by its building's corner.
const LARDER: Scope = Scope::first("larder");
/// What every worker is owed and the day wages are settled to.
const PAYROLL: Scope = Scope::first("payroll");
/// Rent waiting for each holder and the day it is settled to.
const RENTS: Scope = Scope::first("rents");
/// Who each town's watch has named, and for how long yet.
const WARRANTS: Scope = Scope::first("warrants");
/// Each keyed player's quests, under way and done.
const QUESTS: Scope = Scope::new("quests", 2, Older::Read(1));
/// The same as a [`Journal`], its steps by index.
const QUESTS_BY_INDEX: Scope = Scope::first("quests");
/// What each keyed player's conversations left behind.
const TALK: Scope = Scope::first("talk");
/// Written last thing by a process that left in good order and taken away as
/// the next opens: not finding it is how a crash is told.
const CLOSED: Scope = Scope::first("closed");
/// The key minted for a host nobody vouched for, which is the world's: minted
/// anew each run, they would come back to it as somebody else.
const HOST: Scope = Scope::first("host");

const SWEEP_EVERY: Duration = Duration::from_secs(5);

/// `mana` and `rage` are how full, not how big: the pool's size is the sheet's
/// and what is worn, worked out as the body joins.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Character {
    name: String,
    position: Vec2,
    storey: Storey,
    health: u16,
    purse: Purse,
    bag: Vec<Option<Stack>>,
    mana: u16,
    rage: u16,
    wearing: Option<Wearing>,
    /// When it was last in the world; none in a row from before this was kept.
    #[serde(default)]
    seen: Option<WorldTime>,
}

/// A house by its lot rather than its number, which is a count over every row
/// before it: one lot added anywhere would hand a deed to the neighbours.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
enum Held {
    House(LotKey),
    Town(Town),
    /// By its name, as its cargo is kept.
    Cart(String),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct SavedDeed {
    holding: Held,
    holder: u64,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
enum SavedTill {
    Shop(IVec2),
    House(LotKey),
    Treasury(Town),
    Faction(RowId),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Ledger {
    tills: Vec<(SavedTill, Purse)>,
    minted: u64,
    burnt: u64,
}

/// [`crate::wages::Payroll`] as saved: each worker by their town's row and
/// their number in it, with copper owed, days paid short, and whether they
/// walked out.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
struct SavedPayroll {
    next: Option<u32>,
    owed: Vec<(RowId, u16, u64, u16, bool)>,
}

impl SavedPayroll {
    fn of(payroll: &crate::wages::Payroll) -> Self {
        let (next, owed) = payroll.kept();
        SavedPayroll {
            next,
            owed: owed
                .into_iter()
                .map(|((town, nth), owed)| (town, nth, owed.copper, owed.short, owed.out))
                .collect(),
        }
    }

    fn lay_back(&self, payroll: &mut crate::wages::Payroll) {
        payroll.lay_back(
            self.next,
            self.owed
                .iter()
                .map(|(town, nth, copper, short, out)| {
                    let owed = rareicon_world::wages::Owed {
                        copper: *copper,
                        short: *short,
                        out: *out,
                    };
                    ((*town, *nth), owed)
                })
                .collect(),
        );
    }
}

/// [`crate::rents::Rents`] as saved: copper by the holder's number.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct SavedRents {
    next: Option<u32>,
    owed: Vec<(u64, u64)>,
    #[serde(default)]
    takings: Vec<(u64, u64)>,
}

/// Where a vessel stands, by its house's lot where it has one: a lot laid
/// elsewhere takes what is in its house with it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
enum Spot {
    House(LotKey, IVec2, Storey),
    Open(Vessel),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct SavedStore {
    spot: IVec2,
    storey: Storey,
    goods: Pack<Stack>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct SavedLeft {
    at: WorldTime,
    town: Town,
    works: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct SavedWorking {
    made: Vec<Made>,
    eaten: Eaten,
}

/// One row a house, so its stores and `seeded` are kept or lost together
/// whatever a version does to the scope.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct SavedHouse {
    seeded: bool,
    stores: Vec<SavedStore>,
    working: Option<SavedWorking>,
    left: Option<SavedLeft>,
}

impl SavedHouse {
    fn of(house: &House, kept: Household) -> Self {
        Self {
            seeded: kept.seeded,
            stores: kept
                .stores
                .into_iter()
                .map(|(at, goods)| SavedStore {
                    spot: at.tile - house.corner,
                    storey: at.storey,
                    goods,
                })
                .collect(),
            working: kept.working.map(|working| SavedWorking {
                made: working.made,
                eaten: working.eaten,
            }),
            left: kept.left.map(|left| SavedLeft {
                at: left.at,
                town: left.town,
                works: left.works,
            }),
        }
    }

    fn household(self, house: &House) -> Household {
        Household {
            seeded: self.seeded,
            stores: self
                .stores
                .into_iter()
                .map(|store| {
                    let at = Vessel {
                        tile: house.corner + store.spot,
                        storey: store.storey,
                    };
                    (at, store.goods)
                })
                .collect(),
            working: self.working.map(|working| Working {
                made: working.made,
                eaten: working.eaten,
            }),
            left: self.left.map(|left| Left {
                at: left.at,
                house: *house,
                town: left.town,
                works: left.works,
            }),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct SavedLaid {
    item: ItemKey,
    owner: u64,
    goods: Pack<Stack>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct SavedGrowth {
    tier: Option<Tier>,
    thriving: Thriving,
    waning: Waning,
}

/// `mana` as a [`Character`]'s is. Nothing of what it was doing: that is
/// worked out again, and half of it names bodies or carts by the run.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct SavedCompanion {
    bag: Vec<Option<Stack>>,
    wearing: Wearing,
    stance: Stance,
    health: u16,
    mana: u16,
    /// As a [`Character`]'s.
    #[serde(default)]
    seen: Option<WorldTime>,
}

/// Gear kept as it was while its owner was out of the world: `seen` to `now`
/// wears nothing worn or bagged. A row with no `seen` was worn down by its
/// owner's absence, so its gear is made new, and a lost weapon given back.
fn mothball(
    wearing: &mut Wearing,
    bag: &mut [Option<Stack>],
    seen: Option<WorldTime>,
    now: WorldTime,
) {
    let bagged = bag
        .iter_mut()
        .flatten()
        .filter_map(|stack| match &mut stack.item {
            Item::Garb(garb) => Some(garb),
            Item::Thing(_) => None,
        });
    let mut armed = false;
    for garb in wearing.0.kit.iter_mut().chain(bagged) {
        armed |= garb.slot == Slot::Sword && garb.pick != WAND;
        garb.worn = match seen {
            Some(seen) => garb.worn.paused(now.elapsed - seen.elapsed),
            None => Stamp::NEW,
        };
    }
    if seen.is_none() && !armed && wearing.0.get(Slot::Sword).is_none() {
        wearing.0.wear(Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN));
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct SavedCart {
    at: Vec2,
    heading: f32,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct SavedSown {
    plant: ItemKey,
    at: WorldTime,
    tiles: u32,
    left: u32,
    reaped: bool,
}

/// A lot by its key, as a deed's is: a swap's own `LotRef` is an index.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
enum SavedSwap {
    Lot { lot: LotKey, to: Option<Stand> },
    Town { town: Town, style: Style },
}

impl SavedSwap {
    /// Rows only: `check` refuses any other town, and a generated one's key
    /// is worked out by laying the place, which a sweep must not do.
    fn of(swap: Swap) -> Option<(String, Self)> {
        match swap {
            Swap::Lot { lot, to } if matches!(lot.town, Town::Row(_)) => {
                let lot = lot.key()?;
                Some((key_of(&lot)?, Self::Lot { lot, to }))
            }
            Swap::Town { town, style } if matches!(town, Town::Row(_)) => {
                Some((key_of(&town)?, Self::Town { town, style }))
            }
            _ => None,
        }
    }

    fn swap(self) -> Option<Swap> {
        Some(match self {
            Self::Lot { lot, to } => Swap::Lot {
                lot: lot.lot()?,
                to,
            },
            Self::Town { town, style } => Swap::Town { town, style },
        })
    }
}

/// As pairs: a JSON key cannot be a coordinate.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Chunk {
    removed: Vec<(IVec2, u32)>,
    grown: Vec<(IVec2, f32)>,
    worked: Vec<(IVec2, Worked)>,
    covered: Vec<(IVec2, PlacedId)>,
    things: Vec<(PlacedId, Placed)>,
}

impl Chunk {
    fn of(bucket: &Bucket, things: Vec<(PlacedId, Placed)>) -> Self {
        Self {
            removed: bucket.removed.iter().map(|(at, v)| (*at, *v)).collect(),
            grown: bucket.grown.iter().map(|(at, v)| (*at, *v)).collect(),
            worked: bucket.worked.iter().map(|(at, v)| (*at, *v)).collect(),
            covered: bucket.covered.iter().map(|(at, v)| (*at, *v)).collect(),
            things,
        }
    }

    fn bucket(&self) -> Bucket {
        Bucket {
            removed: self.removed.iter().copied().collect(),
            grown: self.grown.iter().copied().collect(),
            worked: self.worked.iter().copied().collect(),
            covered: self.covered.iter().copied().collect(),
        }
    }
}

/// Every saved body by its key, kept current: one forgotten after its
/// `KEEP_FOR` is still who they were when they come back.
#[derive(Resource, Default)]
struct Known(HashMap<String, Character>);

/// Saved spots a data edit has since built over. Found on the pool at boot:
/// asking the world about a place far from anyone costs seconds, cold.
#[derive(Resource, Default, Clone)]
struct BuiltOver(Arc<Mutex<HashSet<String>>>);

/// Every saved companion by its owner and slot, kept current: a party goes
/// with its owner, and is who it was when `enlist` raises it again.
#[derive(Resource, Default)]
struct Party(HashMap<(u64, u8), SavedCompanion>);

/// The carts `reopen` found, once the pool has told which still have ground
/// under them: a stranded one is left out, and stands at its row.
#[derive(Resource, Default, Clone)]
struct Parking(Arc<Mutex<Option<Vec<CartPose>>>>);

/// The carts are back. Until then a row with no pose is one still to come.
#[derive(Resource)]
struct Parked;

/// How full a companion's mana is, waiting on `vitals` as [`Unpacking`] does.
#[derive(Component)]
struct Filling(u16);

/// Waiting on `kit_out` and `vitals`: the bag goes in once a body has one, and
/// how full its pools are once they have their size.
#[derive(Component)]
pub(crate) struct Unpacking(Character);

/// What each store last wrote, to write only what moved: each sits behind one
/// resource, and any mutable look marks all of it changed. Filled by `reopen`,
/// so a thing gone before the first sweep is still seen to have gone.
#[derive(Resource, Default)]
struct Written {
    deeds: HashMap<String, SavedDeed>,
    vaults: HashMap<u64, Pack<Stack>>,
    cargo: HashMap<CartId, Cargo>,
    stalls: HashMap<IVec2, Stall>,
    stocks: HashMap<IVec2, Stock>,
    skills: HashMap<u64, bevy::platform::collections::HashMap<String, u64>>,
    growth: HashMap<String, SavedGrowth>,
    carts: HashMap<String, SavedCart>,
    sown: HashMap<String, SavedSown>,
    swaps: HashMap<String, SavedSwap>,
    fallen: HashMap<String, RowId>,
    larders: HashMap<IVec2, rareicon_world::stock::Larder>,
    /// Each barrel set down, by where it stands, under its row's key.
    laid: HashMap<Vessel, String>,
    ledger: Option<Ledger>,
    payroll: Option<SavedPayroll>,
    rents: Option<SavedRents>,
    warrants: Vec<crate::thievery::SavedWarrant>,
    quests: HashMap<u64, Journal>,
    talk: HashMap<u64, bevy_kbve_dialogue::Memory>,
    /// Whose experience and party are kept: a keyless body's number is its
    /// connection's.
    keyed: HashSet<u64>,
}

/// Each baked house's lot, read once: a ledger asks for hundreds a sweep.
#[derive(Resource, Default)]
struct Lots {
    numbered: HashMap<u16, LotKey>,
    houses: HashMap<LotKey, House>,
    /// Every store out on a baked place's ground: anything else not in a
    /// baked house is generated, and goes with its place.
    ground: HashSet<Vessel>,
    /// Every baked field, by its south-west tile.
    fields: HashSet<IVec2>,
}

pub struct SavingPlugin;

impl Plugin for SavingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Known>()
            .init_resource::<BuiltOver>()
            .init_resource::<Written>()
            .init_resource::<crate::wages::Payroll>()
            .init_resource::<crate::rents::Rents>()
            .init_resource::<crate::rents::Keyed>()
            .init_resource::<Stocks>()
            .init_resource::<Lots>()
            .init_resource::<Party>()
            .init_resource::<Parking>()
            .init_resource::<crate::supply::Larders>()
            .init_resource::<crate::thievery::Warrants>()
            .init_resource::<Journals>()
            .init_resource::<Memories>()
            .add_observer(came_back)
            .add_observer(rejoined)
            .add_observer(left)
            .add_observer(disbanded)
            .add_systems(
                Startup,
                (
                    (reopen, lay_back_laid).chain(),
                    own_host,
                    reopen_larders,
                    reopen_warrants,
                    reopen_quests,
                    reopen_talk,
                    reopen_rents.after(reopen),
                ),
            )
            .add_systems(
                Update,
                (
                    unpack.after(kit_out).after(outfit).after(attune),
                    fill_up.after(outfit).after(attune),
                    park.run_if(not(resource_exists::<Parked>)),
                    keep_ground.after(grow_back).before(Telling),
                ),
            )
            .add_systems(
                Last,
                (
                    close_up.before(Flushing),
                    leave_off
                        .after(keep_bodies)
                        .after(keep_party)
                        .before(Flushing),
                    (
                        keep_clock,
                        keep_bodies,
                        keep_stores,
                        keep_changes,
                        keep_larders,
                        // It finds who is keyed.
                        (
                            keep_party,
                            keep_warrants,
                            keep_quests,
                            keep_talk,
                            keep_rents,
                        )
                            .after(keep_stores),
                    )
                        .run_if(sweep_due)
                        .after(close_up)
                        .before(Flushing),
                ),
            );
    }
}

fn sweep_due(
    time: Res<Time>,
    mut since: Local<Duration>,
    mut exits: MessageReader<AppExit>,
) -> bool {
    *since += time.delta();
    let due = *since >= SWEEP_EVERY || exits.read().next().is_some();
    if due {
        *since = Duration::ZERO;
    }
    due
}

fn read<T: DeserializeOwned>(vault: &mut Vault, scope: Scope, record: &Record) -> Option<T> {
    let Scope(name, version, older) = scope;
    if record.version < version {
        vault.copy_before_changing(&format!("before-{name}-{version}"));
        if let Older::Dropped(upto) = older
            && record.version <= upto
        {
            warn!(
                "{name} {} is version {}; dropped",
                record.key, record.version
            );
            vault.delete(name, &record.key);
        } else {
            error!(
                "{name} {} is version {}, which this build does not read; held",
                record.key, record.version
            );
            vault.hold(name, &record.key);
        }
        return None;
    }
    if record.version > version {
        error!("{name} {} is version {}; held", record.key, record.version);
        vault.hold(name, &record.key);
        return None;
    }
    match serde_json::from_slice(&record.body) {
        Ok(value) => Some(value),
        Err(fault) => {
            error!("{name} {}: {fault}; held", record.key);
            vault.hold(name, &record.key);
            None
        }
    }
}

fn put<T: Serialize>(vault: &mut Vault, scope: Scope, key: &str, value: &T) {
    let Scope(name, version, _) = scope;
    match serde_json::to_vec(value) {
        Ok(body) => vault.put(name, key, version, body),
        Err(fault) => error!("could not save {name} {key}: {fault}"),
    }
}

fn chunk_key(coord: ChunkCoord) -> String {
    format!("{},{}", coord.0.x, coord.0.y)
}

fn coord_of(key: &str) -> Option<ChunkCoord> {
    let (x, y) = key.split_once(',')?;
    Some(ChunkCoord(IVec2::new(x.parse().ok()?, y.parse().ok()?)))
}

fn deed_key(deed: &SavedDeed) -> Option<String> {
    serde_json::to_string(&deed.holding).ok()
}

impl Lots {
    fn deed(&self, deed: &Deed) -> Option<SavedDeed> {
        let holding = match deed.holding {
            Holding::House(house) => Held::House(*self.numbered.get(&house)?),
            Holding::Town(town) => Held::Town(town),
            Holding::Cart(cart) => Held::Cart(cart::name(cart)?),
        };
        Some(SavedDeed {
            holding,
            holder: deed.holder,
        })
    }

    fn till(&self, till: Till) -> Option<SavedTill> {
        Some(match till {
            Till::Shop(at) => SavedTill::Shop(at),
            Till::House(HouseKey { id, .. }) => SavedTill::House(*self.numbered.get(&id)?),
            Till::Treasury(town) => SavedTill::Treasury(town),
            Till::Faction(row) => SavedTill::Faction(row),
        })
    }

    fn read(&mut self) {
        self.numbered = house_keys();
        self.houses = houses()
            .filter_map(|house| Some((*self.numbered.get(&house.id)?, house)))
            .collect();
        let tile = rareicon_world::TILE_SIZE as f32;
        self.ground = settlements()
            .iter()
            .flat_map(|settlement| settlement.props.iter())
            .filter(|prop| squares(&prop.piece).is_some())
            .map(|prop| Vessel::at(prop.at * tile, Storey::GROUND))
            .collect();
        self.fields = settlements()
            .iter()
            .flat_map(|settlement| settlement.grounds.iter())
            .filter(|ground| ground.kind == Lay::Garden && ground.farm.is_some())
            .map(|ground| ground.low)
            .collect();
    }

    fn spot(&self, at: Vessel) -> Spot {
        baked_house_at(at.middle())
            .and_then(|house| {
                let lot = *self.numbered.get(&house.id)?;
                Some(Spot::House(lot, at.tile - house.corner, at.storey))
            })
            .unwrap_or(Spot::Open(at))
    }

    fn vessel(&self, spot: Spot) -> Option<Vessel> {
        match spot {
            Spot::House(lot, off, storey) => Some(Vessel {
                tile: self.houses.get(&lot)?.corner + off,
                storey,
            }),
            Spot::Open(at) => Some(at),
        }
    }
}

fn key_of<T: Serialize>(value: &T) -> Option<String> {
    serde_json::to_string(value).ok()
}

fn party_key((owner, slot): (u64, u8)) -> String {
    format!("{owner}:{slot}")
}

fn party_of(key: &str) -> Option<(u64, u8)> {
    let (owner, slot) = key.split_once(':')?;
    Some((owner.parse().ok()?, slot.parse().ok()?))
}

fn deed_of(saved: SavedDeed) -> Option<Deed> {
    let holding = match saved.holding {
        Held::House(lot) => Holding::House(house_on(lot)?),
        Held::Town(town) => Holding::Town(town),
        Held::Cart(name) => Holding::Cart(cart::named(&name)?),
    };
    Some(Deed {
        holding,
        holder: saved.holder,
    })
}

fn till_of(saved: SavedTill) -> Option<Till> {
    Some(match saved {
        SavedTill::Shop(at) => Till::Shop(at),
        SavedTill::House(lot) => Till::House(HouseKey {
            id: house_on(lot)?,
            region: None,
        }),
        SavedTill::Treasury(town) => Till::Treasury(town),
        SavedTill::Faction(row) => Till::Faction(row),
    })
}

#[allow(clippy::too_many_arguments)]
fn reopen(
    mut vault: ResMut<Vault>,
    mut hours: ResMut<Hours>,
    mut ground: ResMut<Ground>,
    mut known: ResMut<Known>,
    built_over: Res<BuiltOver>,
    mut purses: ResMut<Purses>,
    mut beds: ResMut<Beds>,
    (mut stalls, mut stocks): (ResMut<Stalls>, ResMut<Stocks>),
    mut earned: ResMut<Earned>,
    mut places: ResMut<Places>,
    mut written: ResMut<Written>,
    mut lots: ResMut<Lots>,
    (mut party, mut payroll): (ResMut<Party>, ResMut<crate::wages::Payroll>),
    parking: Res<Parking>,
    mut commands: Commands,
) {
    let vault = &mut *vault;
    lots.read();

    for record in vault.load(CLOCK.0) {
        if let Some(time) = read::<WorldTime>(vault, CLOCK, &record) {
            hours.0 = time;
        }
    }
    let chunks = vault.load(CHUNK.0);
    for record in &chunks {
        if let (Some(coord), Some(chunk)) =
            (coord_of(&record.key), read::<Chunk>(vault, CHUNK, record))
        {
            let bucket = chunk.bucket();
            ground.lay_back(coord, bucket, chunk.things);
        }
    }
    for record in vault.load(PLAYER.0) {
        if let Some(character) = read::<Character>(vault, PLAYER, &record) {
            known.0.insert(record.key, character);
        }
    }
    let spots: Vec<(String, Vec2)> = known
        .0
        .iter()
        .map(|(key, character)| (key.clone(), character.position))
        .collect();
    let built_over = built_over.clone();
    bevy_tasker::spawn(async move {
        for (key, at) in spots {
            if !stands_on_ground(at)
                && let Ok(mut found) = built_over.0.lock()
            {
                found.insert(key);
            }
        }
    })
    .detach();

    for record in vault.load(TILLS.0) {
        if let Some(ledger) = read::<Ledger>(vault, TILLS, &record) {
            let tills = ledger
                .tills
                .iter()
                .filter_map(|(till, purse)| Some((till_of(*till)?, *purse)))
                .collect();
            purses.lay_back(tills, ledger.minted, ledger.burnt);
            written.ledger = Some(ledger);
        }
    }
    for record in vault.load(PAYROLL.0) {
        if let Some(saved) = read::<SavedPayroll>(vault, PAYROLL, &record) {
            saved.lay_back(&mut payroll);
            written.payroll = Some(saved);
        }
    }
    for record in vault.load(DEED.0) {
        let Some(saved) = read::<SavedDeed>(vault, DEED, &record) else {
            continue;
        };
        match deed_of(saved.clone()) {
            Some(deed) => {
                commands.spawn(deed);
                written.deeds.insert(record.key, saved);
            }
            // Left on the shelf: its row may yet come back.
            None => {
                warn!("no lot for the deed {}; held", record.key);
                vault.hold(DEED.0, &record.key);
            }
        }
    }
    for record in vault.load(VAULT.0) {
        if let (Ok(owner), Some(held)) = (
            record.key.parse(),
            read::<Pack<Stack>>(vault, VAULT, &record),
        ) {
            beds.lay_back_vault(owner, held.clone());
            written.vaults.insert(owner, held);
        }
    }
    for record in vault.load(CARGO.0) {
        let Some(load) = read::<Cargo>(vault, CARGO, &record) else {
            continue;
        };
        match cart::named(&record.key) {
            Some(cart) => {
                beds.lay_back_bed(cart, load.clone());
                written.cargo.insert(cart, load);
            }
            None => {
                warn!("no cart {}; held", record.key);
                vault.hold(CARGO.0, &record.key);
            }
        }
    }
    for record in vault.load(STALL.0) {
        if let (Some(at), Some(stall)) =
            (coord_of(&record.key), read::<Stall>(vault, STALL, &record))
        {
            stalls.lay_back(at.0, stall.clone());
            written.stalls.insert(at.0, stall);
        }
    }
    for record in vault.load(STOCK.0) {
        if let (Some(corner), Some(stock)) =
            (coord_of(&record.key), read::<Stock>(vault, STOCK, &record))
        {
            stocks.lay_back(corner.0, stock.clone());
            written.stocks.insert(corner.0, stock);
        }
    }
    for record in vault.load(SKILLS.0) {
        if let (Ok(player), Some(xp)) = (
            record.key.parse(),
            read::<BTreeMap<String, u64>>(vault, SKILLS, &record),
        ) {
            earned.lay_back(player, xp.clone());
            written.keyed.insert(player);
            written.skills.insert(player, xp.into_iter().collect());
        }
    }
    let kept_houses = vault.load(HOUSE.0);
    for record in &kept_houses {
        let Some(saved) = read::<SavedHouse>(vault, HOUSE, record) else {
            continue;
        };
        let lot = serde_json::from_str::<LotKey>(&record.key).ok();
        match lot.and_then(|lot| lots.houses.get(&lot)) {
            Some(house) => beds.lay_back_household(house.key(), saved.household(house)),
            None => {
                warn!("no lot for the house {}; held", record.key);
                vault.hold(HOUSE.0, &record.key);
            }
        }
    }
    for record in vault.load(BARREL.0) {
        let at = serde_json::from_str::<Vessel>(&record.key).ok();
        if let Some(goods) = read::<Pack<Stack>>(vault, BARREL, &record) {
            match at {
                Some(at) => beds.lay_back_barrel(at, goods),
                None => vault.hold(BARREL.0, &record.key),
            }
        }
    }
    if vault.load(CLOSED.0).is_empty() {
        beds.check_tools();
    }
    vault.delete(CLOSED.0, "world");

    for record in vault.load(GROWTH.0) {
        let Some(saved) = read::<SavedGrowth>(vault, GROWTH, &record) else {
            continue;
        };
        let Some(ChunkCoord(region)) = coord_of(&record.key) else {
            vault.hold(GROWTH.0, &record.key);
            continue;
        };
        if let Some(tier) = saved.tier {
            change_growth(region, tier);
            if rareicon_world::estate::grown(region).is_none_or(|site| site.tier != tier) {
                warn!("the place at {region} cannot stand as {tier:?}; held");
                vault.hold(GROWTH.0, &record.key);
                continue;
            }
        }
        places.lay_back_growth(region, saved.tier, saved.thriving, saved.waning);
        written.growth.insert(record.key, saved);
    }
    for record in vault.load(COMPANION.0) {
        let Some(saved) = read::<SavedCompanion>(vault, COMPANION, &record) else {
            continue;
        };
        match party_of(&record.key) {
            Some(place) => {
                party.0.insert(place, saved);
            }
            None => vault.hold(COMPANION.0, &record.key),
        }
    }
    let mut carts = Vec::new();
    for record in vault.load(CART.0) {
        let Some(saved) = read::<SavedCart>(vault, CART, &record) else {
            continue;
        };
        match cart::named(&record.key) {
            Some(cart) => {
                carts.push(CartPose {
                    cart,
                    at: saved.at,
                    heading: saved.heading,
                    held_by: None,
                });
                written.carts.insert(record.key, saved);
            }
            None => {
                warn!("no cart {}; held", record.key);
                vault.hold(CART.0, &record.key);
            }
        }
    }
    let parking = parking.clone();
    bevy_tasker::spawn(async move {
        // A room is no wall to `solid`, but a cart in one has no way out.
        carts.retain(|pose| !cart::solid(pose.at, None) && baked_house_at(pose.at).is_none());
        if let Ok(mut found) = parking.0.lock() {
            *found = Some(carts);
        }
    })
    .detach();

    for record in vault.load(SOWN.0) {
        let Some(saved) = read::<SavedSown>(vault, SOWN, &record) else {
            continue;
        };
        let field = coord_of(&record.key)
            .map(|ChunkCoord(low)| low)
            .filter(|low| lots.fields.contains(low))
            .filter(|_| rareicon_world::crop::of(saved.plant).is_some());
        match field {
            Some(field) => {
                commands.spawn(Sown {
                    field,
                    plant: saved.plant,
                    at: saved.at,
                    tiles: saved.tiles,
                    left: saved.left,
                    reaped: saved.reaped,
                });
                written.sown.insert(record.key, saved);
            }
            None => {
                warn!("no field for the sowing {}; held", record.key);
                vault.hold(SOWN.0, &record.key);
            }
        }
    }
    // Spawned, not made: `follow` makes it, and says what it touched.
    let mut estate = rareicon_world::estate::current().as_ref().clone();
    for record in vault.load(SWAP.0) {
        let Some(saved) = read::<SavedSwap>(vault, SWAP, &record) else {
            continue;
        };
        match saved.swap().filter(|swap| estate.check(*swap, &[]).is_ok()) {
            Some(swap) => {
                estate.apply(swap);
                commands.spawn(Swapped(swap));
                written.swaps.insert(record.key, saved);
            }
            None => {
                warn!("the swap {} no longer stands; held", record.key);
                vault.hold(SWAP.0, &record.key);
            }
        }
    }
    for record in vault.load(FALLEN.0) {
        let Some(to) = read::<RowId>(vault, FALLEN, &record) else {
            continue;
        };
        let town = serde_json::from_str::<Town>(&record.key)
            .ok()
            .filter(|town| match town {
                Town::Row(id) => settlements().iter().any(|row| row.id == *id),
                Town::Region(_) => true,
            })
            .filter(|_| faction(to).is_some());
        match town {
            Some(town) => {
                commands.spawn(Fallen { town, to });
                written.fallen.insert(record.key, to);
            }
            None => {
                warn!("no town or faction for the fall {}; held", record.key);
                vault.hold(FALLEN.0, &record.key);
            }
        }
    }
    info!(
        "reopened {} chunks, {} players, {} skills, {} deeds, {} vaults, {} carts, {} stalls, {} houses, {} places, {} companions, {} carts moved, {} fields, {} swaps, {} falls",
        chunks.len(),
        known.0.len(),
        written.skills.len(),
        written.deeds.len(),
        written.vaults.len(),
        written.cargo.len(),
        written.stalls.len(),
        kept_houses.len(),
        written.growth.len(),
        party.0.len(),
        written.carts.len(),
        written.sown.len(),
        written.swaps.len(),
        written.fallen.len(),
    );
}

fn reopen_larders(
    mut vault: ResMut<Vault>,
    mut larders: ResMut<crate::supply::Larders>,
    mut written: ResMut<Written>,
) {
    let vault = &mut *vault;
    for record in vault.load(LARDER.0) {
        if let (Some(corner), Some(larder)) = (
            coord_of(&record.key),
            read::<rareicon_world::stock::Larder>(vault, LARDER, &record),
        ) {
            larders.lay_back(corner.0, larder.clone());
            written.larders.insert(corner.0, larder);
        }
    }
}

/// After the deeds `reopen` spawned have landed: each rekeeps what is held,
/// asking what house every vessel stands in, which can lay a place out.
fn lay_back_laid(
    mut vault: ResMut<Vault>,
    mut beds: ResMut<Beds>,
    mut written: ResMut<Written>,
    lots: Res<Lots>,
    mut commands: Commands,
) {
    let vault = &mut *vault;
    for record in vault.load(LAID.0) {
        let Some(saved) = read::<SavedLaid>(vault, LAID, &record) else {
            continue;
        };
        let spot = serde_json::from_str::<Spot>(&record.key).ok();
        let Some(vessel) = spot.and_then(|spot| lots.vessel(spot)) else {
            warn!("nowhere for the barrel {}; held", record.key);
            vault.hold(LAID.0, &record.key);
            continue;
        };
        beds.lay_back_set_down(vessel, saved.owner, saved.goods);
        commands.spawn(Laid {
            vessel,
            item: saved.item,
            owner: saved.owner,
        });
        written.laid.insert(vessel, record.key);
    }
}

fn own_host(key: Option<ResMut<HostKey>>, mut vault: ResMut<Vault>) {
    let Some(mut key) = key else {
        return;
    };
    let HostKey::Minted(minted) = *key else {
        return;
    };
    let vault = &mut *vault;
    let kept = vault.load(HOST.0).into_iter().find_map(|record| {
        let hex = read::<String>(vault, HOST, &record)?;
        hex::decode(hex).ok()?.try_into().ok()
    });
    match kept {
        Some(kept) => *key = HostKey::Minted(kept),
        None => put(vault, HOST, "key", &hex::encode(minted)),
    }
}

/// Ahead of the sweep that closes: what it finds is what is kept.
fn close_up(
    mut exits: MessageReader<AppExit>,
    bodies: Query<(&Lives, &Wearing)>,
    hours: Res<Hours>,
    mut beds: ResMut<Beds>,
    mut vault: ResMut<Vault>,
) {
    if exits.read().next().is_some() {
        put_all_down(&bodies, &mut beds, hours.0);
        put(&mut vault, CLOSED, "world", &true);
    }
}

/// A corpse or a body left up a tower comes back at its home, as a new one
/// would: the storey it stood on is not rebuilt around it here. So does one
/// whose spot a data edit has since built over.
///
/// Dressed here, ahead of `vitals`: the pool is sized by what is worn, and
/// `kit_out` leaves a body that came dressed alone.
fn came_back(
    claimed: On<Add<Claim>>,
    claims: Query<(&Claim, &Health)>,
    mut known: ResMut<Known>,
    hours: Res<Hours>,
    built_over: Res<BuiltOver>,
    mut commands: Commands,
) {
    let Ok((claim, health)) = claims.get(claimed.entity) else {
        return;
    };
    let key = hex::encode(claim.0);
    let Some(character) = known.0.get_mut(&key) else {
        return;
    };
    if let Some(wearing) = &mut character.wearing {
        mothball(wearing, &mut character.bag, character.seen, hours.0);
    }
    character.seen = Some(hours.0);
    let stands = built_over.0.lock().is_ok_and(|found| !found.contains(&key));
    let mut body = commands.entity(claimed.entity);
    body.insert((character.purse, Unpacking(character.clone())));
    if let Some(wearing) = &character.wearing {
        body.insert(wearing.clone());
    }
    if character.health > 0 {
        body.insert(Health {
            current: character.health.min(health.max),
            max: health.max,
        });
        if character.storey == Storey::GROUND && stands {
            body.insert(Position(character.position));
        }
    }
}

/// A body stood still or a companion's kit unchanged since its last row leaves
/// that row's `seen` behind, so it is told again as they go.
fn left(
    gone: On<Remove<Claim>>,
    claims: Query<&Claim>,
    hours: Res<Hours>,
    mut known: ResMut<Known>,
    mut vault: ResMut<Vault>,
) {
    if let Ok(claim) = claims.get(gone.entity) {
        last_seen(claim, hours.0, &mut known, &mut vault);
    }
}

fn disbanded(
    gone: On<Remove<Companion>>,
    companions: Query<&Companion>,
    hours: Res<Hours>,
    mut party: ResMut<Party>,
    mut vault: ResMut<Vault>,
) {
    if let Ok(companion) = companions.get(gone.entity) {
        last_seen_in_party(companion, hours.0, &mut party, &mut vault);
    }
}

fn leave_off(
    mut exits: MessageReader<AppExit>,
    claims: Query<&Claim>,
    companions: Query<&Companion>,
    hours: Res<Hours>,
    (mut known, mut party): (ResMut<Known>, ResMut<Party>),
    mut vault: ResMut<Vault>,
) {
    if exits.read().next().is_none() {
        return;
    }
    for claim in &claims {
        last_seen(claim, hours.0, &mut known, &mut vault);
    }
    for companion in &companions {
        last_seen_in_party(companion, hours.0, &mut party, &mut vault);
    }
}

fn last_seen(claim: &Claim, now: WorldTime, known: &mut Known, vault: &mut Vault) {
    let key = hex::encode(claim.0);
    if let Some(character) = known.0.get_mut(&key) {
        character.seen = Some(now);
        put(vault, PLAYER, &key, character);
    }
}

fn last_seen_in_party(one: &Companion, now: WorldTime, party: &mut Party, vault: &mut Vault) {
    let place = (one.owner.0, one.slot);
    if let Some(saved) = party.0.get_mut(&place) {
        saved.seen = Some(now);
        put(vault, COMPANION, &party_key(place), saved);
    }
}

/// Raised by `enlist` as ever: this only makes it who it was. Having a bag
/// keeps `kit_out` off it, and a row with no body just waits.
fn rejoined(
    raised: On<Add<Companion>>,
    bodies: Query<(&Companion, &Health)>,
    mut party: ResMut<Party>,
    hours: Res<Hours>,
    mut commands: Commands,
) {
    let Ok((companion, health)) = bodies.get(raised.entity) else {
        return;
    };
    let Some(saved) = party.0.get_mut(&(companion.owner.0, companion.slot)) else {
        return;
    };
    mothball(&mut saved.wearing, &mut saved.bag, saved.seen, hours.0);
    saved.seen = Some(hours.0);
    let mut body = commands.entity(raised.entity);
    body.insert((
        Carrying(Pack {
            slots: saved.bag.clone(),
        }),
        saved.wearing.clone(),
        saved.stance,
        Filling(saved.mana),
    ));
    if saved.health > 0 {
        body.insert(Health {
            current: saved.health.min(health.max),
            max: health.max,
        });
    }
}

fn fill_up(mut bodies: Query<(Entity, &mut Mana, &Filling)>, mut commands: Commands) {
    for (body, mut mana, filling) in &mut bodies {
        mana.current = filling.0.min(mana.max);
        commands.entity(body).remove::<Filling>();
    }
}

/// Once there is somebody to pull one, as `crew::raise` waits.
fn park(
    players: Query<(), With<PlayerId>>,
    poses: Query<&CartPose>,
    parking: Res<Parking>,
    mut commands: Commands,
) {
    if players.is_empty() {
        return;
    }
    let Some(carts) = parking.0.lock().ok().and_then(|mut found| found.take()) else {
        return;
    };
    for pose in carts {
        if !poses.iter().any(|taken| taken.cart == pose.cart) {
            commands.spawn(pose);
        }
    }
    commands.insert_resource(Parked);
}

type Unpacked<'a> = (
    Entity,
    &'a mut Carrying,
    &'a mut Mana,
    &'a mut Rage,
    &'a Unpacking,
    Option<&'a PlayerId>,
    Option<&'a ControlledBy>,
);

/// Told as pay of nothing: `total` is what a client takes as its count.
fn unpack(
    mut bodies: Query<Unpacked<'_>>,
    earned: Res<Earned>,
    mut senders: Query<&mut MessageSender<Gathered>>,
    mut commands: Commands,
) {
    for (body, mut carrying, mut mana, mut rage, unpacking, id, link) in &mut bodies {
        carrying.0.slots = unpacking.0.bag.clone();
        mana.current = unpacking.0.mana.min(mana.max);
        rage.current = unpacking.0.rage.min(rage.max);
        commands.entity(body).remove::<Unpacking>();

        let tally = id.and_then(|id| earned.tally(id.0));
        let sender = link.and_then(|link| senders.get_mut(link.owner).ok());
        if let (Some(tally), Some(mut sender)) = (tally, sender) {
            for (skill, total) in &tally.xp {
                sender.send::<GameChannel>(Gathered {
                    skill: skill.clone(),
                    xp: 0,
                    total: *total,
                    items: Vec::new(),
                    at: Vec2::ZERO,
                });
            }
        }
    }
}

/// Ahead of `ground::tell`, which settles what changed.
fn keep_ground(ground: Res<Ground>, mut vault: ResMut<Vault>) {
    for coord in ground.changed() {
        let key = chunk_key(coord);
        match ground.chunk(coord) {
            Some(bucket) => put(
                &mut vault,
                CHUNK,
                &key,
                &Chunk::of(bucket, ground.things(coord)),
            ),
            None => vault.delete(CHUNK.0, &key),
        }
    }
}

fn keep_clock(hours: Res<Hours>, mut vault: ResMut<Vault>) {
    put(&mut vault, CLOCK, "world", &hours.0);
}

type Moved = Or<(
    Changed<Position>,
    Changed<Storey>,
    Changed<Health>,
    Changed<Purse>,
    Changed<Carrying>,
    Changed<Wearing>,
    Changed<Mana>,
    Changed<Rage>,
)>;

type Saved<'a> = (
    &'a Claim,
    &'a PlayerName,
    &'a Position,
    &'a Storey,
    &'a Health,
    &'a Purse,
    &'a Carrying,
    &'a Mana,
    &'a Rage,
    Option<&'a Wearing>,
);

fn keep_bodies(
    bodies: Query<Saved<'_>, (Moved, Without<Unpacking>)>,
    mut known: ResMut<Known>,
    hours: Res<Hours>,
    mut vault: ResMut<Vault>,
) {
    for (claim, name, position, storey, health, purse, carrying, mana, rage, wearing) in &bodies {
        let key = hex::encode(claim.0);
        let character = Character {
            name: name.0.clone(),
            position: position.0,
            storey: *storey,
            health: health.current,
            purse: *purse,
            bag: carrying.0.slots.clone(),
            mana: mana.current,
            rage: rage.current,
            wearing: wearing.cloned(),
            seen: Some(hours.0),
        };
        put(&mut vault, PLAYER, &key, &character);
        known.0.insert(key, character);
    }
}

type Tended = Or<(
    Changed<Carrying>,
    Changed<Wearing>,
    Changed<Stance>,
    Changed<Health>,
)>;

type Follower<'a> = (
    &'a Companion,
    &'a Carrying,
    &'a Wearing,
    &'a Stance,
    &'a Health,
    &'a Mana,
);

/// Put, never deleted: `disband` takes a party away whenever its owner goes.
fn keep_party(
    party: Query<Follower<'_>, (Tended, Without<Filling>)>,
    keyed: Query<&PlayerId, With<Claim>>,
    mut kept: ResMut<Party>,
    mut written: ResMut<Written>,
    hours: Res<Hours>,
    mut vault: ResMut<Vault>,
) {
    written.keyed.extend(keyed.iter().map(|id| id.0));
    for (companion, carrying, wearing, stance, health, mana) in &party {
        if !written.keyed.contains(&companion.owner.0) {
            continue;
        }
        let place = (companion.owner.0, companion.slot);
        let saved = SavedCompanion {
            bag: carrying.0.slots.clone(),
            wearing: wearing.clone(),
            stance: *stance,
            health: health.current,
            mana: mana.current,
            seen: Some(hours.0),
        };
        put(&mut vault, COMPANION, &party_key(place), &saved);
        kept.0.insert(place, saved);
    }
}

/// A generated field's sowing goes with its place, as its stores do.
#[allow(clippy::too_many_arguments)]
fn keep_changes(
    carts: Query<&CartPose>,
    sown: Query<&Sown>,
    swapped: Query<&Swapped>,
    fallen: Query<&Fallen>,
    parked: Option<Res<Parked>>,
    lots: Res<Lots>,
    mut written: ResMut<Written>,
    mut vault: ResMut<Vault>,
) {
    let written = &mut *written;
    if parked.is_some() {
        keep_each(
            &mut vault,
            CART,
            &mut written.carts,
            carts.iter().filter_map(|pose| {
                let saved = SavedCart {
                    at: pose.at,
                    heading: pose.heading,
                };
                Some((cart::name(pose.cart)?, saved))
            }),
        );
    }
    keep_each(
        &mut vault,
        SOWN,
        &mut written.sown,
        sown.iter()
            .filter(|sowing| lots.fields.contains(&sowing.field))
            .map(|sowing| {
                let saved = SavedSown {
                    plant: sowing.plant,
                    at: sowing.at,
                    tiles: sowing.tiles,
                    left: sowing.left,
                    reaped: sowing.reaped,
                };
                (chunk_key(ChunkCoord(sowing.field)), saved)
            }),
    );
    keep_each(
        &mut vault,
        SWAP,
        &mut written.swaps,
        swapped.iter().filter_map(|made| SavedSwap::of(made.0)),
    );
    keep_each(
        &mut vault,
        FALLEN,
        &mut written.fallen,
        fallen
            .iter()
            .filter_map(|fell| Some((key_of(&fell.town)?, fell.to))),
    );
}

/// What moved since `written`, put; what has gone, deleted.
fn keep_each<T: Serialize + PartialEq>(
    vault: &mut Vault,
    scope: Scope,
    written: &mut HashMap<String, T>,
    now: impl Iterator<Item = (String, T)>,
) {
    let now: HashMap<String, T> = now.collect();
    for (key, value) in &now {
        if written.get(key) != Some(value) {
            put(vault, scope, key, value);
        }
    }
    for key in written.keys().filter(|key| !now.contains_key(*key)) {
        vault.delete(scope.0, key);
    }
    *written = now;
}

/// [`keep_each`] for the big stores, on the frame thread: looked at where they
/// lie, and nothing cloned or named but what moved.
fn keep_held<'a, K, T, I>(
    vault: &mut Vault,
    scope: Scope,
    written: &mut HashMap<K, T>,
    now: impl Fn() -> I,
    name: impl Fn(K) -> Option<String>,
) where
    K: Copy + Eq + Hash,
    T: Serialize + PartialEq + Clone + 'a,
    I: Iterator<Item = (K, &'a T)>,
{
    let mut held = 0;
    for (key, value) in now() {
        held += 1;
        if written.get(&key) != Some(value) {
            if let Some(name) = name(key) {
                put(vault, scope, &name, value);
            }
            written.insert(key, value.clone());
        }
    }
    if held != written.len() {
        let stands: HashSet<K> = now().map(|(key, _)| key).collect();
        written.retain(|key, _| {
            let kept = stands.contains(key);
            if let (false, Some(name)) = (kept, name(*key)) {
                vault.delete(scope.0, &name);
            }
            kept
        });
    }
}

/// From what moved rather than by comparing: a look restamps goods nothing
/// moved in, and every store looked at would differ from its row.
fn keep_households(
    beds: &mut Beds,
    laid: &Query<&Laid>,
    lots: &Lots,
    written: &mut HashMap<Vessel, String>,
    vault: &mut Vault,
) {
    let (moved, mut unsaved) = beds.take_moved();
    let standing: HashMap<Vessel, &Laid> = laid.iter().map(|laid| (laid.vessel, laid)).collect();
    for at in &moved {
        if standing.contains_key(at) {
            continue;
        }
        if let Some(house) = baked_house_at(at.middle()) {
            unsaved.insert(house.key(), house);
        } else if lots.ground.contains(at)
            && let (Some(goods), Some(key)) = (beds.goods_at(*at), key_of(at))
        {
            put(vault, BARREL, &key, goods);
        }
    }
    for (key, house) in unsaved {
        let Some(lot) = lots.numbered.get(&key.id).and_then(key_of) else {
            continue;
        };
        let saved = SavedHouse::of(&house, beds.household(&house));
        put(vault, HOUSE, &lot, &saved);
    }
    for (at, laid) in &standing {
        if written.contains_key(at) && !moved.contains(at) {
            continue;
        }
        let key = written.get(at).cloned();
        let Some(key) = key.or_else(|| key_of(&lots.spot(*at))) else {
            continue;
        };
        let saved = SavedLaid {
            item: laid.item,
            owner: laid.owner,
            goods: beds.goods_at(*at).cloned().unwrap_or_default(),
        };
        put(vault, LAID, &key, &saved);
        written.insert(*at, key);
    }
    written.retain(|at, key| {
        let stands = standing.contains_key(at);
        if !stands {
            vault.delete(LAID.0, key);
        }
        stands
    });
}

#[allow(clippy::too_many_arguments)]
fn keep_stores(
    deeds: Query<Ref<Deed>>,
    keyed: Query<&PlayerId, With<Claim>>,
    laid: Query<&Laid>,
    earned: Res<Earned>,
    (purses, payroll): (Res<Purses>, Res<crate::wages::Payroll>),
    mut beds: ResMut<Beds>,
    (stalls, stocks): (Res<Stalls>, Res<Stocks>),
    places: Res<Places>,
    lots: Res<Lots>,
    mut written: ResMut<Written>,
    mut vault: ResMut<Vault>,
) {
    let written = &mut *written;
    keep_households(&mut beds, &laid, &lots, &mut written.laid, &mut vault);
    keep_each(
        &mut vault,
        GROWTH,
        &mut written.growth,
        places.growth().map(|(region, tier, thriving, waning)| {
            let saved = SavedGrowth {
                tier,
                thriving,
                waning,
            };
            (chunk_key(ChunkCoord(region)), saved)
        }),
    );
    let had = written.keyed.len();
    written.keyed.extend(keyed.iter().map(|id| id.0));
    if earned.is_changed() || written.keyed.len() != had {
        let kept = &written.keyed;
        keep_held(
            &mut vault,
            SKILLS,
            &mut written.skills,
            || {
                earned
                    .tallies()
                    .filter(|(player, _)| kept.contains(player))
                    .map(|(player, tally)| (player, &tally.xp))
            },
            |player| Some(player.to_string()),
        );
    }
    // Counted too: a deed gone leaves nothing changed to find.
    if deeds.iter().count() != written.deeds.len() || deeds.iter().any(|deed| deed.is_changed()) {
        keep_each(
            &mut vault,
            DEED,
            &mut written.deeds,
            deeds.iter().filter_map(|deed| {
                let saved = lots.deed(&deed)?;
                Some((deed_key(&saved)?, saved))
            }),
        );
    }
    keep_held(
        &mut vault,
        VAULT,
        &mut written.vaults,
        || beds.vaults(),
        |owner| Some(owner.to_string()),
    );
    keep_held(
        &mut vault,
        CARGO,
        &mut written.cargo,
        || beds.beds(),
        cart::name,
    );
    if stalls.is_changed() {
        keep_held(
            &mut vault,
            STALL,
            &mut written.stalls,
            || stalls.all(),
            |at| Some(chunk_key(ChunkCoord(at))),
        );
    }
    if stocks.is_changed() {
        keep_held(
            &mut vault,
            STOCK,
            &mut written.stocks,
            || stocks.all(),
            |corner| Some(chunk_key(ChunkCoord(corner))),
        );
    }
    if purses.is_changed() {
        let (tills, minted, burnt) = purses.kept();
        let ledger = Ledger {
            tills: tills
                .into_iter()
                .filter_map(|(till, purse)| Some((lots.till(till)?, purse)))
                .collect(),
            minted,
            burnt,
        };
        if written.ledger.as_ref() != Some(&ledger) {
            put(&mut vault, TILLS, "all", &ledger);
            written.ledger = Some(ledger);
        }
    }
    if payroll.is_changed() {
        let saved = SavedPayroll::of(&payroll);
        if written.payroll.as_ref() != Some(&saved) {
            put(&mut vault, PAYROLL, "all", &saved);
            written.payroll = Some(saved);
        }
    }
}

fn keep_larders(
    larders: Res<crate::supply::Larders>,
    mut written: ResMut<Written>,
    mut vault: ResMut<Vault>,
) {
    if larders.is_changed() {
        keep_held(
            &mut vault,
            LARDER,
            &mut written.larders,
            || larders.all(),
            |corner| Some(chunk_key(ChunkCoord(corner))),
        );
    }
}

fn reopen_warrants(
    time: Res<Time>,
    mut vault: ResMut<Vault>,
    mut warrants: ResMut<crate::thievery::Warrants>,
    mut written: ResMut<Written>,
) {
    let vault = &mut *vault;
    for record in vault.load(WARRANTS.0) {
        if let Some(saved) = read::<Vec<crate::thievery::SavedWarrant>>(vault, WARRANTS, &record) {
            warrants.lay_back(&saved, time.elapsed_secs());
            written.warrants = saved;
        }
    }
}

/// Only a keyed player's names, or one kept before: a keyless one's number
/// is its connection's, and `keyed` holds only who is online or has skills.
fn keep_warrants(
    time: Res<Time>,
    warrants: Res<crate::thievery::Warrants>,
    mut written: ResMut<Written>,
    mut vault: ResMut<Vault>,
) {
    let written = &mut *written;
    let had: HashSet<u64> = written
        .warrants
        .iter()
        .map(|saved| saved.player())
        .collect();
    let kept = warrants.kept(time.elapsed_secs(), |player| {
        written.keyed.contains(&player) || had.contains(&player)
    });
    if kept != written.warrants {
        put(&mut vault, WARRANTS, "all", &kept);
        written.warrants = kept;
    }
}

fn reopen_quests(
    mut vault: ResMut<Vault>,
    mut journals: ResMut<Journals>,
    mut written: ResMut<Written>,
) {
    let vault = &mut *vault;
    for record in vault.load(QUESTS.0) {
        let Ok(player) = record.key.parse::<u64>() else {
            continue;
        };
        let log = if record.version == QUESTS_BY_INDEX.1 {
            vault.copy_before_changing(&format!("before-{}-{}", QUESTS.0, QUESTS.1));
            read::<Journal>(vault, QUESTS_BY_INDEX, &record).map(|mut journal| {
                journal.mend(quest);
                let log = journal.kept(quest);
                put(vault, QUESTS, &record.key, &log);
                log
            })
        } else {
            read::<QuestLog>(vault, QUESTS, &record)
        };
        let Some(log) = log else {
            continue;
        };
        let journal = Journal::restored(&log, quest);
        journals.0.insert(player, journal.clone());
        written.quests.insert(player, journal);
    }
}

fn keep_quests(journals: Res<Journals>, mut written: ResMut<Written>, mut vault: ResMut<Vault>) {
    if journals.is_changed() {
        let Written { quests, keyed, .. } = &mut *written;
        keep_players(&mut vault, QUESTS, quests, keyed, &journals.0, |journal| {
            journal.kept(quest)
        });
    }
}

fn reopen_talk(
    lines: Option<Res<Lines>>,
    mut vault: ResMut<Vault>,
    mut memories: ResMut<Memories>,
    mut written: ResMut<Written>,
) {
    let Some(lines) = lines else {
        return;
    };
    let vault = &mut *vault;
    for record in vault.load(TALK.0) {
        let (Ok(player), Some(kept)) = (
            record.key.parse::<u64>(),
            read::<bevy_kbve_dialogue::Kept>(vault, TALK, &record),
        ) else {
            continue;
        };
        let memory = bevy_kbve_dialogue::Memory::restored(&lines.book, &kept);
        memories.0.insert(player, memory.clone());
        written.talk.insert(player, memory);
    }
}

fn keep_talk(
    lines: Option<Res<Lines>>,
    memories: Res<Memories>,
    mut written: ResMut<Written>,
    mut vault: ResMut<Vault>,
) {
    if let Some(lines) = lines
        && memories.is_changed()
    {
        let Written { talk, keyed, .. } = &mut *written;
        keep_players(&mut vault, TALK, talk, keyed, &memories.0, |memory| {
            memory.kept(&lines.book)
        });
    }
}

/// What moved of `now`, put as `saved` has it: only a keyed player's, or one
/// kept before, as [`keep_warrants`] keeps names.
fn keep_players<T: PartialEq + Clone, S: Serialize>(
    vault: &mut Vault,
    scope: Scope,
    written: &mut HashMap<u64, T>,
    keyed: &HashSet<u64>,
    now: &bevy::platform::collections::HashMap<u64, T>,
    saved: impl Fn(&T) -> S,
) {
    for (player, value) in now {
        let had = written.get(player);
        if had == Some(value) || (had.is_none() && !keyed.contains(player)) {
            continue;
        }
        put(vault, scope, &player.to_string(), &saved(value));
        written.insert(*player, value.clone());
    }
}

fn reopen_rents(
    mut vault: ResMut<Vault>,
    mut rents: ResMut<crate::rents::Rents>,
    mut keyed: ResMut<crate::rents::Keyed>,
    known: Res<Known>,
    mut written: ResMut<Written>,
) {
    let players = known.0.keys().filter_map(|key| hex::decode(key).ok());
    let players = players.filter_map(|key| PlayerKey::try_from(key).ok());
    keyed.0.extend(players.map(|key| seed_of(&key)));
    let vault = &mut *vault;
    for record in vault.load(RENTS.0) {
        if let Some(saved) = read::<SavedRents>(vault, RENTS, &record) {
            rents.lay_back(saved.next, saved.owed.clone());
            rents.lay_back_takings(saved.takings.clone());
            written.rents = Some(saved);
        }
    }
}

/// In the sweep that keeps bodies and tills, so a rent paid is never kept on
/// one side alone.
fn keep_rents(
    rents: Res<crate::rents::Rents>,
    mut written: ResMut<Written>,
    mut vault: ResMut<Vault>,
) {
    if !rents.is_changed() {
        return;
    }
    let (next, owed) = rents.kept();
    let saved = SavedRents {
        next,
        owed,
        takings: rents.kept_takings(),
    };
    if written.rents.as_ref() != Some(&saved) {
        put(&mut vault, RENTS, "all", &saved);
        written.rents = Some(saved);
    }
}

fn stands_on_ground(at: Vec2) -> bool {
    walkable_at(at / rareicon_world::TILE_SIZE as f32)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bevy::ecs::schedule::{InternedSystemSet, SystemKey};
    use bevy::ecs::system::RunSystemOnce;
    use lightyear::prelude::{NetworkTarget, PeerId, PredictionTarget, RemoteId, RoomAllocator};
    use mmorpg_net::dim2::Velocity;
    use rareicon_world::generated::Grew;
    use rareicon_world::items::{Item, Wardrobe};
    use rareicon_world::make;

    use super::*;
    use crate::thievery::Warrants;
    use crate::vault::{Memory, VaultPlugin};

    const KEY: [u8; 16] = [7; 16];
    const TEST: Scope = Scope::first("t");

    fn opened(shelf: &Arc<Memory>) -> App {
        opened_with(shelf, |_| {})
    }

    fn opened_with(shelf: &Arc<Memory>, also: impl FnOnce(&mut App)) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Vault::new(shelf.clone()))
            .init_resource::<Hours>()
            .init_resource::<Ground>()
            .init_resource::<Purses>()
            .init_resource::<Beds>()
            .init_resource::<Stalls>()
            .init_resource::<Earned>()
            .init_resource::<Places>()
            .add_plugins((VaultPlugin, SavingPlugin));
        also(&mut app);
        app.update();
        app
    }

    fn shut(mut app: App) {
        app.world_mut().write_message(AppExit::Success);
        app.update();
    }

    fn body(app: &mut App, at: Vec2, coins: u64) -> Entity {
        app.world_mut()
            .spawn((
                PlayerName("ash".into()),
                Position(at),
                Storey::GROUND,
                Health::full(450),
                Purse(coins),
                Carrying(Pack::default()),
                Mana::full(600),
                Rage::empty(1000),
                Claim(KEY),
            ))
            .id()
    }

    #[test]
    fn a_stall_front_far_from_the_origin_still_stands() {
        let front = Vec2::new(7656.0, 10832.0);
        assert!(
            !walkable_at(front),
            "the spot no longer tells pixels from tiles"
        );
        assert!(stands_on_ground(front));
    }

    #[test]
    fn a_host_nobody_vouched_for_is_who_they_were_and_steam_s_is_left_be() {
        let shelf = Arc::new(Memory::default());
        let first = HostKey::Minted([1; 16]);
        shut(opened_with(&shelf, |app| {
            app.insert_resource(first);
        }));
        let again = opened_with(&shelf, |app| {
            app.insert_resource(HostKey::Minted([2; 16]));
        });
        assert_eq!(*again.world().resource::<HostKey>(), first);
        shut(again);

        let steam = opened_with(&shelf, |app| {
            app.insert_resource(HostKey::Steam(9));
        });
        assert_eq!(*steam.world().resource::<HostKey>(), HostKey::Steam(9));
    }

    #[test]
    fn the_hour_goes_on_from_where_it_stopped() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        app.world_mut().resource_mut::<Hours>().0.elapsed = 12_345.0;
        shut(app);

        let again = opened(&shelf);
        let elapsed = again.world().resource::<Hours>().0.elapsed;
        assert!(elapsed >= 12_345.0);
    }

    /// A worker paid short is still owed after a restart, still walked out,
    /// and the day wages are settled to is the one the world closed on.
    #[test]
    fn what_a_worker_is_owed_outlasts_the_world() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let owed = rareicon_world::wages::Owed {
            copper: 17,
            short: 2,
            out: true,
        };
        let worker = (RowId::of("rareford"), 3);
        app.world_mut()
            .resource_mut::<crate::wages::Payroll>()
            .lay_back(Some(42), vec![(worker, owed)]);
        app.update();
        shut(app);

        let again = opened(&shelf);
        assert_eq!(
            again.world().resource::<crate::wages::Payroll>().kept(),
            (Some(42), vec![(worker, owed)])
        );
    }

    /// Rent earned with its holder away outlasts a restart, is paid as they
    /// join, and no later restart pays it again; a keyless holder earns none.
    #[test]
    fn rent_earned_while_away_is_paid_once_across_restarts() {
        use rareicon_world::treasury::rent;

        let holder = PlayerId(seed_of(&KEY));
        let shelf = Arc::new(Memory::default());
        let open = || {
            opened_with(&shelf, |app| {
                app.add_plugins(crate::rents::RentsPlugin);
            })
        };
        let look = |app: &mut App| {
            for _ in 0..crate::wages::LOOKS_EVERY {
                app.world_mut().run_schedule(FixedFirst);
            }
        };
        let joined = |app: &mut App| {
            let back = body(app, Vec2::ZERO, 0);
            app.world_mut().entity_mut(back).insert(holder);
            settle(app);
            look(app);
            settle(app);
            app.world().get::<Purse>(back).unwrap().0
        };
        let waiting = |app: &App| app.world().resource::<crate::rents::Rents>().kept().1;

        let mut app = open();
        body(&mut app, Vec2::ZERO, 250);
        let mut homes = rareicon_world::homes::for_sale();
        for holder in [holder.0, 10] {
            app.world_mut().spawn(Deed {
                holding: Holding::House(homes.next().unwrap().id),
                holder,
            });
        }
        look(&mut app);
        app.update();
        shut(app);

        let mut away = open();
        away.world_mut().resource_mut::<Hours>().0.elapsed += rareicon_world::clock::DAY_SECONDS;
        look(&mut away);
        let owed = vec![(holder.0, rent())];
        assert_eq!(waiting(&away), owed);
        shut(away);

        let mut back = open();
        assert_eq!(waiting(&back), owed, "lost over the restart");
        assert_eq!(joined(&mut back), 250 + rent());
        shut(back);

        let mut again = open();
        assert!(waiting(&again).is_empty(), "owed twice");
        assert_eq!(joined(&mut again), 250 + rent(), "paid twice or lost");
    }

    /// A stall's day sold while its owner is away is as it was after a
    /// restart, goods, purses and takings together, and is paid once.
    #[test]
    fn takings_while_away_are_settled_once_across_restarts() {
        use crate::takings::tests::{bread, left_in, stocked};

        let holder = PlayerId(seed_of(&KEY));
        let shelf = Arc::new(Memory::default());
        let open = || {
            opened_with(&shelf, |app| {
                app.add_plugins(crate::rents::RentsPlugin);
            })
        };
        let look = |app: &mut App| app.world_mut().run_schedule(FixedFirst);
        let house = rareicon_world::homes::for_sale().next().unwrap();

        let mut app = open();
        body(&mut app, Vec2::ZERO, 250);
        app.world_mut().spawn(Deed {
            holding: Holding::House(house.id),
            holder: holder.0,
        });
        let now = app.world().resource::<Hours>().0;
        let stall = {
            let mut beds = app.world_mut().resource_mut::<Beds>();
            beds.held(house.id, holder.0);
            let kind = rareicon_world::items::item::MARKET_STALL;
            let ware = (bread(), 12);
            stocked(&mut beds, (&house, holder.0), kind, ware, now)
        };
        app.world_mut().spawn(stall);
        look(&mut app);
        app.update();
        shut(app);

        let stands = |app: &App| {
            let world = app.world();
            let purses = world.resource::<Purses>();
            let takings = world.resource::<crate::rents::Rents>().kept_takings();
            let left = left_in(world.resource::<Beds>(), stall.vessel, bread());
            (left, takings, purses.total(), purses.minted())
        };
        let mut away = open();
        away.world_mut().resource_mut::<Hours>().0.elapsed += rareicon_world::clock::DAY_SECONDS;
        look(&mut away);
        let sold = stands(&away);
        let took = u64::from(12 - sold.0) * rareicon_world::takings::asks(bread());
        assert!(took > 0, "nothing sold");
        assert_eq!(sold.1, vec![(holder.0, took)]);
        look(&mut away);
        assert_eq!(stands(&away), sold, "sold twice in a day");
        shut(away);

        let rent = rareicon_world::treasury::rent();
        for _ in 0..2 {
            let mut back = open();
            look(&mut back);
            assert!(stands(&back).0 == sold.0, "the day sold again");
            let who = body(&mut back, Vec2::ZERO, 0);
            back.world_mut().entity_mut(who).insert(holder);
            settle(&mut back);
            settle(&mut back);
            let purse = back.world().get::<Purse>(who).unwrap().0;
            assert_eq!(purse, 250 + rent + took, "paid twice or lost");
            assert_eq!(stands(&back), (sold.0, vec![], sold.2, sold.3));
            shut(back);
        }
    }

    #[test]
    fn a_rents_row_from_before_stalls_is_read() {
        let old: SavedRents = serde_json::from_str(r#"{"next":4,"owed":[[7,5]]}"#).unwrap();
        assert_eq!((old.next, old.owed), (Some(4), vec![(7, 5)]));
        assert!(old.takings.is_empty());
    }

    /// A save from before rent owes the day its first tick closes, and only it.
    #[test]
    fn a_save_from_before_rent_owes_the_day_its_first_tick_closes() {
        use mmorpg_net::dim2::{HeldHour, Now};
        use rareicon_world::clock::DAY_SECONDS;
        use rareicon_world::treasury::{rent, rent_keeps};

        let holder = PlayerId(seed_of(&KEY));
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        body(&mut app, Vec2::ZERO, 0);
        app.world_mut().spawn(Deed {
            holding: Holding::House(rareicon_world::homes::for_sale().next().unwrap().id),
            holder: holder.0,
        });
        app.world_mut().resource_mut::<Hours>().0.elapsed = DAY_SECONDS - 0.01;
        app.update();
        shut(app);

        let mut again = opened_with(&shelf, |app| {
            app.add_plugins(crate::rents::RentsPlugin)
                .init_resource::<Now>()
                .add_systems(FixedFirst, crate::hours::advance);
        });
        let kept = |app: &App| app.world().resource::<crate::rents::Rents>().kept();
        assert_eq!(kept(&again), (None, vec![]), "a save from before rent");
        let mut turned = again.world().resource::<Hours>().0;
        assert_eq!(turned.day(), 0);
        turned.elapsed = DAY_SECONDS + 0.01;
        again.insert_resource(HeldHour(turned));
        again.world_mut().run_schedule(FixedFirst);
        let day = rent().min(rent_keeps());
        assert_eq!(kept(&again), (Some(1), vec![(holder.0, day)]));
        again.world_mut().run_schedule(FixedFirst);
        assert_eq!(kept(&again).1, vec![(holder.0, day)], "owed twice");
    }

    #[test]
    fn a_store_drawn_on_is_as_short_after_a_restart() {
        use rareicon_world::stock::STORE_HOLDS;

        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let corner = IVec2::new(-41, 17);
        let now = app.world().resource::<Hours>().0;
        let mut stocks = app.world_mut().resource_mut::<Stocks>();
        stocks.lay_back(corner, Stock::full(STORE_HOLDS, now));
        assert_eq!(
            stocks
                .of(corner, now, STORE_HOLDS)
                .take(5, STORE_HOLDS, now),
            5
        );
        app.update();
        shut(app);

        let mut again = opened(&shelf);
        let mut stocks = again.world_mut().resource_mut::<Stocks>();
        assert_eq!(
            stocks.of(corner, now, STORE_HOLDS).now(STORE_HOLDS, now),
            STORE_HOLDS - 5
        );
    }

    #[test]
    fn a_felled_tree_is_still_gone() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let tile = IVec2::new(-70, 33);
        app.world_mut().resource_mut::<Ground>().remove(tile, 4);
        app.update();
        shut(app);

        let again = opened(&shelf);
        assert_eq!(again.world().resource::<Ground>().removed_on(tile), Some(4));
    }

    #[test]
    fn a_player_comes_back_with_their_purse_and_bag_where_they_stood() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let was = body(&mut app, Vec2::new(40.0, 80.0), 250);
        app.update();
        let stack = Stack::new(Item::Thing(kbve_registry::item::DAISY), 3);
        app.world_mut().get_mut::<Carrying>(was).unwrap().0.slots[2] = Some(stack);
        app.update();
        shut(app);

        let mut again = opened(&shelf);
        let back = body(&mut again, Vec2::ZERO, 0);
        again.update();
        let world = again.world();
        assert_eq!(world.get::<Purse>(back), Some(&Purse(250)));
        assert_eq!(
            world.get::<Position>(back).unwrap().0,
            Vec2::new(40.0, 80.0)
        );
        assert_eq!(world.get::<Carrying>(back).unwrap().0.slots[2], Some(stack));
    }

    const FOUND: WorldTime = WorldTime { elapsed: 1_000.0 };

    /// A body in a sword and a shirt, both stamped as the world opens.
    fn geared(app: &mut App) -> Entity {
        app.world_mut().resource_mut::<Hours>().0 = FOUND;
        let who = body(app, Vec2::new(40.0, 80.0), 0);
        let mut kit = Wardrobe::of(vec![
            Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN),
            Garb::new(Slot::Shirt, 1, 0),
        ]);
        kit.stamp(FOUND);
        app.world_mut().entity_mut(who).insert(Wearing(kit));
        app.world_mut().run_system_once(keep_bodies).unwrap();
        who
    }

    fn left_of(app: &App, who: Entity, slot: Slot) -> f32 {
        let now = app.world().resource::<Hours>().0;
        let kit = &app.world().get::<Wearing>(who).unwrap().0;
        kit.get(slot)
            .unwrap()
            .left(rareicon_world::wear::Where::Worn, now)
    }

    #[test]
    fn gear_wears_while_its_owner_plays_and_not_while_they_are_gone() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let was = geared(&mut app);
        app.world_mut().resource_mut::<Hours>().0 = WorldTime::from_days(1.7);
        let shirt = left_of(&app, was, Slot::Shirt);
        assert!(shirt < 0.8, "a day on the body wore nothing");
        // Nothing of the body has changed since its row: leaving says when.
        app.world_mut().despawn(was);
        shut(app);

        let mut again = opened(&shelf);
        again.world_mut().resource_mut::<Hours>().0 = WorldTime::from_days(2_000.0);
        let back = body(&mut again, Vec2::ZERO, 0);
        again.world_mut().flush();
        assert!((left_of(&again, back, Slot::Shirt) - shirt).abs() < 0.01);
        assert!(left_of(&again, back, Slot::Sword) > 0.99);
        // In and out again before a sweep.
        again.world_mut().despawn(back);
        again.world_mut().resource_mut::<Hours>().0 = WorldTime::from_days(4_000.0);
        let back = body(&mut again, Vec2::ZERO, 0);
        again.world_mut().flush();
        assert!((left_of(&again, back, Slot::Shirt) - shirt).abs() < 0.01);
    }

    #[test]
    fn a_world_shut_on_a_player_keeps_when_they_were_there() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        geared(&mut app);
        app.world_mut().resource_mut::<Hours>().0 = WorldTime::from_days(1.0);
        shut(app);
        let mut vault = Vault::new(shelf.clone());
        let row = vault.load(PLAYER.0).remove(0);
        let saved = read::<Character>(&mut vault, PLAYER, &row).unwrap();
        assert_eq!(saved.seen, Some(WorldTime::from_days(1.0)));
    }

    #[test]
    fn a_row_from_before_absence_was_kept_is_made_good_once() {
        let now = WorldTime::from_days(3_000.0);
        let worn = |slot, pick| {
            let mut garb = Garb::new(slot, pick, 0);
            garb.worn = Stamp {
                milli: 390_000,
                since: 5,
            };
            garb
        };
        let mut wearing = Wearing(Wardrobe::of(vec![worn(Slot::Axe, 1)]));
        mothball(&mut wearing, &mut [], None, now);
        assert_eq!(wearing.0.get(Slot::Axe).unwrap().worn, Stamp::NEW);
        assert_eq!(
            wearing.0.get(Slot::Sword),
            Some(Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN))
        );

        // A sword put away is not a sword lost, nor is one broken in play.
        let mut bag = [Some(Stack::new(Item::Garb(worn(Slot::Sword, 2)), 1))];
        let mut wearing = Wearing(Wardrobe::default());
        mothball(&mut wearing, &mut bag, None, now);
        assert_eq!(wearing.0.get(Slot::Sword), None);
        mothball(&mut wearing, &mut [], Some(now), now);
        assert_eq!(wearing.0.get(Slot::Sword), None);
    }

    #[test]
    fn a_deed_outlasts_the_world() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let house = *house_keys().keys().next().expect("a row raises a house");
        let kept = Deed {
            holding: Holding::House(house),
            holder: 9,
        };
        app.world_mut().spawn(kept);
        shut(app);

        let mut again = opened(&shelf);
        let world = again.world_mut();
        let found: Vec<Deed> = world.query::<&Deed>().iter(world).copied().collect();
        assert_eq!(found, vec![kept]);
    }

    #[test]
    fn a_deed_to_a_cart_outlasts_the_world() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let kept = Deed {
            holding: Holding::Cart(CartId(0)),
            holder: 9,
        };
        app.world_mut().spawn(kept);
        shut(app);

        let mut again = opened(&shelf);
        let world = again.world_mut();
        let found: Vec<Deed> = world.query::<&Deed>().iter(world).copied().collect();
        assert_eq!(found, vec![kept]);
    }

    #[test]
    fn what_has_gone_is_deleted_and_what_stood_still_is_not_written() {
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        let mut written = HashMap::new();
        let both = [("a".to_string(), 1), ("b".to_string(), 2)];
        keep_each(&mut vault, TEST, &mut written, both.into_iter());
        vault.flush();
        assert_eq!(vault.load("t").len(), 2);

        keep_each(
            &mut vault,
            TEST,
            &mut written,
            [("a".to_string(), 1)].into_iter(),
        );
        assert_eq!(vault.waiting.len(), 1, "only the delete waits");
        vault.flush();
        assert_eq!(vault.load("t").len(), 1);
    }

    #[test]
    fn a_big_store_writes_what_moved_and_deletes_what_has_gone() {
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        let mut written = HashMap::new();
        let name = |key: u64| Some(key.to_string());
        let both = [(1, 10), (2, 20)];
        keep_held(
            &mut vault,
            TEST,
            &mut written,
            || both.iter().map(|(key, value)| (*key, value)),
            name,
        );
        vault.flush();
        assert_eq!(vault.load("t").len(), 2);

        let one = [(1, 10)];
        keep_held(
            &mut vault,
            TEST,
            &mut written,
            || one.iter().map(|(key, value)| (*key, value)),
            name,
        );
        assert_eq!(vault.waiting.len(), 1, "only the delete waits");
        vault.flush();
        assert_eq!(vault.load("t").len(), 1);
    }

    #[test]
    fn a_vault_and_a_cart_keep_what_is_in_them() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let stack = Stack::new(Item::Thing(kbve_registry::item::DAISY), 3);
        let mut held = Pack::<Stack>::default();
        held.slots[1] = Some(stack);
        let mut beds = app.world_mut().resource_mut::<Beds>();
        beds.lay_back_vault(9, held.clone());
        beds.lay_back_bed(
            CartId(2),
            Cargo {
                owner: Some(9),
                goods: held.clone(),
            },
        );
        shut(app);

        let again = opened(&shelf);
        let beds = again.world().resource::<Beds>();
        assert_eq!(beds.vaults().next(), Some((9, &held)));
        assert_eq!(beds.beds().next().unwrap().1.owner, Some(9));
    }

    #[test]
    fn a_shops_till_is_kept_and_a_generated_households_is_not() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let shop = Till::Shop(IVec2::new(3, 4));
        let household = Till::House(rareicon_world::structures::HouseKey {
            id: 1,
            region: Some(IVec2::ONE),
        });
        app.world_mut().resource_mut::<Purses>().lay_back(
            vec![(shop, Purse(77)), (household, Purse(5))],
            100,
            2,
        );
        shut(app);

        let again = opened(&shelf);
        let (tills, minted, burnt) = again.world().resource::<Purses>().kept();
        assert_eq!(tills, vec![(shop, Purse(77))]);
        assert_eq!((minted, burnt), (100, 2 + 5));
    }

    #[test]
    fn a_generated_households_float_does_not_pile_up_across_reboots() {
        let shelf = Arc::new(Memory::default());
        let household = Till::House(rareicon_world::structures::HouseKey {
            id: 1,
            region: Some(IVec2::ONE),
        });
        let mut app = opened(&shelf);
        for _ in 0..3 {
            let mut purses = app.world_mut().resource_mut::<Purses>();
            purses.coins(household);
            assert_eq!(purses.total(), purses.minted() - purses.burnt());
            shut(app);
            app = opened(&shelf);
        }
        let purses = app.world().resource::<Purses>();
        assert_eq!(purses.total(), purses.minted() - purses.burnt());
    }

    #[test]
    fn an_inn_eaten_into_is_as_low_after_a_restart() {
        use crate::supply::Larders;
        use rareicon_world::stock::{LARDER_HOLDS, Larder};

        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let corner = IVec2::new(-41, 17);
        let later = WorldTime::from_days(1.0);
        let mut larder = Larder::full(LARDER_HOLDS, WorldTime::from_days(0.0));
        let left = larder.now(later);
        assert_ne!(left, Larder::found(LARDER_HOLDS, later).now(later));
        app.world_mut()
            .resource_mut::<Larders>()
            .lay_back(corner, larder);
        app.update();
        shut(app);

        let mut again = opened(&shelf);
        let mut larders = again.world_mut().resource_mut::<Larders>();
        assert_eq!(larders.of(corner, LARDER_HOLDS, later).now(later), left);
    }

    #[test]
    fn what_a_keyed_player_earned_is_there_and_a_keyless_ones_is_not() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let was = body(&mut app, Vec2::ZERO, 0);
        app.world_mut().entity_mut(was).insert(PlayerId(9));
        let mut earned = app.world_mut().resource_mut::<Earned>();
        earned.lay_back(9, [("mining".to_string(), 40)]);
        earned.lay_back(10, [("mining".to_string(), 5)]);
        shut(app);

        let again = opened(&shelf);
        let earned = again.world().resource::<Earned>();
        assert_eq!(earned.tally(9).unwrap().xp.get("mining"), Some(&40));
        assert!(earned.tally(10).is_none());
    }

    fn on_the_third_step() -> Journal {
        let mut journal = Journal::default();
        journal.start(quest(rareicon_world::quests::FIRST).unwrap());
        journal.open[0].step = 2;
        journal.done.push("an-old-one".into());
        journal
    }

    #[test]
    fn a_keyed_players_quests_outlast_the_world_by_name() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let was = body(&mut app, Vec2::ZERO, 0);
        app.world_mut().entity_mut(was).insert(PlayerId(9));
        let mut journals = app.world_mut().resource_mut::<Journals>();
        journals.0.insert(9, on_the_third_step());
        journals.0.insert(10, on_the_third_step());
        shut(app);

        let rows = Vault::new(shelf.clone()).load(QUESTS.0);
        let log: QuestLog = serde_json::from_slice(&rows[0].body).unwrap();
        let third = &quest(rareicon_world::quests::FIRST).unwrap().steps[2].id;
        assert_eq!(log.quests[0].step_id.as_ref(), Some(third));

        let again = opened(&shelf);
        let journals = again.world().resource::<Journals>();
        assert_eq!(journals.0.get(&9), Some(&on_the_third_step()));
        assert!(!journals.0.contains_key(&10), "keyless");
    }

    #[test]
    fn a_row_of_each_scope_at_the_version_before_is_kept() {
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        let before = [PLAYER, DEED, TILLS, CARGO];
        for Scope(name, version, _) in before {
            let key = if name == TILLS.0 { "all" } else { "an old row" };
            vault.put(name, key, version - 1, b"{}".to_vec());
        }
        put(&mut vault, QUESTS_BY_INDEX, "9", &on_the_third_step());
        vault.flush();

        let app = opened(&shelf);
        assert_eq!(
            app.world().resource::<Journals>().0.get(&9),
            Some(&on_the_third_step())
        );
        shut(app);
        assert_eq!(shelf.copies().len(), 1, "one copy, before anything");
        let _ = opened(&shelf);

        let vault = Vault::new(shelf.clone());
        for Scope(name, version, _) in before {
            let rows = vault.load(name);
            assert_eq!(rows.len(), 1, "{name}");
            assert_eq!(
                (rows[0].version, &rows[0].body[..]),
                (version - 1, &b"{}"[..])
            );
        }
        assert_eq!(vault.load(QUESTS.0)[0].version, QUESTS.1);
    }

    #[test]
    fn a_row_its_scope_drops_goes_and_one_older_still_is_held() {
        const DROPS: Scope = Scope::new("t", 3, Older::Dropped(2));
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        vault.put("t", "two", 2, b"{}".to_vec());
        vault.put("t", "three", 3, b"7".to_vec());
        vault.flush();

        let rows = vault.load("t");
        let read: Vec<Option<u8>> = rows
            .iter()
            .map(|row| read(&mut vault, DROPS, row))
            .collect();
        vault.put("t", "two", 3, b"8".to_vec());
        vault.flush();
        let kept: Vec<String> = vault.load("t").into_iter().map(|row| row.key).collect();
        assert!(read.contains(&Some(7)));
        assert_eq!(kept.len(), 2, "two was dropped and written again: {kept:?}");
        assert_eq!(shelf.copies().len(), 1);
    }

    #[test]
    fn quests_kept_by_index_are_kept_by_name_from_then_on() {
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        put(&mut vault, QUESTS_BY_INDEX, "9", &on_the_third_step());
        vault.flush();

        let app = opened(&shelf);
        let journals = app.world().resource::<Journals>();
        assert_eq!(journals.0.get(&9), Some(&on_the_third_step()));
        shut(app);
        let rows = Vault::new(shelf.clone()).load(QUESTS.0);
        assert_eq!(rows[0].version, QUESTS.1);
    }

    #[test]
    fn what_a_keyed_player_said_outlasts_the_world() {
        let shelf = Arc::new(Memory::default());
        let talking = |app: &mut App| {
            app.add_plugins(crate::converse::ConversePlugin);
        };
        let toll = |app: &App| {
            let book = &app.world().resource::<Lines>().book;
            book.flag("marlow_toll_paid").unwrap()
        };
        let mut app = opened_with(&shelf, talking);
        let was = body(&mut app, Vec2::ZERO, 0);
        app.world_mut().entity_mut(was).insert(PlayerId(9));
        app.world_mut().spawn(PlayerId(10));
        let paid = toll(&app);
        let mut memories = app.world_mut().resource_mut::<Memories>();
        memories.0.entry(9).or_default().set_flag(paid, true);
        memories.0.entry(10).or_default().set_flag(paid, true);
        shut(app);

        let again = opened_with(&shelf, talking);
        let memories = &again.world().resource::<Memories>().0;
        assert!(memories[&9].flag(toll(&again)));
        assert!(!memories.contains_key(&10), "keyless");
    }

    #[test]
    fn a_finished_quest_is_still_done_after_the_world_reopens_and_pays_no_more() {
        const TOLL: &str = "friendslop-third-plank";
        let shelf = Arc::new(Memory::default());
        let questing = |app: &mut App| {
            app.add_plugins((crate::converse::ConversePlugin, crate::quests::QuestsPlugin))
                .add_message::<crate::lying::Spill>();
        };
        let player = |app: &mut App| {
            let link = app.world_mut().spawn_empty().id();
            let was = body(app, Vec2::ZERO, 0);
            app.world_mut().entity_mut(was).insert((
                PlayerId(9),
                ControlledBy {
                    owner: link,
                    lifetime: default(),
                },
            ));
            (link, was)
        };
        let take = |app: &mut App, link: Entity| {
            app.world_mut().write_message(crate::quests::Offered {
                link,
                quest: TOLL.into(),
            });
            for _ in 0..4 {
                app.update();
            }
        };
        let mut app = opened_with(&shelf, questing);
        let (link, was) = player(&mut app);
        let paid = app
            .world()
            .resource::<Lines>()
            .book
            .flag("marlow_toll_paid")
            .unwrap();
        let mut memories = app.world_mut().resource_mut::<Memories>();
        memories.0.entry(9).or_default().set_flag(paid, true);
        take(&mut app, link);
        assert_eq!(app.world().get::<Purse>(was), Some(&Purse(20)));
        shut(app);

        let mut again = opened_with(&shelf, questing);
        let (link, now) = player(&mut again);
        let coins = again.world().get::<Purse>(now).copied();
        let xp = again
            .world()
            .resource::<crate::payout::Ledger>()
            .xp(9, "foraging");
        take(&mut again, link);
        let journal = &again.world().resource::<Journals>().0[&9];
        assert_eq!(journal.done, [TOLL.to_string()]);
        assert!(journal.open.iter().all(|open| open.quest != TOLL));
        assert_eq!(again.world().get::<Purse>(now).copied(), coins);
        assert_eq!(
            again
                .world()
                .resource::<crate::payout::Ledger>()
                .xp(9, "foraging"),
            xp
        );
    }

    #[test]
    fn a_newly_keyed_players_warrant_outlasts_the_world() {
        let shelf = Arc::new(Memory::default());
        let town = Town::Row(RowId(1));
        let mut app = opened(&shelf);
        let was = body(&mut app, Vec2::ZERO, 0);
        app.world_mut().entity_mut(was).insert(PlayerId(9));
        let mut warrants = app.world_mut().resource_mut::<Warrants>();
        warrants.name(town, 9, 0.0);
        warrants.name(town, 10, 0.0);
        shut(app);

        let again = opened(&shelf);
        let warrants = again.world().resource::<Warrants>();
        assert!(warrants.names(town, 9));
        assert!(!warrants.names(town, 10), "keyless");
    }

    /// By the schedule itself: a pair left unordered may still run the right
    /// way round.
    #[test]
    fn who_is_keyed_is_found_before_anything_asks() {
        let app = opened(&Arc::new(Memory::default()));
        let last = app.get_schedule(Last).unwrap();
        let graph = last.graph();
        let order: Vec<_> = last.systems().unwrap().map(|(key, _)| key).collect();
        let key = |set: InternedSystemSet| graph.systems_in_set(set).unwrap()[0];
        let turn = |system: SystemKey| order.iter().position(|key| *key == system).unwrap();

        let finds = key(keep_stores.into_system_set().intern());
        for (name, asks) in [
            ("keep_party", keep_party.into_system_set().intern()),
            ("keep_warrants", keep_warrants.into_system_set().intern()),
            ("keep_quests", keep_quests.into_system_set().intern()),
            ("keep_talk", keep_talk.into_system_set().intern()),
        ] {
            let asks = key(asks);
            let unordered = graph
                .conflicting_systems()
                .0
                .iter()
                .any(|(a, b, _)| [(finds, asks), (asks, finds)].contains(&(*a, *b)));
            assert!(!unordered, "{name} may run either side of keep_stores");
            assert!(turn(finds) < turn(asks), "{name} runs first");
        }
    }

    #[test]
    fn a_row_from_a_newer_build_outlives_this_one() {
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        vault.put(CLOCK.0, "world", CLOCK.1 + 1, b"future".to_vec());
        vault.put(TILLS.0, "all", TILLS.1 + 1, b"future".to_vec());
        vault.flush();

        let mut app = opened(&shelf);
        app.world_mut().resource_mut::<Purses>().lay_back(
            vec![(Till::Shop(IVec2::ONE), Purse(9))],
            1,
            0,
        );
        shut(app);

        let vault = Vault::new(shelf.clone());
        assert_eq!(vault.load(CLOCK.0)[0].body, b"future");
        assert_eq!(vault.load(TILLS.0)[0].body, b"future");
    }

    #[test]
    fn a_deed_sold_before_the_first_sweep_stays_sold() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let house = *house_keys().keys().next().expect("a row raises a house");
        app.world_mut().spawn(Deed {
            holding: Holding::House(house),
            holder: 9,
        });
        shut(app);

        let mut again = opened(&shelf);
        let world = again.world_mut();
        let deed = world
            .query_filtered::<Entity, With<Deed>>()
            .single(world)
            .unwrap();
        world.despawn(deed);
        shut(again);

        assert!(Vault::new(shelf.clone()).load(DEED.0).is_empty());
    }

    #[test]
    fn a_pool_comes_back_as_full_as_it_was_and_no_bigger() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let was = body(&mut app, Vec2::new(40.0, 80.0), 0);
        app.update();
        app.world_mut().get_mut::<Mana>(was).unwrap().current = 123;
        app.world_mut().get_mut::<Rage>(was).unwrap().current = 45;
        shut(app);

        let mut again = opened(&shelf);
        let back = body(&mut again, Vec2::ZERO, 0);
        again.update();
        let world = again.world();
        assert_eq!(
            world.get::<Mana>(back),
            Some(&Mana {
                current: 123,
                max: 600
            })
        );
        assert_eq!(world.get::<Rage>(back).unwrap().current, 45);
    }

    #[test]
    fn a_save_nobody_can_read_is_left_alone() {
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        vault.put(PLAYER.0, &hex::encode(KEY), PLAYER.1 + 1, b"{}".to_vec());
        vault.flush();

        let mut app = opened(&shelf);
        let new = body(&mut app, Vec2::new(1.0, 2.0), 0);
        app.update();
        assert_eq!(
            app.world().get::<Position>(new).unwrap().0,
            Vec2::new(1.0, 2.0)
        );
    }

    fn morning() -> WorldTime {
        WorldTime::from_days(3.0)
    }

    /// A lived-in baked house found with goods, and its stores.
    fn household() -> (House, Vec<Vessel>) {
        let house = houses()
            .find(|house| {
                make::eaters(house) > 0
                    && !make::stores_of(house).is_empty()
                    && !make::seeded(house).is_empty()
            })
            .expect("a household with stores");
        (house, make::stores_of(&house))
    }

    fn stock(app: &mut App, house: &House, at: WorldTime) -> Vec<(ItemKey, u16)> {
        let mut beds = app.world_mut().resource_mut::<Beds>();
        let mut held: Vec<(ItemKey, u16)> = beds.stock_of(house, at).into_iter().collect();
        held.sort_by_key(|(item, _)| item.0);
        held
    }

    fn rubies() -> Stack {
        Stack::new(Item::Thing(kbve_registry::item::RUBY), 2)
    }

    fn sweep(app: &mut App) {
        app.world_mut().run_system_once(keep_stores).unwrap();
    }

    fn waiting_on(app: &App, scopes: &[&str]) -> usize {
        let vault = app.world().resource::<Vault>();
        let waits = |(scope, _): &&(String, String)| scopes.contains(&scope.as_str());
        vault.waiting.keys().filter(waits).count()
    }

    #[test]
    fn a_barrel_keeps_what_is_in_it_and_is_not_found_with_more() {
        let (house, stores) = household();
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        stock(&mut app, &house, morning());
        let mut beds = app.world_mut().resource_mut::<Beds>();
        assert!(beds.put_in(stores[0], rubies()));
        let held = stock(&mut app, &house, morning());
        assert!(
            held.iter()
                .any(|(item, _)| *item == kbve_registry::item::RUBY)
        );
        shut(app);

        let mut again = opened(&shelf);
        assert_eq!(stock(&mut again, &house, morning()), held);
    }

    #[test]
    fn a_store_emptied_before_a_restart_stays_empty() {
        let (house, stores) = household();
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        stock(&mut app, &house, morning());
        let mut beds = app.world_mut().resource_mut::<Beds>();
        for store in &stores {
            beds.empty(*store);
        }
        shut(app);

        let mut again = opened(&shelf);
        assert_eq!(stock(&mut again, &house, morning()), vec![]);
    }

    #[test]
    fn a_seeded_row_alone_finds_nothing_again() {
        let (house, _) = household();
        let lot = house_keys()[&house.id];
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        let saved = SavedHouse {
            seeded: true,
            stores: Vec::new(),
            working: None,
            left: None,
        };
        put(&mut vault, HOUSE, &key_of(&lot).unwrap(), &saved);
        vault.flush();

        let mut app = opened(&shelf);
        assert_eq!(stock(&mut app, &house, morning()), vec![]);
    }

    /// A row dropped takes `seeded` and the goods with it: found anew, once.
    #[test]
    fn a_house_row_too_old_to_read_is_found_as_new() {
        let (house, _) = household();
        let lot = house_keys()[&house.id];
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        vault.put(
            HOUSE.0,
            &key_of(&lot).unwrap(),
            HOUSE.1 - 1,
            b"old".to_vec(),
        );
        vault.flush();

        let mut app = opened(&shelf);
        assert!(!stock(&mut app, &house, morning()).is_empty());
    }

    #[test]
    fn a_barrel_set_down_comes_back_and_opens_only_for_its_owner() {
        let house = rareicon_world::homes::for_sale().next().expect("a house");
        let vessel = Vessel {
            tile: house.corner + IVec2::ONE,
            storey: Storey::GROUND,
        };
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let mut beds = app.world_mut().resource_mut::<Beds>();
        assert!(beds.set_down(vessel, 7, 12));
        assert!(beds.put_in(vessel, rubies()));
        let laid = Laid {
            vessel,
            item: kbve_registry::item::BARREL,
            owner: 7,
        };
        app.world_mut().spawn(laid);
        shut(app);

        let mut again = opened(&shelf);
        let world = again.world_mut();
        let found: Vec<Laid> = world.query::<&Laid>().iter(world).copied().collect();
        assert_eq!(found, vec![laid]);
        let mut beds = again.world_mut().resource_mut::<Beds>();
        assert!(beds.opens_for(vessel, 7) && !beds.opens_for(vessel, 8));
        assert_eq!(beds.goods_at(vessel).unwrap().slots[0], Some(rubies()));

        beds.empty(vessel);
        assert!(beds.take_up(vessel, 7));
        let world = again.world_mut();
        let body = world
            .query_filtered::<Entity, With<Laid>>()
            .single(world)
            .unwrap();
        world.despawn(body);
        shut(again);
        assert!(Vault::new(shelf.clone()).load(LAID.0).is_empty());
    }

    #[test]
    fn a_house_left_stands_empty_after_a_restart() {
        let (house, _) = household();
        let town = Town::Region(IVec2::ZERO);
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let mut beds = app.world_mut().resource_mut::<Beds>();
        beds.move_out(&house, town, morning());
        let works = beds.works_a_trade(house.key());
        shut(app);

        let mut again = opened(&shelf);
        let mut beds = again.world_mut().resource_mut::<Beds>();
        let (key, left) = beds.empty_houses().next().expect("it stands empty");
        assert_eq!(
            (*key, left.town, left.house.id),
            (house.key(), town, house.id)
        );
        assert_eq!(beds.left_since(house.key()), Some(morning()));
        assert_eq!(beds.works_a_trade(house.key()), works);
        assert_eq!(beds.larder_of(&house, morning()).0, 0, "nobody eats there");
    }

    #[test]
    fn a_hungry_household_is_as_hungry_after_a_restart() {
        let (house, stores) = household();
        let later = WorldTime::from_days(6.0);
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let mut beds = app.world_mut().resource_mut::<Beds>();
        beds.larder_of(&house, morning());
        for store in &stores {
            beds.empty(*store);
        }
        beds.larder_of(&house, later);
        let hungry = beds.hungry_of(&house, later);
        assert!(hungry > 0.0, "went without nothing");
        shut(app);

        let mut again = opened(&shelf);
        let mut beds = again.world_mut().resource_mut::<Beds>();
        assert_eq!(beds.hungry_of(&house, later), hungry);
    }

    #[test]
    fn nothing_generated_is_written() {
        let house = (-3..=3)
            .flat_map(|y| (-3..=3).map(move |x| IVec2::new(x, y)))
            .filter_map(rareicon_world::generated::place)
            .flat_map(|place| place.houses.iter().map(|at| at.house).collect::<Vec<_>>())
            .find(|house| !make::stores_of(house).is_empty())
            .expect("a generated house with stores");
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let mut beds = app.world_mut().resource_mut::<Beds>();
        assert_ne!(house.key().region, None);
        beds.larder_of(&house, morning());
        assert!(beds.put_in(make::stores_of(&house)[0], rubies()));
        beds.move_out(&house, Town::Region(IVec2::ZERO), morning());
        shut(app);

        let vault = Vault::new(shelf.clone());
        assert!(vault.load(HOUSE.0).is_empty());
        assert!(vault.load(BARREL.0).is_empty());
    }

    #[test]
    fn a_sweep_after_a_look_that_only_restamps_writes_nothing() {
        let (house, _) = household();
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        stock(&mut app, &house, morning());
        sweep(&mut app);
        assert_eq!(waiting_on(&app, &[HOUSE.0]), 1, "found with goods, written");
        app.world_mut().resource_mut::<Vault>().flush();

        let barely = WorldTime::from_days(3.001);
        stock(&mut app, &house, barely);
        sweep(&mut app);
        assert_eq!(waiting_on(&app, &[HOUSE.0, BARREL.0, LAID.0]), 0);
    }

    /// A place far from any other test's, since an estate is the process's.
    fn room_to_grow() -> (IVec2, Tier, Tier) {
        (60..80)
            .flat_map(|y| (60..80).map(move |x| IVec2::new(x, y)))
            .find_map(|region| {
                let made = rareicon_world::generated::site_as_made(region)?.tier;
                let grown = rareicon_world::generated::room_to_grow(region, made)?.tier;
                Some((region, made, grown))
            })
            .expect("a place with room to grow")
    }

    #[test]
    fn a_tier_survives_and_nothing_is_grown_on_a_tick() {
        let (region, made, grown) = room_to_grow();
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let thriving = Thriving::default();
        let waning = Waning::default();
        app.world_mut().resource_mut::<Places>().lay_back_growth(
            region,
            Some(grown),
            thriving,
            waning,
        );
        shut(app);
        assert_eq!(rareicon_world::estate::grown(region), None);

        let mut again = opened(&shelf);
        again.add_systems(Update, crate::places::announce);
        let tier = |app: &App| app.world().resource::<Places>().grown(region);
        assert_eq!(tier(&again), Some(grown));
        let standing = rareicon_world::estate::grown(region).map(|site| site.tier);
        assert_eq!(standing, Some(grown), "left for a tick to work out");
        again.update();
        again.update();
        let world = again.world_mut();
        let told: Vec<Grew> = world.query::<&Grew>().iter(world).copied().collect();
        assert_eq!(
            told,
            vec![Grew {
                region,
                tier: grown
            }]
        );
        shut(again);

        let rows = Vault::new(shelf.clone()).load(GROWTH.0);
        assert_eq!(rows.len(), 1);
        change_growth(region, made);
    }

    fn a_workers_tool() -> (House, ItemKey, rareicon_world::villagers::Villager) {
        houses()
            .find_map(|house| {
                let tool = crate::tools::wanted_by(&house).and_then(crate::tools::tool_for)?;
                let worker = rareicon_world::villagers::villagers()
                    .iter()
                    .find(|villager| {
                        villager.station.is_some_and(|station| {
                            rareicon_world::structures::house_at(station.at)
                                .is_some_and(|at| at.id == house.id)
                        })
                    })?
                    .clone();
                (!make::stores_of(&house).is_empty()).then_some((house, tool, worker))
            })
            .expect("a worker with a tool")
    }

    fn tools_in(app: &mut App, house: &House, tool: ItemKey) -> u16 {
        let held = stock(app, house, morning());
        held.iter()
            .find(|(item, _)| *item == tool)
            .map_or(0, |(_, count)| *count)
    }

    #[test]
    fn a_tool_in_hand_at_shutdown_is_back_in_its_stores() {
        let (house, tool, worker) = a_workers_tool();
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let had = tools_in(&mut app, &house, tool);
        let mut beds = app.world_mut().resource_mut::<Beds>();
        let Some(Item::Garb(garb)) = beds.take_one(&house, tool, morning()) else {
            panic!("no tool to take up");
        };
        app.world_mut()
            .spawn((Lives(worker), Wearing(Wardrobe::of(vec![garb]))));
        shut(app);

        let mut again = opened(&shelf);
        assert_eq!(tools_in(&mut again, &house, tool), had);
    }

    fn tool_gone(shelf: &Arc<Memory>, house: &House, tool: ItemKey) {
        let mut app = opened(shelf);
        tools_in(&mut app, house, tool);
        let mut beds = app.world_mut().resource_mut::<Beds>();
        while beds.take_one(house, tool, morning()).is_some() {}
        shut(app);
    }

    #[test]
    fn a_tool_a_crash_took_is_found_at_the_first_look() {
        let (house, tool, _) = a_workers_tool();
        let shelf = Arc::new(Memory::default());
        tool_gone(&shelf, &house, tool);
        let mut vault = Vault::new(shelf.clone());
        vault.delete(CLOSED.0, "world");
        vault.flush();

        let mut again = opened(&shelf);
        assert_eq!(tools_in(&mut again, &house, tool), 1);
    }

    /// One worn through is gone, and an orderly restart is no free axe.
    #[test]
    fn a_tool_that_broke_stays_broken_across_a_clean_restart() {
        let (house, tool, _) = a_workers_tool();
        let shelf = Arc::new(Memory::default());
        tool_gone(&shelf, &house, tool);

        let mut again = opened(&shelf);
        assert_eq!(tools_in(&mut again, &house, tool), 0);
    }

    #[test]
    fn a_row_a_later_build_wrote_for_a_house_is_left_alone() {
        let (house, stores) = household();
        let key = key_of(&house_keys()[&house.id]).unwrap();
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        vault.put(HOUSE.0, &key, HOUSE.1 + 1, b"future".to_vec());
        vault.flush();

        let mut app = opened(&shelf);
        stock(&mut app, &house, morning());
        let mut beds = app.world_mut().resource_mut::<Beds>();
        assert!(beds.put_in(stores[0], rubies()));
        shut(app);
        assert_eq!(Vault::new(shelf.clone()).load(HOUSE.0)[0].body, b"future");
    }

    const OWNER: u64 = 41;

    fn with_party(app: &mut App) {
        app.init_resource::<crate::sight::Parish>()
            .init_resource::<RoomAllocator>()
            .add_systems(
                Update,
                (
                    (crate::companions::enlist, crate::companions::disband).chain(),
                    kit_out,
                    (outfit, attune).chain(),
                ),
            );
    }

    fn owner(app: &mut App, keyed: bool) -> Entity {
        let peer = PeerId::Netcode(OWNER);
        let link = app.world_mut().spawn(RemoteId(peer)).id();
        let mut body = app.world_mut().spawn((
            PlayerId(OWNER),
            PlayerName("ash".into()),
            Position(Vec2::ZERO),
            ControlledBy {
                owner: link,
                lifetime: default(),
            },
            PredictionTarget::to_clients(NetworkTarget::Single(peer)),
        ));
        if keyed {
            body.insert(Claim(KEY));
        }
        body.id()
    }

    /// A keyed owner and a party as `enlist` raises one, short of what it
    /// replicates by: taking that away wants lightyear's whole server.
    fn unlinked(app: &mut App) -> Entity {
        for slot in [1, 2] {
            app.world_mut().spawn((
                Companion {
                    owner: PlayerId(OWNER),
                    slot,
                },
                mmorpg_net::Outfit(1),
                Health::full(450),
                Stance::default(),
            ));
        }
        app.world_mut().spawn((PlayerId(OWNER), Claim(KEY))).id()
    }

    fn settle(app: &mut App) {
        for _ in 0..4 {
            app.update();
        }
    }

    fn follower(app: &mut App, slot: u8) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &Companion)>()
            .iter(world)
            .find(|(_, companion)| companion.slot == slot)
            .expect("a companion in the slot")
            .0
    }

    fn party_size(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&Companion>().iter(world).count()
    }

    fn mage_kit() -> Wearing {
        let npc = rareicon_world::sheet::NpcId::of("goblin-mage");
        Wearing(Wardrobe::of(rareicon_world::items::worn_by(npc)))
    }

    /// One of the party with rubies in its bag, a mage's kit on and its
    /// stance turned, hurt, and most of its mana spent.
    fn outfitted(app: &mut App) -> Entity {
        let body = follower(app, 1);
        let world = app.world_mut();
        world.get_mut::<Carrying>(body).unwrap().0.slots[0] = Some(rubies());
        world.entity_mut(body).insert(mage_kit());
        *world.get_mut::<Stance>(body).unwrap() = Stance::Aggressive;
        world.get_mut::<Health>(body).unwrap().current = 100;
        settle(app);
        app.world_mut().get_mut::<Mana>(body).unwrap().current = 123;
        body
    }

    fn assert_outfitted(app: &mut App) {
        let body = follower(app, 1);
        let world = app.world();
        assert_eq!(
            world.get::<Carrying>(body).unwrap().0.slots[0],
            Some(rubies())
        );
        assert_eq!(world.get::<Wearing>(body), Some(&mage_kit()));
        assert_eq!(world.get::<Stance>(body), Some(&Stance::Aggressive));
        assert_eq!(world.get::<Health>(body).unwrap().current, 100);
        let mana = world.get::<Mana>(body).unwrap();
        assert_eq!(mana.current, 123, "the pool came back full");
        let worn = rareicon_world::items::mana_worn(&mage_kit().0.kit);
        let bare = rareicon_world::sheet::PLAYER.max_mp.max(0) as u32;
        assert_eq!(
            u32::from(mana.max),
            (bare + worn) * rareicon_world::sheet::SCALE,
            "the pool's size is what is worn, once"
        );
    }

    #[test]
    fn a_companion_keeps_its_bag_gear_and_stance_and_no_third_is_raised() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened_with(&shelf, with_party);
        owner(&mut app, true);
        settle(&mut app);
        outfitted(&mut app);
        shut(app);

        let mut again = opened_with(&shelf, with_party);
        settle(&mut again);
        assert_eq!(party_size(&mut again), 0, "raised with nobody to follow");
        owner(&mut again, true);
        settle(&mut again);
        assert_eq!(party_size(&mut again), 2);
        assert_outfitted(&mut again);
    }

    #[test]
    fn a_party_taken_away_by_forget_is_who_it_was_at_the_rejoin() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened_with(&shelf, with_party);
        let body = unlinked(&mut app);
        settle(&mut app);
        outfitted(&mut app);
        app.world_mut().run_system_once(keep_party).unwrap();
        app.world_mut().despawn(body);
        settle(&mut app);
        assert_eq!(party_size(&mut app), 0, "disband left them standing");

        unlinked(&mut app);
        settle(&mut app);
        assert_eq!(party_size(&mut app), 2);
        assert_outfitted(&mut app);
        shut(app);
        assert_eq!(Vault::new(shelf.clone()).load(COMPANION.0).len(), 2);
    }

    #[test]
    fn a_fallen_companion_gets_up_whole_rather_than_dead() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened_with(&shelf, with_party);
        owner(&mut app, true);
        settle(&mut app);
        let body = follower(&mut app, 2);
        app.world_mut().get_mut::<Health>(body).unwrap().current = 0;
        shut(app);

        let mut again = opened_with(&shelf, with_party);
        owner(&mut again, true);
        settle(&mut again);
        let body = follower(&mut again, 2);
        let health = again.world().get::<Health>(body).unwrap();
        assert_eq!(health.current, health.max);
    }

    #[test]
    fn a_guests_party_writes_nothing() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened_with(&shelf, with_party);
        owner(&mut app, false);
        settle(&mut app);
        assert_eq!(party_size(&mut app), 2);
        shut(app);
        assert!(Vault::new(shelf.clone()).load(COMPANION.0).is_empty());
    }

    #[test]
    fn a_companion_walking_is_not_written() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened_with(&shelf, with_party);
        owner(&mut app, true);
        settle(&mut app);
        app.world_mut().run_system_once(keep_party).unwrap();
        app.world_mut().resource_mut::<Vault>().flush();

        let body = follower(&mut app, 1);
        let mut keep = IntoSystem::into_system(keep_party);
        keep.initialize(app.world_mut());
        keep.run((), app.world_mut()).unwrap();
        app.world_mut().get_mut::<Position>(body).unwrap().0 = Vec2::ONE;
        keep.run((), app.world_mut()).unwrap();
        keep.apply_deferred(app.world_mut());
        assert_eq!(
            waiting_on(&app, &[COMPANION.0]),
            2,
            "only the first sight of them"
        );
        app.world_mut().resource_mut::<Vault>().flush();
        keep.run((), app.world_mut()).unwrap();
        app.world_mut().get_mut::<Position>(body).unwrap().0 = Vec2::Y;
        keep.run((), app.world_mut()).unwrap();
        assert_eq!(waiting_on(&app, &[COMPANION.0]), 0);
    }

    fn parked(app: &mut App) {
        crate::waits::answered("which carts stand", || {
            let parked = app.world().contains_resource::<Parked>();
            app.update();
            parked.then_some(())
        });
    }

    /// Cart 0 a body's length from its row, on open ground.
    fn moved_cart() -> CartPose {
        let id = CartId(0);
        let laid = cart::laid()[0];
        let tile = rareicon_world::TILE_SIZE as f32;
        let at = (1..12)
            .flat_map(|reach| {
                [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y]
                    .map(|way| laid.at + way * tile * reach as f32)
            })
            .find(|at| !cart::solid(*at, None))
            .expect("open ground by a cart's row");
        CartPose {
            at,
            heading: 0.5,
            ..laid.pose(id)
        }
    }

    fn poses(app: &mut App) -> Vec<CartPose> {
        let world = app.world_mut();
        world.query::<&CartPose>().iter(world).copied().collect()
    }

    #[test]
    fn a_cart_stands_where_it_was_left_and_free_of_any_hands() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let pose = moved_cart();
        let puller = body(&mut app, pose.at, 0);
        app.world_mut()
            .entity_mut(puller)
            .insert((PlayerId(9), cart::Hitched(pose.cart)));
        app.world_mut().spawn(CartPose {
            held_by: Some(9),
            ..pose
        });
        parked(&mut app);
        shut(app);

        let mut again = opened(&shelf);
        assert_eq!(poses(&mut again), vec![], "out before anybody is here");
        let back = body(&mut again, Vec2::ZERO, 0);
        again.world_mut().entity_mut(back).insert(PlayerId(9));
        parked(&mut again);
        assert_eq!(poses(&mut again), vec![pose]);
        assert!(again.world().get::<cart::Hitched>(back).is_none());
        shut(again);
        assert_eq!(Vault::new(shelf.clone()).load(CART.0).len(), 1);
    }

    #[test]
    fn a_rider_comes_back_on_their_feet() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let pose = moved_cart();
        let seat = cart::seat(pose, 0);
        let rider = body(&mut app, seat, 0);
        app.world_mut().entity_mut(rider).insert((
            PlayerId(9),
            cart::Riding {
                cart: pose.cart,
                seat: 0,
            },
        ));
        app.world_mut().spawn(pose);
        parked(&mut app);
        shut(app);

        let mut again = opened(&shelf);
        let back = body(&mut again, Vec2::ZERO, 0);
        again.world_mut().entity_mut(back).insert(PlayerId(9));
        parked(&mut again);
        assert!(again.world().get::<cart::Riding>(back).is_none());
        assert_eq!(again.world().get::<Position>(back).unwrap().0, seat);
        assert_eq!(poses(&mut again), vec![pose]);
    }

    #[test]
    fn carts_nobody_has_come_for_keep_their_rows() {
        let shelf = Arc::new(Memory::default());
        let name = cart::name(CartId(0)).unwrap();
        let mut vault = Vault::new(shelf.clone());
        let pose = moved_cart();
        let saved = SavedCart {
            at: pose.at,
            heading: pose.heading,
        };
        put(&mut vault, CART, &name, &saved);
        vault.flush();

        shut(opened(&shelf));
        assert_eq!(Vault::new(shelf.clone()).load(CART.0).len(), 1);
    }

    #[test]
    fn a_stranded_cart_goes_back_to_its_row() {
        let house = houses().next().expect("a house");
        let tile = rareicon_world::TILE_SIZE as f32;
        let at = (house.corner + IVec2::ONE).as_vec2() * tile;
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        let name = cart::name(CartId(0)).unwrap();
        put(&mut vault, CART, &name, &SavedCart { at, heading: 0.0 });
        vault.flush();

        let mut app = opened(&shelf);
        let back = body(&mut app, Vec2::ZERO, 0);
        app.world_mut().entity_mut(back).insert(PlayerId(9));
        parked(&mut app);
        assert_eq!(poses(&mut app), vec![]);
        shut(app);
        assert!(Vault::new(shelf.clone()).load(CART.0).is_empty());
    }

    fn a_field() -> IVec2 {
        houses()
            .find_map(|house| Some(rareicon_world::farming::fields_of(&house).first()?.low))
            .expect("a farm with a field")
    }

    #[test]
    fn a_field_sown_is_as_ripe_after_a_restart() {
        let wheat = rareicon_world::crop::of(kbve_registry::item::WHEAT).expect("wheat");
        let spring = f64::from(rareicon_world::clock::DAYS_IN_YEAR) * 2.0 + 0.4;
        let sown = WorldTime::from_days(spring);
        let later = WorldTime::from_days(spring + 7.0);
        assert_eq!(
            wheat.growth(sown, later),
            rareicon_world::crop::Growth::Ripe
        );
        let kept = Sown {
            field: a_field(),
            plant: wheat.plant,
            at: sown,
            tiles: 9,
            left: 4,
            reaped: false,
        };
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        app.world_mut().resource_mut::<Hours>().0 = later;
        app.world_mut().spawn(kept);
        let elsewhere = Sown {
            field: IVec2::new(9_999, 9_999),
            ..kept
        };
        app.world_mut().spawn(elsewhere);
        shut(app);

        let mut again = opened(&shelf);
        let world = again.world_mut();
        let found: Vec<Sown> = world.query::<&Sown>().iter(world).copied().collect();
        assert_eq!(found, vec![kept], "a generated field is its place's");
        let now = again.world().resource::<Hours>().0;
        assert_eq!(
            wheat.growth(found[0].at, now),
            rareicon_world::crop::Growth::Ripe
        );
    }

    #[test]
    fn a_swap_of_a_lot_is_kept_by_its_key() {
        let lot = rareicon_world::estate::LotRef {
            town: Town::Row(settlements()[0].id),
            lot: 0,
        };
        let swap = Swap::Lot { lot, to: None };
        let (key, saved) = SavedSwap::of(swap).expect("a lot of a row");
        assert_eq!(key, key_of(&lot.key().unwrap()).unwrap());
        assert_eq!(saved.swap(), Some(swap));
        let generated = Swap::Town {
            town: Town::Region(IVec2::ONE),
            style: Style::ROW,
        };
        assert!(SavedSwap::of(generated).is_none());
    }

    #[test]
    fn a_swap_and_a_fall_take_effect_again_after_a_restart() {
        use rareicon_world::estate::{EstatePlugin, Walls, current};
        use rareicon_world::faction::{Held, HoldingPlugin, factions, held_by_its_row};
        use rareicon_world::settlement::Settlement;

        let row = settlements().last().expect("a settlement");
        let town = Town::Row(row.id);
        let style = Style {
            walls: Some(Walls::Stone),
            roof: None,
        };
        let swap = Swap::Town { town, style };
        let to = factions()
            .iter()
            .find(|faction| Some(faction.id) != held_by_its_row(town))
            .expect("another faction")
            .id;
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        app.world_mut().spawn(Swapped(swap));
        app.world_mut().spawn(Fallen { town, to });
        shut(app);
        assert_eq!(
            current().style(town),
            Style::ROW,
            "made before it was asked"
        );

        let mut again = opened_with(&shelf, |app| {
            app.add_plugins((EstatePlugin, HoldingPlugin));
        });
        let settlement = again.world_mut().spawn(Settlement::of(row, town)).id();
        again.update();
        again.update();
        let made = current().style(town);
        rareicon_world::estate::change(Swap::undoing(swap.key()));
        assert_eq!(made, style);
        assert_eq!(again.world().get::<Held>(settlement), Some(&Held(Some(to))));
        shut(again);

        let vault = Vault::new(shelf.clone());
        assert_eq!(
            (vault.load(SWAP.0).len(), vault.load(FALLEN.0).len()),
            (1, 1)
        );
    }

    #[test]
    fn a_row_for_a_thing_gone_is_left_alone() {
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        let town = Town::Row(RowId::of("no-such-town"));
        let swap = SavedSwap::Town {
            town,
            style: Style::ROW,
        };
        let plant = kbve_registry::item::WHEAT;
        let sown = SavedSown {
            plant,
            at: morning(),
            tiles: 1,
            left: 0,
            reaped: false,
        };
        let cart = SavedCart {
            at: Vec2::ZERO,
            heading: 0.0,
        };
        put(&mut vault, CART, "no-such-cart", &cart);
        put(&mut vault, SOWN, "9999,9999", &sown);
        put(&mut vault, SWAP, &key_of(&town).unwrap(), &swap);
        put(
            &mut vault,
            FALLEN,
            &key_of(&town).unwrap(),
            &RowId::of("no-one"),
        );
        vault.put(COMPANION.0, "not-a-place", COMPANION.1, b"{}".to_vec());
        vault.flush();

        let mut app = opened(&shelf);
        let back = body(&mut app, Vec2::ZERO, 0);
        app.world_mut().entity_mut(back).insert(PlayerId(9));
        parked(&mut app);
        let world = app.world_mut();
        assert_eq!(world.query::<&Sown>().iter(world).count(), 0);
        assert_eq!(world.query::<&Swapped>().iter(world).count(), 0);
        assert_eq!(world.query::<&Fallen>().iter(world).count(), 0);
        shut(app);

        let vault = Vault::new(shelf.clone());
        for scope in [CART.0, SOWN.0, SWAP.0, FALLEN.0, COMPANION.0] {
            assert_eq!(vault.load(scope).len(), 1, "{scope} was dropped");
        }
    }

    #[test]
    fn a_row_a_later_build_wrote_for_a_companion_is_left_alone() {
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        let key = party_key((OWNER, 1));
        vault.put(COMPANION.0, &key, COMPANION.1 + 1, b"future".to_vec());
        vault.flush();

        let mut app = opened_with(&shelf, with_party);
        owner(&mut app, true);
        settle(&mut app);
        shut(app);
        let rows = Vault::new(shelf.clone()).load(COMPANION.0);
        let row = rows.iter().find(|row| row.key == key).expect("its row");
        assert_eq!(row.body, b"future");
    }

    /// `cargo test --release -p rareicon-server sweep_with_the_stores_full --
    /// --ignored --nocapture`: what a sweep costs the frame in a filled world.
    #[test]
    #[ignore = "a measurement"]
    fn sweep_with_the_stores_full() {
        const PLAYERS: u64 = 2_000;
        const STALLS: i32 = 500;
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        let mut full = Pack::<Stack>::default();
        for square in &mut full.slots {
            *square = Some(rubies());
        }
        let mut beds = app.world_mut().resource_mut::<Beds>();
        for owner in 0..PLAYERS {
            beds.lay_back_vault(owner, full.clone());
        }
        for cart in 0..cart::laid().len() {
            let load = Cargo {
                owner: Some(9),
                goods: full.clone(),
            };
            beds.lay_back_bed(CartId(cart as u16), load);
        }
        let wares = [kbve_registry::item::RUBY, kbve_registry::item::DAISY];
        let mut stalls = app.world_mut().resource_mut::<Stalls>();
        for at in 0..STALLS {
            stalls.lay_back(IVec2::new(at, 0), Stall::full(&wares, morning()));
        }
        let mut earned = app.world_mut().resource_mut::<Earned>();
        for player in 0..PLAYERS {
            let xp = (0..12).map(|skill| (format!("skill-{skill}"), 40));
            earned.lay_back(player, xp);
        }
        let numbers: Vec<u16> = house_keys().keys().copied().collect();
        let tills: Vec<(Till, Purse)> = numbers
            .iter()
            .map(|id| {
                let key = HouseKey {
                    id: *id,
                    region: None,
                };
                (Till::House(key), Purse(5))
            })
            .chain((0..STALLS).map(|at| (Till::Shop(IVec2::new(at, 0)), Purse(9))))
            .collect();
        let count = tills.len();
        app.world_mut()
            .resource_mut::<Purses>()
            .lay_back(tills, 100, 2);
        for id in &numbers {
            app.world_mut().spawn(Deed {
                holding: Holding::House(*id),
                holder: 9,
            });
        }
        for player in 0..PLAYERS {
            let mut keyed = app.world_mut().spawn((PlayerId(player), Claim(KEY)));
            keyed.insert(Velocity(Vec2::ZERO));
        }
        for (house, stores) in houses()
            .map(|house| (house, make::stores_of(&house)))
            .filter(|(_, stores)| !stores.is_empty())
        {
            stock(&mut app, &house, morning());
            let mut beds = app.world_mut().resource_mut::<Beds>();
            beds.put_in(stores[0], rubies());
        }
        sweep(&mut app);
        app.world_mut().resource_mut::<Vault>().flush();

        let mut still = IntoSystem::into_system(keep_stores);
        still.initialize(app.world_mut());
        const RUNS: u32 = 20;
        let mut timed = |app: &mut App, touch: &dyn Fn(&mut World)| {
            let mut runs: Vec<Duration> = (0..RUNS)
                .map(|_| {
                    touch(app.world_mut());
                    let began = std::time::Instant::now();
                    still.run((), app.world_mut()).unwrap();
                    began.elapsed()
                })
                .collect();
            runs.sort();
            (runs[runs.len() / 2], runs[runs.len() - 1])
        };
        let purses = |world: &mut World| world.resource_mut::<Purses>().set_changed();
        let stalls = |world: &mut World| world.resource_mut::<Stalls>().set_changed();
        let earned = |world: &mut World| world.resource_mut::<Earned>().set_changed();
        let deeds = |world: &mut World| {
            let mut deeds = world.query::<&mut Deed>();
            deeds.iter_mut(world).next().unwrap().set_changed();
        };
        timed(&mut app, &|_| {});
        println!(
            "{PLAYERS} vaults and tallies, {} cart beds, {STALLS} stalls, {count} tills, {} deeds",
            cart::laid().len(),
            numbers.len(),
        );
        println!("median, worst: nothing {:?}", timed(&mut app, &|_| {}));
        println!("purses {:?}", timed(&mut app, &purses));
        println!("stalls {:?}", timed(&mut app, &stalls));
        println!("earned {:?}", timed(&mut app, &earned));
        println!("deeds {:?}", timed(&mut app, &deeds));
        let all = |world: &mut World| {
            purses(world);
            stalls(world);
            earned(world);
            deeds(world);
        };
        println!("all {:?}", timed(&mut app, &all));
        assert_eq!(waiting_on(&app, &[VAULT.0, CARGO.0, STALL.0, TILLS.0]), 0);
    }
}
